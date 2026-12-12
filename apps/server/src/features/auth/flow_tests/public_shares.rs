use http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH};

use super::folders::{Member, HOST_A, HOST_B, SEEDED_AT};
use super::profile::assert_code;
use super::*;

const PUBLIC: &str = "/api/v1/public/shares";
const HOST_VISITOR: u8 = 40;
const HOST_OTHER_VISITOR: u8 = 41;
const BYTES: &[u8; 42] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEF";

impl Stack {
    async fn public(
        &self,
        method: Method,
        path: &str,
        cookie: Option<&str>,
        extra: &[(&str, &str)],
        body: Option<&Value>,
        host: u8,
    ) -> Fetched {
        let mut builder = Request::builder()
            .method(method)
            .uri(path)
            .header(ORIGIN, BASE_URL);
        if let Some(cookie) = cookie {
            builder = builder.header(COOKIE, cookie);
        }
        for (name, value) in extra {
            builder = builder.header(*name, *value);
        }
        let body = match body {
            Some(body) => {
                builder = builder.header(CONTENT_TYPE, "application/json");
                Body::from(body.to_string())
            }
            None => Body::empty(),
        };
        self.send(with_peer(builder.body(body).unwrap(), host))
            .await
    }

    async fn meta(&self, alias: &str, cookie: Option<&str>) -> Fetched {
        self.public(
            Method::GET,
            &format!("{PUBLIC}/{alias}"),
            cookie,
            &[],
            None,
            HOST_VISITOR,
        )
        .await
    }

    async fn authorize(&self, alias: &str, password: Option<&str>, host: u8) -> Fetched {
        let body = password.map(|password| json!({ "password": password }));
        self.public(
            Method::POST,
            &format!("{PUBLIC}/{alias}/authorize"),
            None,
            &[],
            body.as_ref(),
            host,
        )
        .await
    }

    /// Authorizes and returns the `Cookie` header value carrying the grant.
    async fn granted(&self, alias: &str, password: Option<&str>) -> String {
        let fetched = self.authorize(alias, password, HOST_VISITOR).await;
        assert_eq!(fetched.status, StatusCode::NO_CONTENT, "{}", fetched.text());
        let set = fetched.set_cookies();
        assert_eq!(set.len(), 1, "{set:?}");
        set[0].split(';').next().unwrap().to_owned()
    }

    async fn items(&self, alias: &str, folder: Option<&str>, cookie: Option<&str>) -> Fetched {
        let path = match folder {
            Some(folder) => format!("{PUBLIC}/{alias}/items?folder={folder}"),
            None => format!("{PUBLIC}/{alias}/items"),
        };
        self.public(Method::GET, &path, cookie, &[], None, HOST_VISITOR)
            .await
    }

    async fn content(
        &self,
        alias: &str,
        file: &str,
        kind: &str,
        cookie: Option<&str>,
        extra: &[(&str, &str)],
    ) -> Fetched {
        self.public(
            Method::GET,
            &format!("{PUBLIC}/{alias}/files/{file}/{kind}"),
            cookie,
            extra,
            None,
            HOST_VISITOR,
        )
        .await
    }

    /// A file whose bytes exist in local storage.
    async fn stored_file(&self, owner: UserId, folder: Option<&str>, name: &str, n: u32) -> String {
        let id = self.seed_owned_file(owner, folder, name, n).await;
        let dir = self.data_dir.join("storage/objects/00/00");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{n:032x}")), BYTES).unwrap();
        id
    }

    async fn archive(&self, alias: &str, query: &str, cookie: Option<&str>) -> Fetched {
        let path = if query.is_empty() {
            format!("{PUBLIC}/{alias}/archive")
        } else {
            format!("{PUBLIC}/{alias}/archive?{query}")
        };
        self.public(Method::GET, &path, cookie, &[], None, HOST_VISITOR)
            .await
    }

    async fn share_counter(&self, share: &str, column: &str) -> i64 {
        self.share_column(share, column)
            .await
            .unwrap()
            .parse()
            .unwrap()
    }

    async fn events(&self, share: &str, kind: &str) -> i64 {
        self.scalar_i64(&format!(
            "SELECT COUNT(*) FROM share_access_events WHERE share_id = '{share}' AND kind = '{kind}'"
        ))
        .await
    }
}

fn id_of(value: &Value) -> String {
    value["id"].as_str().unwrap().to_owned()
}

fn alias_of(share: &Value) -> String {
    share["alias"].as_str().unwrap().to_owned()
}

fn share_id(share: &Value) -> String {
    share["id"].as_str().unwrap().to_owned()
}

async fn owner_patch(stack: &Stack, owner: &Member, id: &str, body: &Value) {
    let fetched = stack
        .api(
            Method::PATCH,
            &format!("/api/v1/shares/{id}"),
            owner,
            Some(body),
        )
        .await;
    assert_eq!(fetched.status, StatusCode::OK, "{}", fetched.text());
}

