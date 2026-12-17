use super::folders::{Member, HOST_A, HOST_B, HOST_WORK, SEEDED_AT};
use super::profile::assert_code;
use super::*;

const SHARES: &str = "/api/v1/shares";

impl Stack {
    pub(super) async fn seed_owned_file(
        &self,
        owner: UserId,
        folder: Option<&str>,
        name: &str,
        n: u32,
    ) -> String {
        let id = self.fresh_id();
        let object = self.fresh_id();
        let folder = folder.map_or_else(|| "NULL".to_owned(), |folder| format!("'{folder}'"));
        self.execute(&format!(
            "INSERT INTO storage_objects (id, object_key, provider, size_bytes, state, refcount, created_at, updated_at, finalized_at)
             VALUES ('{object}', 'objects/00/00/{n:032x}', 'local', 42, 'active', 1, '{SEEDED_AT}', '{SEEDED_AT}', '{SEEDED_AT}');
             INSERT INTO files (id, owner_id, folder_id, storage_object_id, name, name_normalized, size_bytes, created_at, updated_at)
             VALUES ('{id}', '{owner}', {folder}, '{object}', '{name}', '{}', 42, '{SEEDED_AT}', '{SEEDED_AT}');
             UPDATE users SET used_bytes = used_bytes + 42 WHERE id = '{owner}'",
            name.to_lowercase()
        ))
        .await;
        id
    }

    async fn share(&self, member: &Member, body: &Value) -> Fetched {
        self.api(Method::POST, SHARES, member, Some(body)).await
    }

    pub(super) async fn make_share(&self, member: &Member, body: &Value) -> Value {
        let created = self.share(member, body).await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.text());
        created.json()
    }

    pub(super) async fn share_column(&self, id: &str, column: &str) -> Option<String> {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT CAST({column} AS TEXT) FROM shares WHERE id = '{id}'"
        )))
        .fetch_optional(self.pools.reader().executor())
        .await
        .unwrap()
        .flatten()
    }

    async fn seed_grant(&self, share: &str, n: u32) {
        self.execute(&format!(
            "INSERT INTO share_grants (id, share_id, token_hash, created_at, expires_at)
             VALUES ('{}', '{share}', '{:064x}', '{SEEDED_AT}', '2099-01-01T00:00:00.000Z')",
            self.fresh_id(),
            n
        ))
        .await;
    }

    pub(super) async fn live_grants(&self, share: &str) -> i64 {
        self.scalar_i64(&format!(
            "SELECT COUNT(*) FROM share_grants WHERE share_id = '{share}' AND revoked_at IS NULL"
        ))
        .await
    }

    async fn lifetime_cap(&self, days: Option<u32>) {
        let value = days.map_or_else(|| "null".to_owned(), |days| days.to_string());
        self.execute(&format!(
            "INSERT INTO app_settings (key, group_name, value_type, value_json, is_secret, updated_at)
             VALUES ('max_public_link_lifetime_days', 'public_links', 'integer', '{value}', 0, '{SEEDED_AT}')
             ON CONFLICT (key) DO UPDATE SET value_json = excluded.value_json"
        ))
        .await;
        self.settings.reload().await.unwrap();
    }
}

fn id_of(value: &Value) -> String {
    value["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn it_share_create_detail_list_roundtrip() {
    let root = TempDir::new().unwrap();
    let mut stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let folder = id_of(&stack.make(&alice, "Reports", None).await);
    let inner = id_of(&stack.make(&alice, "2026", Some(&folder)).await);
    let file = stack.seed_owned_file(alice.id, None, "plan.pdf", 1).await;
    stack
        .seed_owned_file(alice.id, Some(&folder), "q3.pdf", 2)
        .await;
    stack
        .seed_owned_file(alice.id, Some(&inner), "q4.pdf", 3)
        .await;

    let created = stack
        .make_share(
            &alice,
            &json!({
                "name": "  Q4 report  ",
                "description": "For the board",
                "expiresAt": "2026-10-02T15:00:00+03:00",
                "password": "correct horse 7",
                "maxViews": 10,
                "fileIds": [file, file],
                "folderIds": [folder]
            }),
        )
        .await;
    let id = id_of(&created);
    assert_eq!(created["name"], "Q4 report");
    assert_eq!(created["state"], "active");
    assert_eq!(created["passwordProtected"], true);
    assert_eq!(created["expiresAt"], "2026-10-02T12:00:00.000Z");
    assert_eq!(created["maxViews"], 10);
    assert_eq!(created["maxDownloads"], Value::Null);
    assert_eq!(created["itemCount"], 2);
    assert_eq!(created["showOwner"], false);
    assert!(created.get("password").is_none());
    assert!(created.get("passwordHash").is_none());
    assert!(created.get("publicId").is_none());
    let alias = created["alias"].as_str().unwrap();
    assert_eq!(alias.len(), 10);
    let items = created["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    let kinds: Vec<&str> = items
        .iter()
        .map(|item| item["kind"].as_str().unwrap())
        .collect();
    assert!(kinds.contains(&"file") && kinds.contains(&"folder"));
    let file_item = items.iter().find(|item| item["kind"] == "file").unwrap();
    assert_eq!(file_item["targetId"], file.as_str());
    assert_eq!(file_item["name"], "plan.pdf");
    assert_eq!(file_item["sizeBytes"], 42);
    assert_eq!(file_item["fileCount"], Value::Null);
    let folder_item = items.iter().find(|item| item["kind"] == "folder").unwrap();
    assert_eq!(
        (&folder_item["sizeBytes"], &folder_item["fileCount"]),
        (&json!(84), &json!(2)),
        "a folder counts the files of its subfolders too"
    );

    let hash = stack.share_column(&id, "password_hash").await.unwrap();
    assert!(hash.starts_with("$argon2id$"), "{hash}");
    let public_id = stack.share_column(&id, "public_id").await.unwrap();
    assert_eq!(public_id.len(), 24);

    let detail = stack.read(&format!("{SHARES}/{id}"), &alice).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json(), created);

    let listed = stack.read(SHARES, &alice).await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.text());
    let page = listed.json();
    assert_eq!(page["totalCount"], 1);
    assert_eq!(page["items"][0]["id"], id.as_str());
    assert_eq!(page["items"][0]["itemCount"], 2);
    assert!(page["items"][0].get("items").is_none());

    stack.flush_audit().await;
    let rows = stack.audit_rows("SHARE_CREATED").await;
    assert_eq!(rows.len(), 1);
    let (actor, target, metadata) = &rows[0];
    assert_eq!(actor, "alice");
    assert_eq!(target.as_deref(), Some(id.as_str()));
    assert!(!metadata.contains("correct horse 7"));
    assert!(!metadata.contains(alias));
    let metadata: Value = serde_json::from_str(metadata).unwrap();
    assert_eq!(metadata["items"], 2);
    assert_eq!(metadata["password"], true);
}

#[tokio::test]
async fn it_share_ownership_404() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let bob = stack.member("bob", HOST_B).await;
    let file = stack.seed_owned_file(alice.id, None, "secret.txt", 2).await;
    let folder = id_of(&stack.make(&alice, "Private", None).await);
    let share = stack
        .make_share(&alice, &json!({ "fileIds": [file] }))
        .await;
    let id = id_of(&share);
    let item = share["items"][0]["id"].as_str().unwrap().to_owned();

    for (method, path, body) in [
        (Method::GET, format!("{SHARES}/{id}"), None),
        (
            Method::PATCH,
            format!("{SHARES}/{id}"),
            Some(json!({ "name": "x" })),
        ),
        (Method::DELETE, format!("{SHARES}/{id}"), None),
        (
            Method::PUT,
            format!("{SHARES}/{id}/password"),
            Some(json!({ "password": "abcd1234" })),
        ),
        (Method::DELETE, format!("{SHARES}/{id}/password"), None),
        (
            Method::POST,
            format!("{SHARES}/{id}/items"),
            Some(json!({ "fileIds": [file] })),
        ),
        (Method::DELETE, format!("{SHARES}/{id}/items/{item}"), None),
        (Method::GET, format!("{SHARES}/not-a-uuid"), None),
    ] {
        let fetched = stack.api(method.clone(), &path, &bob, body.as_ref()).await;
        assert_code(&fetched, StatusCode::NOT_FOUND, "SHARE_NOT_FOUND");
    }

    let foreign_file = stack.share(&bob, &json!({ "fileIds": [file] })).await;
    assert_code(&foreign_file, StatusCode::NOT_FOUND, "FILE_NOT_FOUND");
    let foreign_folder = stack.share(&bob, &json!({ "folderIds": [folder] })).await;
    assert_code(&foreign_folder, StatusCode::NOT_FOUND, "FOLDER_NOT_FOUND");
    let unknown = stack
        .share(&bob, &json!({ "fileIds": [stack.fresh_id()] }))
        .await;
    assert_code(&unknown, StatusCode::NOT_FOUND, "FILE_NOT_FOUND");

    let listed = stack.read(SHARES, &bob).await.json();
    assert_eq!(listed["totalCount"], 0);
    assert_eq!(
        stack.scalar_i64("SELECT COUNT(*) FROM shares").await,
        1,
        "no share is created by a rejected request"
    );
    let still = stack.read(&format!("{SHARES}/{id}"), &alice).await;
    assert_eq!(still.status, StatusCode::OK);
    assert_eq!(still.json()["passwordProtected"], false);
}