#[tokio::test]
async fn it_public_share_uniform_not_available() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.stored_file(alice.id, None, "a.txt", 1).await;
    let inactive = stack
        .make_share(&alice, &json!({ "fileIds": [file] }))
        .await;
    owner_patch(
        &stack,
        &alice,
        &share_id(&inactive),
        &json!({ "isActive": false }),
    )
    .await;
    let expired = stack
        .make_share(
            &alice,
            &json!({ "fileIds": [file], "expiresAt": "2026-09-25T13:00:00Z" }),
        )
        .await;
    let exhausted = stack
        .make_share(&alice, &json!({ "fileIds": [file], "maxViews": 1 }))
        .await;
    stack
        .execute(&format!(
            "UPDATE shares SET view_count = 1 WHERE id = '{}'",
            share_id(&exhausted)
        ))
        .await;
    let suspended = stack
        .make_share(&alice, &json!({ "fileIds": [file] }))
        .await;
    stack
        .execute(&format!(
            "UPDATE shares SET suspended_at = '{SEEDED_AT}', suspended_reason = 'admin_action' WHERE id = '{}'",
            share_id(&suspended)
        ))
        .await;
    stack.clock.advance(Duration::from_secs(2 * 3600));

    let aliases = vec![
        "does-not-exist".to_owned(),
        "x".to_owned(),
        alias_of(&inactive),
        alias_of(&expired),
        alias_of(&exhausted),
        alias_of(&suspended),
    ];
    let mut bodies = Vec::new();
    for alias in &aliases {
        let meta = stack.meta(alias, None).await;
        assert_code(&meta, StatusCode::NOT_FOUND, "SHARE_NOT_AVAILABLE");
        assert_eq!(meta.headers[CACHE_CONTROL], "no-store");
        bodies.push(meta.error_without_request_id());
        let authorize = stack.authorize(alias, None, HOST_VISITOR).await;
        assert_code(&authorize, StatusCode::NOT_FOUND, "SHARE_NOT_AVAILABLE");
        bodies.push(authorize.error_without_request_id());
        assert_code(
            &stack.items(alias, None, None).await,
            StatusCode::NOT_FOUND,
            "SHARE_NOT_AVAILABLE",
        );
    }
    assert!(
        bodies.windows(2).all(|pair| pair[0] == pair[1]),
        "{bodies:?}"
    );

    // An owner who is deactivated takes every share down with the same answer.
    let live = stack
        .make_share(&alice, &json!({ "fileIds": [file] }))
        .await;
    assert_eq!(
        stack.meta(&alias_of(&live), None).await.status,
        StatusCode::OK
    );
    stack
        .execute(&format!(
            "UPDATE users SET is_active = 0, deactivated_at = '{SEEDED_AT}' WHERE id = '{}'",
            alice.id
        ))
        .await;
    assert_code(
        &stack.meta(&alias_of(&live), None).await,
        StatusCode::NOT_FOUND,
        "SHARE_NOT_AVAILABLE",
    );
}

#[tokio::test]
async fn it_public_share_passwordless_authorize_then_list() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let folder = id_of(&stack.make(&alice, "Photos", None).await);
    let file = stack.stored_file(alice.id, None, "readme.txt", 1).await;
    let share = stack
        .make_share(
            &alice,
            &json!({ "name": "Holiday", "fileIds": [file], "folderIds": [folder] }),
        )
        .await;
    let alias = alias_of(&share);

    let meta = stack.meta(&alias.to_uppercase(), None).await;
    assert_eq!(meta.status, StatusCode::OK, "{}", meta.text());
    assert_eq!(meta.headers[CACHE_CONTROL], "no-store");
    let body = meta.json();
    assert!(body["createdAt"].as_str().unwrap().ends_with('Z'), "{body}");
    assert_eq!(
        body,
        json!({
            "alias": alias,
            "name": "Holiday",
            "description": null,
            "ownerName": null,
            "passwordRequired": false,
            "granted": false,
            "expiresAt": null,
            "createdAt": body["createdAt"],
            "itemCount": 2
        })
    );

    assert_code(
        &stack.items(&alias, None, None).await,
        StatusCode::UNAUTHORIZED,
        "SHARE_GRANT_REQUIRED",
    );
    let fetched = stack.authorize(&alias, None, HOST_VISITOR).await;
    assert_eq!(fetched.status, StatusCode::NO_CONTENT, "{}", fetched.text());
    let set = fetched.set_cookies();
    let public_id = stack
        .share_column(&share_id(&share), "public_id")
        .await
        .unwrap();
    assert!(
        set[0].starts_with(&format!("palmyra_share_{public_id}=")),
        "{set:?}"
    );
    assert!(set[0].contains("; HttpOnly") && set[0].contains("; Secure"));
    assert!(set[0].contains("; Max-Age=43200"), "{set:?}");
    assert_eq!(stack.events(&share_id(&share), "password_ok").await, 0);
    let cookie = set[0].split(';').next().unwrap().to_owned();

    assert_eq!(
        stack.meta(&alias, Some(&cookie)).await.json()["granted"],
        true
    );
    let listing = stack.items(&alias, None, Some(&cookie)).await;
    assert_eq!(listing.status, StatusCode::OK, "{}", listing.text());
    let listing = listing.json();
    assert_eq!(listing["folder"], Value::Null);
    assert_eq!(listing["path"], json!([]));
    let items = listing["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["kind"], "file");
    assert_eq!(items[0]["id"], file.as_str());
    assert_eq!(items[0]["sizeBytes"], 42);
    assert_eq!(items[1]["kind"], "folder");
    // An empty folder holds no bytes.
    assert_eq!(items[1]["sizeBytes"], 0);
    assert_eq!(items[0]["description"], Value::Null);
    assert!(items[0]["createdAt"].is_string() && items[1]["createdAt"].is_string());
    let text = listing.to_string();
    assert!(!text.contains(&alice.id.to_string()));
    assert!(!text.contains("objects/"));
}