#[tokio::test]
async fn it_share_create_validation() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.seed_owned_file(alice.id, None, "a.txt", 3).await;

    for (body, field) in [
        (json!({}), "fileIds"),
        (json!({ "fileIds": [] }), "fileIds"),
        (json!({ "fileIds": [7] }), "fileIds"),
        (
            json!({ "fileIds": [file], "password": "1234567" }),
            "password",
        ),
        (
            json!({ "fileIds": [file], "expiresAt": "2026-09-25T11:59:59Z" }),
            "expiresAt",
        ),
        (
            json!({ "fileIds": [file], "expiresAt": "next week" }),
            "expiresAt",
        ),
        (json!({ "fileIds": [file], "maxViews": 0 }), "maxViews"),
        (
            json!({ "fileIds": [file], "maxDownloads": 0 }),
            "maxDownloads",
        ),
        (json!({ "fileIds": [file], "alias": "ab" }), "alias"),
        (json!({ "fileIds": [file], "alias": "a/b/c" }), "alias"),
        (
            json!({ "fileIds": [file], "name": "x".repeat(256) }),
            "name",
        ),
    ] {
        let fetched = stack.share(&alice, &body).await;
        assert_code(
            &fetched,
            StatusCode::UNPROCESSABLE_ENTITY,
            "VALIDATION_ERROR",
        );
        let text = fetched.text();
        assert!(text.contains(field), "{field}: {text}");
    }

    let custom = stack
        .make_share(&alice, &json!({ "fileIds": [file], "alias": "Q4-Report" }))
        .await;
    assert_eq!(custom["alias"], "q4-report");
    let taken = stack
        .share(&alice, &json!({ "fileIds": [file], "alias": "q4-REPORT" }))
        .await;
    assert_code(&taken, StatusCode::CONFLICT, "SHARE_ALIAS_TAKEN");
    for reserved in ["admin", "Login", "PALMYRA"] {
        let refused = stack
            .share(&alice, &json!({ "fileIds": [file], "alias": reserved }))
            .await;
        assert_code(&refused, StatusCode::CONFLICT, "SHARE_ALIAS_TAKEN");
    }
    assert_eq!(stack.scalar_i64("SELECT COUNT(*) FROM shares").await, 1);
}

#[tokio::test]
async fn it_share_lifetime_cap_is_enforced() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.seed_owned_file(alice.id, None, "a.txt", 4).await;
    stack.lifetime_cap(Some(7)).await;

    let open_ended = stack.share(&alice, &json!({ "fileIds": [file] })).await;
    assert_code(
        &open_ended,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    );
    let too_long = stack
        .share(
            &alice,
            &json!({ "fileIds": [file], "expiresAt": "2026-10-02T12:00:00.001Z" }),
        )
        .await;
    assert_code(
        &too_long,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    );
    let at_cap = stack
        .make_share(
            &alice,
            &json!({ "fileIds": [file], "expiresAt": "2026-10-02T12:00:00.000Z" }),
        )
        .await;
    let id = id_of(&at_cap);

    let path = format!("{SHARES}/{id}");
    let removed = stack
        .api(
            Method::PATCH,
            &path,
            &alice,
            Some(&json!({ "expiresAt": null })),
        )
        .await;
    assert_code(
        &removed,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    );
    let renamed = stack
        .api(Method::PATCH, &path, &alice, Some(&json!({ "name": "ok" })))
        .await;
    assert_eq!(
        renamed.status,
        StatusCode::OK,
        "an untouched expiry is not re-checked"
    );

    stack.lifetime_cap(None).await;
    let unlimited = stack
        .api(
            Method::PATCH,
            &path,
            &alice,
            Some(&json!({ "expiresAt": null })),
        )
        .await;
    assert_eq!(unlimited.status, StatusCode::OK, "{}", unlimited.text());
    assert_eq!(unlimited.json()["expiresAt"], Value::Null);
}

#[tokio::test]
async fn it_share_update_revokes_grants_when_access_changes() {
    let root = TempDir::new().unwrap();
    let mut stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.seed_owned_file(alice.id, None, "a.txt", 5).await;
    let share = stack
        .make_share(&alice, &json!({ "fileIds": [file] }))
        .await;
    let id = id_of(&share);
    let path = format!("{SHARES}/{id}");

    stack.seed_grant(&id, 1).await;
    let renamed = stack
        .api(
            Method::PATCH,
            &path,
            &alice,
            Some(&json!({ "name": "Renamed", "description": null, "maxDownloads": 3 })),
        )
        .await;
    assert_eq!(renamed.status, StatusCode::OK, "{}", renamed.text());
    assert_eq!(renamed.json()["maxDownloads"], 3);
    assert_eq!(
        stack.live_grants(&id).await,
        1,
        "a cosmetic change keeps visitors in"
    );

    let moved = stack
        .api(
            Method::PATCH,
            &path,
            &alice,
            Some(&json!({ "alias": "new-link" })),
        )
        .await;
    assert_eq!(moved.json()["alias"], "new-link");
    assert_eq!(stack.live_grants(&id).await, 0);

    stack.seed_grant(&id, 2).await;
    let off = stack
        .api(
            Method::PATCH,
            &path,
            &alice,
            Some(&json!({ "isActive": false })),
        )
        .await;
    assert_eq!(off.json()["state"], "inactive");
    assert_eq!(stack.live_grants(&id).await, 0);

    stack.seed_grant(&id, 3).await;
    let locked = stack
        .api(
            Method::PUT,
            &format!("{path}/password"),
            &alice,
            Some(&json!({ "password": "hunter2hunter2" })),
        )
        .await;
    assert_eq!(locked.json()["passwordProtected"], true);
    assert_eq!(stack.live_grants(&id).await, 0);
    let short = stack
        .api(
            Method::PUT,
            &format!("{path}/password"),
            &alice,
            Some(&json!({ "password": "short" })),
        )
        .await;
    assert_code(&short, StatusCode::UNPROCESSABLE_ENTITY, "VALIDATION_ERROR");

    stack.seed_grant(&id, 4).await;
    let unlocked = stack
        .api(Method::DELETE, &format!("{path}/password"), &alice, None)
        .await;
    assert_eq!(unlocked.json()["passwordProtected"], false);
    assert_eq!(stack.share_column(&id, "password_hash").await, None);
    assert_eq!(stack.live_grants(&id).await, 0);

    let other = stack
        .make_share(&alice, &json!({ "fileIds": [file], "alias": "taken-one" }))
        .await;
    let clash = stack
        .api(
            Method::PATCH,
            &path,
            &alice,
            Some(&json!({ "alias": "TAKEN-ONE" })),
        )
        .await;
    assert_code(&clash, StatusCode::CONFLICT, "SHARE_ALIAS_TAKEN");
    assert_eq!(other["alias"], "taken-one");
    let reserved = stack
        .api(
            Method::PATCH,
            &path,
            &alice,
            Some(&json!({ "alias": "Security" })),
        )
        .await;
    assert_code(&reserved, StatusCode::CONFLICT, "SHARE_ALIAS_TAKEN");
    let same = stack
        .api(
            Method::PATCH,
            &path,
            &alice,
            Some(&json!({ "alias": "new-link" })),
        )
        .await;
    assert_eq!(
        same.status,
        StatusCode::OK,
        "keeping the own alias is not a clash"
    );
    let empty = stack
        .api(Method::PATCH, &path, &alice, Some(&json!({})))
        .await;
    assert_code(&empty, StatusCode::UNPROCESSABLE_ENTITY, "VALIDATION_ERROR");

    stack.flush_audit().await;
    let updates = stack.audit_rows("SHARE_UPDATED").await;
    assert_eq!(updates.len(), 4, "cosmetic, alias, deactivate, same alias");
    assert!(updates
        .iter()
        .all(|(_, _, metadata)| !metadata.contains("new-link")));
    let passwords = stack.audit_rows("SHARE_PASSWORD_CHANGED").await;
    assert_eq!(passwords.len(), 2);
    assert!(passwords
        .iter()
        .all(|(_, _, metadata)| !metadata.contains("hunter2")));
}