#[tokio::test]
async fn it_public_share_password_flow_and_grant_binding() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.stored_file(alice.id, None, "a.txt", 1).await;
    let protected = stack
        .make_share(
            &alice,
            &json!({ "fileIds": [file], "password": "open sesame 7" }),
        )
        .await;
    let other = stack
        .make_share(&alice, &json!({ "fileIds": [file] }))
        .await;
    let alias = alias_of(&protected);
    let id = share_id(&protected);

    assert_eq!(
        stack.meta(&alias, None).await.json()["passwordRequired"],
        true
    );
    assert_code(
        &stack.items(&alias, None, None).await,
        StatusCode::UNAUTHORIZED,
        "SHARE_GRANT_REQUIRED",
    );
    let wrong = stack
        .authorize(&alias, Some("open barley"), HOST_VISITOR)
        .await;
    assert_code(&wrong, StatusCode::UNAUTHORIZED, "SHARE_PASSWORD_INVALID");
    assert!(wrong.set_cookies().is_empty());
    let missing = stack.authorize(&alias, None, HOST_VISITOR).await;
    assert_code(&missing, StatusCode::UNAUTHORIZED, "SHARE_PASSWORD_INVALID");
    assert_eq!(stack.events(&id, "password_fail").await, 2);

    let unknown_member = stack
        .public(
            Method::POST,
            &format!("{PUBLIC}/{alias}/authorize"),
            None,
            &[],
            Some(&json!({ "password": "open sesame 7", "remember": true })),
            HOST_VISITOR,
        )
        .await;
    assert_eq!(unknown_member.status, StatusCode::UNPROCESSABLE_ENTITY);

    let cookie = stack.granted(&alias, Some("open sesame 7")).await;
    assert_eq!(stack.events(&id, "password_ok").await, 1);
    let listing = stack.items(&alias, None, Some(&cookie)).await;
    assert_eq!(listing.status, StatusCode::OK, "{}", listing.text());

    // A grant of one share opens nothing on another, even under its cookie name.
    let other_alias = alias_of(&other);
    assert_code(
        &stack.items(&other_alias, None, Some(&cookie)).await,
        StatusCode::UNAUTHORIZED,
        "SHARE_GRANT_REQUIRED",
    );
    let other_public = stack
        .share_column(&share_id(&other), "public_id")
        .await
        .unwrap();
    let token = cookie.split_once('=').unwrap().1;
    let renamed = format!("palmyra_share_{other_public}={token}");
    assert_code(
        &stack.items(&other_alias, None, Some(&renamed)).await,
        StatusCode::UNAUTHORIZED,
        "SHARE_GRANT_REQUIRED",
    );
    assert_code(
        &stack
            .content(&other_alias, &file, "content", Some(&renamed), &[])
            .await,
        StatusCode::UNAUTHORIZED,
        "SHARE_GRANT_REQUIRED",
    );

    // Changing the password revokes every grant.
    let changed = stack
        .api(
            Method::PUT,
            &format!("/api/v1/shares/{id}/password"),
            &alice,
            Some(&json!({ "password": "new secret 7" })),
        )
        .await;
    assert_eq!(changed.status, StatusCode::OK, "{}", changed.text());
    assert_code(
        &stack.items(&alias, None, Some(&cookie)).await,
        StatusCode::UNAUTHORIZED,
        "SHARE_GRANT_REQUIRED",
    );
    assert_code(
        &stack
            .authorize(&alias, Some("open sesame 7"), HOST_VISITOR)
            .await,
        StatusCode::UNAUTHORIZED,
        "SHARE_PASSWORD_INVALID",
    );

    // Deactivating revokes too, and reactivating does not bring grants back.
    let cookie = stack.granted(&alias, Some("new secret 7")).await;
    owner_patch(&stack, &alice, &id, &json!({ "isActive": false })).await;
    owner_patch(&stack, &alice, &id, &json!({ "isActive": true })).await;
    assert_code(
        &stack.items(&alias, None, Some(&cookie)).await,
        StatusCode::UNAUTHORIZED,
        "SHARE_GRANT_REQUIRED",
    );

    // An expired grant is refused.
    let cookie = stack.granted(&alias, Some("new secret 7")).await;
    stack.clock.advance(Duration::from_secs(12 * 3600 + 1));
    assert_code(
        &stack.items(&alias, None, Some(&cookie)).await,
        StatusCode::UNAUTHORIZED,
        "SHARE_GRANT_REQUIRED",
    );
}

#[tokio::test]
async fn it_public_share_password_failure_budget_is_per_share() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.stored_file(alice.id, None, "a.txt", 1).await;
    let share = stack
        .make_share(
            &alice,
            &json!({ "fileIds": [file], "password": "open sesame 7" }),
        )
        .await;
    let id = share_id(&share);
    for n in 0..50 {
        stack
            .execute(&format!(
                "INSERT INTO share_access_events (id, share_id, at, kind, counted_as)
                 VALUES ('{:032x}', '{id}', '2026-09-25T11:30:00.000Z', 'password_fail', 'none')",
                n + 1000
            ))
            .await;
    }
    // Past its budget the share slows down instead of locking everyone out:
    // with no recent wrong guess the right password still opens it.
    let alias = alias_of(&share);
    let fetched = stack
        .authorize(&alias, Some("open sesame 7"), HOST_OTHER_VISITOR)
        .await;
    assert_eq!(fetched.status, StatusCode::NO_CONTENT, "{}", fetched.text());
    // A right password is not counted as a failure.
    let failures = format!(
        "SELECT COUNT(*) FROM share_access_events WHERE share_id = '{id}' AND kind = 'password_fail'"
    );
    assert_eq!(stack.scalar_i64(&failures).await, 50);
    // Right after a wrong guess every client waits a few seconds.
    let wrong = stack
        .authorize(&alias, Some("wrong guess"), HOST_VISITOR)
        .await;
    assert_code(&wrong, StatusCode::UNAUTHORIZED, "SHARE_PASSWORD_INVALID");
    let refused = stack
        .authorize(&alias, Some("open sesame 7"), HOST_OTHER_VISITOR)
        .await;
    assert_code(&refused, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED");
    let wait = refused.retry_after().unwrap();
    assert!((1..=3).contains(&wait), "{wait}");
    stack.clock.advance(Duration::from_secs(4));
    let fetched = stack
        .authorize(&alias, Some("open sesame 7"), HOST_OTHER_VISITOR)
        .await;
    assert_eq!(fetched.status, StatusCode::NO_CONTENT, "{}", fetched.text());
}

#[tokio::test]
async fn it_public_share_parallel_wrong_passwords_cannot_overrun_the_budget() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.stored_file(alice.id, None, "a.txt", 1).await;
    let share = stack
        .make_share(
            &alice,
            &json!({ "fileIds": [file], "password": "open sesame 7" }),
        )
        .await;
    let alias = alias_of(&share);
    let results = futures_util::future::join_all(
        (0..10).map(|_| stack.authorize(&alias, Some("wrong guess"), HOST_VISITOR)),
    )
    .await;
    let refused = results
        .iter()
        .filter(|fetched| fetched.status == StatusCode::UNAUTHORIZED)
        .count();
    let limited = results
        .iter()
        .filter(|fetched| fetched.status == StatusCode::TOO_MANY_REQUESTS)
        .count();
    assert_eq!((refused, limited), (5, 5));
    let failures = "SELECT COUNT(*) FROM share_access_events WHERE kind = 'password_fail'";
    assert_eq!(stack.scalar_i64(failures).await, 5);
}

#[tokio::test]
async fn it_public_share_password_failures_lock_out_one_client() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.stored_file(alice.id, None, "a.txt", 1).await;
    let share = stack
        .make_share(
            &alice,
            &json!({ "fileIds": [file], "password": "open sesame 7" }),
        )
        .await;
    let alias = alias_of(&share);
    for _ in 0..5 {
        let wrong = stack
            .authorize(&alias, Some("wrong guess"), HOST_VISITOR)
            .await;
        assert_code(&wrong, StatusCode::UNAUTHORIZED, "SHARE_PASSWORD_INVALID");
    }
    // The sixth attempt is refused even with the right password.
    let refused = stack
        .authorize(&alias, Some("open sesame 7"), HOST_VISITOR)
        .await;
    assert_code(&refused, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED");
    assert_eq!(refused.retry_after(), Some(900));
    // Another client is not affected.
    let other = stack
        .authorize(&alias, Some("open sesame 7"), HOST_OTHER_VISITOR)
        .await;
    assert_eq!(other.status, StatusCode::NO_CONTENT, "{}", other.text());
    // The lockout ends with the window.
    stack.clock.advance(Duration::from_secs(901));
    let later = stack
        .authorize(&alias, Some("open sesame 7"), HOST_VISITOR)
        .await;
    assert_eq!(later.status, StatusCode::NO_CONTENT, "{}", later.text());
}

#[tokio::test]
async fn it_public_share_grants_are_capped_per_client() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.stored_file(alice.id, None, "a.txt", 1).await;
    let share = stack
        .make_share(&alice, &json!({ "fileIds": [file] }))
        .await;
    let alias = alias_of(&share);
    let first = stack.granted(&alias, None).await;
    for _ in 0..9 {
        stack.granted(&alias, None).await;
    }
    for _ in 0..11 {
        // Stay inside the per-client authorize rate limit.
        stack.clock.advance(Duration::from_secs(7));
        stack.granted(&alias, None).await;
    }
    assert_eq!(stack.live_grants(&share_id(&share)).await, 20);
    assert_code(
        &stack.items(&alias, None, Some(&first)).await,
        StatusCode::UNAUTHORIZED,
        "SHARE_GRANT_REQUIRED",
    );
}