#[tokio::test]
async fn it_share_items_add_remove_and_detach() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let first = stack.seed_owned_file(alice.id, None, "one.txt", 6).await;
    let second = stack.seed_owned_file(alice.id, None, "two.txt", 7).await;
    let share = stack
        .make_share(&alice, &json!({ "fileIds": [first] }))
        .await;
    let id = id_of(&share);
    let items = format!("{SHARES}/{id}/items");

    let added = stack
        .api(
            Method::POST,
            &items,
            &alice,
            Some(&json!({ "fileIds": [first, second] })),
        )
        .await;
    assert_eq!(added.status, StatusCode::OK, "{}", added.text());
    assert_eq!(
        added.json()["itemCount"],
        2,
        "an item already shared is ignored"
    );

    let second_item = added.json()["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["targetId"] == second.as_str())
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let removed = stack
        .api(
            Method::DELETE,
            &format!("{items}/{second_item}"),
            &alice,
            None,
        )
        .await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    let again = stack
        .api(
            Method::DELETE,
            &format!("{items}/{second_item}"),
            &alice,
            None,
        )
        .await;
    assert_code(&again, StatusCode::NOT_FOUND, "NOT_FOUND");
    assert_eq!(
        stack
            .scalar_i64(&format!("SELECT COUNT(*) FROM files WHERE id = '{second}'"))
            .await,
        1,
        "unsharing never deletes the file"
    );

    let deleted = stack
        .api(
            Method::DELETE,
            &format!("/api/v1/files/{first}"),
            &alice,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.text());
    let detail = stack.read(&format!("{SHARES}/{id}"), &alice).await.json();
    assert_eq!(detail["itemCount"], 0);
    assert_eq!(detail["items"], json!([]));
}

#[tokio::test]
async fn it_share_delete_cascades_and_keeps_files() {
    let root = TempDir::new().unwrap();
    let mut stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.seed_owned_file(alice.id, None, "keep.txt", 8).await;
    let share = stack
        .make_share(&alice, &json!({ "fileIds": [file] }))
        .await;
    let id = id_of(&share);
    stack.seed_grant(&id, 9).await;

    let deleted = stack
        .api(Method::DELETE, &format!("{SHARES}/{id}"), &alice, None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let gone = stack.read(&format!("{SHARES}/{id}"), &alice).await;
    assert_code(&gone, StatusCode::NOT_FOUND, "SHARE_NOT_FOUND");
    let twice = stack
        .api(Method::DELETE, &format!("{SHARES}/{id}"), &alice, None)
        .await;
    assert_code(&twice, StatusCode::NOT_FOUND, "SHARE_NOT_FOUND");
    for table in ["share_items", "share_grants"] {
        assert_eq!(
            stack
                .scalar_i64(&format!(
                    "SELECT COUNT(*) FROM {table} WHERE share_id = '{id}'"
                ))
                .await,
            0,
            "{table}"
        );
    }
    assert_eq!(
        stack
            .scalar_i64(&format!("SELECT COUNT(*) FROM files WHERE id = '{file}'"))
            .await,
        1
    );
    stack.flush_audit().await;
    assert_eq!(stack.audit_rows("SHARE_DELETED").await.len(), 1);
}

#[tokio::test]
async fn it_share_create_is_idempotent() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.seed_owned_file(alice.id, None, "a.txt", 10).await;
    let body = json!({ "fileIds": [file], "password": "do-not-store-me-7" });

    let send = || {
        let creds = &alice.creds;
        let request = Request::builder()
            .method(Method::POST)
            .uri(SHARES)
            .header(ORIGIN, BASE_URL)
            .header(CSRF_HEADER, &creds.csrf)
            .header(CONTENT_TYPE, "application/json")
            .header(
                COOKIE,
                format!(
                    "palmyra_session={}; palmyra_csrf={}",
                    creds.session, creds.csrf
                ),
            )
            .header("idempotency-key", "share-create-key-0001-aaaaaaaaaaaa")
            .body(Body::from(body.to_string()))
            .unwrap();
        stack.send(with_peer(request, HOST_WORK))
    };
    let first = send().await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.text());
    let replay = send().await;
    assert_eq!(replay.status, StatusCode::CREATED);
    assert_eq!(replay.json()["id"], first.json()["id"]);
    assert_eq!(stack.scalar_i64("SELECT COUNT(*) FROM shares").await, 1);
}