#[tokio::test]
async fn it_public_share_folder_scope() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let bob = stack.member("bob", HOST_B).await;
    let shared = id_of(&stack.make(&alice, "Shared", None).await);
    let inner = id_of(&stack.make(&alice, "Inner", Some(&shared)).await);
    let deep = id_of(&stack.make(&alice, "Deep", Some(&inner)).await);
    let private = id_of(&stack.make(&alice, "Private", None).await);
    let bobs = id_of(&stack.make(&bob, "Bobs", None).await);
    let nested = stack
        .stored_file(alice.id, Some(&deep), "nested.txt", 1)
        .await;
    stack.stored_file(alice.id, Some(&inner), "b.txt", 2).await;
    stack.stored_file(alice.id, Some(&inner), "a.txt", 3).await;
    let secret = stack
        .stored_file(alice.id, Some(&private), "secret.txt", 4)
        .await;
    let loose = stack.stored_file(alice.id, None, "loose.txt", 5).await;
    let foreign = stack.stored_file(bob.id, Some(&bobs), "bob.txt", 6).await;
    let share = stack
        .make_share(&alice, &json!({ "folderIds": [shared] }))
        .await;
    let alias = alias_of(&share);
    let cookie = stack.granted(&alias, None).await;

    let listing = stack.items(&alias, Some(&inner), Some(&cookie)).await;
    assert_eq!(listing.status, StatusCode::OK, "{}", listing.text());
    let listing = listing.json();
    assert_eq!(listing["folder"], json!({ "id": inner, "name": "Inner" }));
    assert_eq!(
        listing["path"],
        json!([{ "id": shared, "name": "Shared" }, { "id": inner, "name": "Inner" }])
    );
    let names: Vec<&str> = listing["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Deep", "a.txt", "b.txt"]);
    assert_eq!(listing["items"][1]["mimeType"], "application/octet-stream");

    for folder in [private.as_str(), bobs.as_str(), "not-a-uuid"] {
        assert_code(
            &stack.items(&alias, Some(folder), Some(&cookie)).await,
            StatusCode::NOT_FOUND,
            "FOLDER_NOT_FOUND",
        );
    }
    let repeated = stack
        .public(
            Method::GET,
            &format!("{PUBLIC}/{alias}/items?folder={inner}&folder={shared}"),
            Some(&cookie),
            &[],
            None,
            HOST_VISITOR,
        )
        .await;
    assert_eq!(repeated.status, StatusCode::UNPROCESSABLE_ENTITY);

    let fetched = stack
        .content(&alias, &nested, "content", Some(&cookie), &[])
        .await;
    assert_eq!(fetched.status, StatusCode::OK, "{}", fetched.text());
    assert_eq!(&fetched.body[..], BYTES);
    assert!(fetched.headers[CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .starts_with("attachment"));

    for file in [secret.as_str(), loose.as_str(), foreign.as_str(), "nope"] {
        for kind in ["content", "preview"] {
            assert_code(
                &stack.content(&alias, file, kind, Some(&cookie), &[]).await,
                StatusCode::NOT_FOUND,
                "FILE_NOT_FOUND",
            );
        }
    }
    assert_eq!(
        stack
            .share_counter(&share_id(&share), "download_count")
            .await,
        1
    );
}

#[tokio::test]
async fn it_public_share_download_limit_and_resume() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let first = stack.stored_file(alice.id, None, "one.txt", 1).await;
    let second = stack.stored_file(alice.id, None, "two.txt", 2).await;
    let share = stack
        .make_share(
            &alice,
            &json!({ "fileIds": [first, second], "maxDownloads": 1 }),
        )
        .await;
    let alias = alias_of(&share);
    let id = share_id(&share);
    let cookie = stack.granted(&alias, None).await;

    let fetched = stack
        .content(&alias, &first, "content", Some(&cookie), &[])
        .await;
    assert_eq!(fetched.status, StatusCode::OK, "{}", fetched.text());
    assert_eq!(stack.share_counter(&id, "download_count").await, 1);
    assert_eq!(stack.events(&id, "download_single").await, 1);

    // The same (grant, file) pair resumes without being counted again.
    let resumed = stack
        .content(
            &alias,
            &first,
            "content",
            Some(&cookie),
            &[("range", "bytes=10-")],
        )
        .await;
    assert_eq!(
        resumed.status,
        StatusCode::PARTIAL_CONTENT,
        "{}",
        resumed.text()
    );
    assert_eq!(&resumed.body[..], &BYTES[10..]);
    assert_eq!(stack.share_counter(&id, "download_count").await, 1);

    // Another file would exceed the limit.
    assert_code(
        &stack
            .content(&alias, &second, "content", Some(&cookie), &[])
            .await,
        StatusCode::NOT_FOUND,
        "SHARE_NOT_AVAILABLE",
    );
    // The exhausted share issues no new grants and shows nothing to newcomers...
    assert_code(
        &stack.authorize(&alias, None, HOST_OTHER_VISITOR).await,
        StatusCode::NOT_FOUND,
        "SHARE_NOT_AVAILABLE",
    );
    assert_code(
        &stack.meta(&alias, None).await,
        StatusCode::NOT_FOUND,
        "SHARE_NOT_AVAILABLE",
    );
    // ...while the existing grant still lists and re-downloads its file.
    assert_eq!(
        stack.meta(&alias, Some(&cookie)).await.status,
        StatusCode::OK
    );
    assert_eq!(
        stack.items(&alias, None, Some(&cookie)).await.status,
        StatusCode::OK
    );
    let again = stack
        .content(&alias, &first, "content", Some(&cookie), &[])
        .await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(stack.share_counter(&id, "download_count").await, 1);
}

#[tokio::test]
async fn it_public_share_preview_shares_the_download_count() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let text = stack.stored_file(alice.id, None, "notes.txt", 1).await;
    let other = stack.stored_file(alice.id, None, "other.txt", 2).await;
    let binary = stack.stored_file(alice.id, None, "blob.bin", 3).await;
    stack
        .execute(&format!(
            "UPDATE files SET mime_type = 'text/plain' WHERE id IN ('{text}', '{other}')"
        ))
        .await;
    let share = stack
        .make_share(
            &alice,
            &json!({ "fileIds": [text, other, binary], "maxDownloads": 1 }),
        )
        .await;
    let alias = alias_of(&share);
    let id = share_id(&share);
    let cookie = stack.granted(&alias, None).await;

    // An unsupported type is refused before anything is counted.
    let refused = stack
        .content(&alias, &binary, "preview", Some(&cookie), &[])
        .await;
    assert_code(
        &refused,
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "PREVIEW_UNSUPPORTED",
    );
    assert_eq!(stack.share_counter(&id, "download_count").await, 0);

    let preview = stack
        .content(&alias, &text, "preview", Some(&cookie), &[])
        .await;
    assert_eq!(preview.status, StatusCode::OK, "{}", preview.text());
    assert_eq!(&preview.body[..], BYTES);
    assert_eq!(stack.events(&id, "preview").await, 1);
    let download = stack
        .content(&alias, &text, "content", Some(&cookie), &[])
        .await;
    assert_eq!(download.status, StatusCode::OK);
    assert_eq!(stack.share_counter(&id, "download_count").await, 1);
    assert_eq!(stack.events(&id, "download_single").await, 0);

    // A preview can never bypass the download limit.
    assert_code(
        &stack
            .content(&alias, &other, "preview", Some(&cookie), &[])
            .await,
        StatusCode::NOT_FOUND,
        "SHARE_NOT_AVAILABLE",
    );
}

#[tokio::test]
async fn it_public_share_view_counted_once_per_grant_window() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.stored_file(alice.id, None, "a.txt", 1).await;
    let share = stack
        .make_share(&alice, &json!({ "fileIds": [file], "maxViews": 2 }))
        .await;
    let alias = alias_of(&share);
    let id = share_id(&share);
    let cookie = stack.granted(&alias, None).await;
    for _ in 0..3 {
        assert_eq!(
            stack.items(&alias, None, Some(&cookie)).await.status,
            StatusCode::OK
        );
    }
    assert_eq!(stack.share_counter(&id, "view_count").await, 1);
    assert_eq!(stack.events(&id, "view").await, 1);
    assert!(stack.share_column(&id, "last_accessed_at").await.is_some());

    stack.clock.advance(Duration::from_secs(29 * 60));
    stack.items(&alias, None, Some(&cookie)).await;
    assert_eq!(stack.share_counter(&id, "view_count").await, 1);
    stack.clock.advance(Duration::from_secs(2 * 60));
    stack.items(&alias, None, Some(&cookie)).await;
    assert_eq!(stack.share_counter(&id, "view_count").await, 2);

    // The view limit is reached: no new grants, the existing one is still
    // served without being counted.
    assert_code(
        &stack.authorize(&alias, None, HOST_OTHER_VISITOR).await,
        StatusCode::NOT_FOUND,
        "SHARE_NOT_AVAILABLE",
    );
    stack.clock.advance(Duration::from_secs(31 * 60));
    assert_eq!(
        stack.items(&alias, None, Some(&cookie)).await.status,
        StatusCode::OK
    );
    assert_eq!(stack.share_counter(&id, "view_count").await, 2);
}

#[tokio::test]
async fn it_public_share_meta_owner_name_only_when_shown() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.stored_file(alice.id, None, "a.txt", 1).await;
    let hidden = stack
        .make_share(&alice, &json!({ "fileIds": [file] }))
        .await;
    let shown = stack
        .make_share(&alice, &json!({ "fileIds": [file], "showOwner": true }))
        .await;

    let meta = stack.meta(&alias_of(&hidden), None).await;
    assert_eq!(meta.status, StatusCode::OK);
    let text = meta.text();
    assert_eq!(meta.json()["ownerName"], Value::Null);
    for leak in [
        "Ada",
        "Lovelace",
        "alice",
        &alice.id.to_string(),
        &share_id(&hidden),
    ] {
        assert!(!text.contains(leak), "{leak} leaked: {text}");
    }
    let public_id = stack
        .share_column(&share_id(&hidden), "public_id")
        .await
        .unwrap();
    assert!(!text.contains(&public_id));

    let meta = stack.meta(&alias_of(&shown), None).await.json();
    assert_eq!(meta["ownerName"], "Ada Lovelace");
}

/// Entry name to payload of a served archive, after checking the archive
/// is well formed and exactly as long as announced.
fn unzipped(fetched: &Fetched) -> std::collections::BTreeMap<String, Vec<u8>> {
    assert_eq!(fetched.status, StatusCode::OK, "{}", fetched.text());
    assert_eq!(fetched.headers[CONTENT_TYPE], "application/zip");
    assert_eq!(fetched.headers[CACHE_CONTROL], "no-store");
    assert_eq!(
        fetched.headers[CONTENT_LENGTH].to_str().unwrap(),
        fetched.body.len().to_string()
    );
    let parsed =
        crate::features::downloads::zip::tests::oracle::parse_archive(&fetched.body).unwrap();
    parsed
        .tail
        .entries
        .iter()
        .zip(parsed.payloads)
        .map(|(entry, payload)| (entry.name.clone(), payload))
        .collect()
}

fn disposition(fetched: &Fetched) -> String {
    fetched.headers[CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn it_public_share_archive_whole_share_and_selection() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let shared = id_of(&stack.make(&alice, "Shared", None).await);
    let inner = id_of(&stack.make(&alice, "Inner", Some(&shared)).await);
    let deep = id_of(&stack.make(&alice, "Deep", Some(&inner)).await);
    let nested = stack
        .stored_file(alice.id, Some(&deep), "nested.txt", 1)
        .await;
    stack.stored_file(alice.id, Some(&inner), "a.txt", 2).await;
    let readme = stack.stored_file(alice.id, None, "readme.txt", 3).await;
    stack.stored_file(alice.id, None, "private.txt", 4).await;
    stack
        .execute(&format!(
            "UPDATE folders SET description = 'Deep notes' WHERE id = '{deep}'"
        ))
        .await;
    let share = stack
        .make_share(
            &alice,
            &json!({ "name": "Holiday", "fileIds": [readme], "folderIds": [shared] }),
        )
        .await;
    let alias = alias_of(&share);
    let id = share_id(&share);
    let cookie = stack.granted(&alias, None).await;

    // Listings carry descriptions and recursive folder sizes.
    let listing = stack
        .items(&alias, Some(&inner), Some(&cookie))
        .await
        .json();
    assert_eq!(listing["items"][0]["name"], "Deep");
    assert_eq!(listing["items"][0]["description"], "Deep notes");
    assert_eq!(listing["items"][0]["sizeBytes"], 42);
    let roots = stack.items(&alias, None, Some(&cookie)).await.json();
    assert_eq!(roots["items"][1]["sizeBytes"], 84);

    let whole = stack.archive(&alias, "", Some(&cookie)).await;
    let entries = unzipped(&whole);
    assert_eq!(
        entries.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "Shared/",
            "Shared/Inner/",
            "Shared/Inner/Deep/",
            "Shared/Inner/Deep/nested.txt",
            "Shared/Inner/a.txt",
            "readme.txt",
        ]
    );
    assert_eq!(entries["Shared/Inner/Deep/nested.txt"], BYTES);
    assert_eq!(entries["readme.txt"], BYTES);
    assert!(disposition(&whole).starts_with("attachment; filename=\"Holiday.zip\""));
    assert_eq!(stack.share_counter(&id, "download_count").await, 3);
    assert_eq!(stack.events(&id, "download_all").await, 3);

    // Files already counted under this grant are not counted again.
    let again = stack.archive(&alias, "", Some(&cookie)).await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(stack.share_counter(&id, "download_count").await, 3);

    // A single folder is named after itself; a file inside a selected folder
    // is written once, inside it.
    let selected = stack
        .archive(
            &alias,
            &format!("folders={inner}&files={nested},{nested}"),
            Some(&cookie),
        )
        .await;
    assert_eq!(
        unzipped(&selected)
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        [
            "Inner/",
            "Inner/Deep/",
            "Inner/Deep/nested.txt",
            "Inner/a.txt"
        ]
    );
    let single = stack
        .archive(&alias, &format!("folders={inner}"), Some(&cookie))
        .await;
    assert!(disposition(&single).starts_with("attachment; filename=\"Inner.zip\""));
    let file_only = stack
        .archive(&alias, &format!("files={readme}"), Some(&cookie))
        .await;
    assert_eq!(
        unzipped(&file_only).keys().collect::<Vec<_>>(),
        ["readme.txt"]
    );
    assert!(disposition(&file_only).starts_with("attachment; filename=\"Holiday.zip\""));

    // A newcomer's grant counts its own downloads.
    let other = stack.authorize(&alias, None, HOST_OTHER_VISITOR).await;
    let other = other.set_cookies()[0].split(';').next().unwrap().to_owned();
    let fetched = stack
        .archive(&alias, &format!("files={nested}"), Some(&other))
        .await;
    assert_eq!(fetched.status, StatusCode::OK);
    assert_eq!(stack.share_counter(&id, "download_count").await, 4);
    assert_eq!(stack.events(&id, "download_selected").await, 1);
}

#[tokio::test]
async fn it_public_share_archive_scope_grant_and_query() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let bob = stack.member("bob", HOST_B).await;
    let shared = id_of(&stack.make(&alice, "Shared", None).await);
    let private = id_of(&stack.make(&alice, "Private", None).await);
    let bobs = id_of(&stack.make(&bob, "Bobs", None).await);
    let inside = stack
        .stored_file(alice.id, Some(&shared), "inside.txt", 1)
        .await;
    let secret = stack
        .stored_file(alice.id, Some(&private), "secret.txt", 2)
        .await;
    let foreign = stack.stored_file(bob.id, Some(&bobs), "bob.txt", 3).await;
    let share = stack
        .make_share(&alice, &json!({ "folderIds": [shared] }))
        .await;
    let alias = alias_of(&share);
    let id = share_id(&share);

    assert_code(
        &stack.archive(&alias, "", None).await,
        StatusCode::UNAUTHORIZED,
        "SHARE_GRANT_REQUIRED",
    );
    assert_code(
        &stack.archive("does-not-exist", "", None).await,
        StatusCode::NOT_FOUND,
        "SHARE_NOT_AVAILABLE",
    );
    let cookie = stack.granted(&alias, None).await;
    for file in [secret.as_str(), foreign.as_str(), "not-a-uuid"] {
        assert_code(
            &stack
                .archive(&alias, &format!("files={inside},{file}"), Some(&cookie))
                .await,
            StatusCode::NOT_FOUND,
            "FILE_NOT_FOUND",
        );
    }
    for folder in [private.as_str(), bobs.as_str(), "not-a-uuid"] {
        assert_code(
            &stack
                .archive(&alias, &format!("folders={shared},{folder}"), Some(&cookie))
                .await,
            StatusCode::NOT_FOUND,
            "FOLDER_NOT_FOUND",
        );
    }
    // A folder being deleted is out of reach like any other.
    stack
        .execute(&format!(
            "UPDATE folders SET deleting = 1 WHERE id = '{shared}'"
        ))
        .await;
    assert_code(
        &stack
            .archive(&alias, &format!("folders={shared}"), Some(&cookie))
            .await,
        StatusCode::NOT_FOUND,
        "FOLDER_NOT_FOUND",
    );
    stack
        .execute(&format!(
            "UPDATE folders SET deleting = 0 WHERE id = '{shared}'"
        ))
        .await;
    assert_eq!(stack.share_counter(&id, "download_count").await, 0);

    for query in [
        "folder=x".to_owned(),
        format!("files={inside}&files={inside}"),
        format!("files={}", vec![inside.as_str(); 1001].join(",")),
    ] {
        assert_eq!(
            stack.archive(&alias, &query, Some(&cookie)).await.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{query}"
        );
    }

    // A password share needs its grant; the grant opens the archive.
    let protected = stack
        .make_share(
            &alice,
            &json!({ "folderIds": [shared], "password": "open sesame 7" }),
        )
        .await;
    let protected_alias = alias_of(&protected);
    assert_code(
        &stack.archive(&protected_alias, "", None).await,
        StatusCode::UNAUTHORIZED,
        "SHARE_GRANT_REQUIRED",
    );
    // Another share's grant is no grant here.
    assert_code(
        &stack.archive(&protected_alias, "", Some(&cookie)).await,
        StatusCode::UNAUTHORIZED,
        "SHARE_GRANT_REQUIRED",
    );
    let granted = stack.granted(&protected_alias, Some("open sesame 7")).await;
    let entries = unzipped(&stack.archive(&protected_alias, "", Some(&granted)).await);
    assert_eq!(
        entries.keys().map(String::as_str).collect::<Vec<_>>(),
        ["Shared/", "Shared/inside.txt"]
    );
}

#[tokio::test]
async fn it_public_share_archive_respects_the_download_limit() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let first = stack.stored_file(alice.id, None, "one.txt", 1).await;
    let second = stack.stored_file(alice.id, None, "two.txt", 2).await;
    let third = stack.stored_file(alice.id, None, "three.txt", 3).await;
    let share = stack
        .make_share(
            &alice,
            &json!({ "fileIds": [first, second, third], "maxDownloads": 2 }),
        )
        .await;
    let alias = alias_of(&share);
    let id = share_id(&share);
    let cookie = stack.granted(&alias, None).await;

    // Three new files do not fit a limit of two: nothing is counted.
    assert_code(
        &stack.archive(&alias, "", Some(&cookie)).await,
        StatusCode::NOT_FOUND,
        "SHARE_NOT_AVAILABLE",
    );
    assert_eq!(stack.share_counter(&id, "download_count").await, 0);

    let pair = stack
        .archive(&alias, &format!("files={first},{second}"), Some(&cookie))
        .await;
    assert_eq!(unzipped(&pair).len(), 2);
    assert_eq!(stack.share_counter(&id, "download_count").await, 2);
    // The same files again, alone or as a single download, are free...
    assert_eq!(
        stack
            .archive(&alias, &format!("files={first}"), Some(&cookie))
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        stack
            .content(&alias, &second, "content", Some(&cookie), &[])
            .await
            .status,
        StatusCode::OK
    );
    // ...while any new file is past the limit.
    assert_code(
        &stack
            .archive(&alias, &format!("files={first},{third}"), Some(&cookie))
            .await,
        StatusCode::NOT_FOUND,
        "SHARE_NOT_AVAILABLE",
    );
    assert_eq!(stack.share_counter(&id, "download_count").await, 2);
}
