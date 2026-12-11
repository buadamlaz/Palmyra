use super::finalize::Rig;
use super::folders::{Member, HOST_B};
use super::profile::assert_code;
use super::tus::{header, metadata, upload_id_of, TusReq};
use super::*;
use crate::domain::clock::Clock;
use crate::domain::time::Timestamp;

const OWNER_API: &str = "/api/v1/reverse-shares";
const RECEIVED: &str = "/api/v1/received-files";
const PUBLIC: &str = "/api/v1/public/reverse-shares";
const HOST_UPLOADER: u8 = 50;

/// What an anonymous uploader holds: the session cookie and a CSRF pair.
struct Visitor {
    session: Option<String>,
    csrf: String,
}

impl Visitor {
    fn cookie(&self) -> String {
        match &self.session {
            Some(session) => format!("{session}; palmyra_csrf={}", self.csrf),
            None => format!("palmyra_csrf={}", self.csrf),
        }
    }
}

fn cookie_pair(set: &str) -> String {
    set.split(';').next().unwrap().to_owned()
}

impl Stack {
    async fn rs_create(&self, member: &Member, body: &Value) -> Value {
        let created = self.api(Method::POST, OWNER_API, member, Some(body)).await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.text());
        created.json()
    }

    async fn anonymous(
        &self,
        method: Method,
        path: &str,
        visitor: Option<&Visitor>,
        body: Option<&Value>,
    ) -> Fetched {
        let mut builder = Request::builder()
            .method(method.clone())
            .uri(path)
            .header(ORIGIN, BASE_URL);
        if let Some(visitor) = visitor {
            builder = builder.header(COOKIE, visitor.cookie());
            if method != Method::GET {
                builder = builder.header(CSRF_HEADER, visitor.csrf.as_str());
            }
        }
        let body = match body {
            Some(body) => {
                builder = builder.header(CONTENT_TYPE, "application/json");
                Body::from(body.to_string())
            }
            None => Body::empty(),
        };
        self.send(with_peer(builder.body(body).unwrap(), HOST_UPLOADER))
            .await
    }

    /// Reads the page, which also hands out the anonymous CSRF cookie.
    async fn visit(&self, alias: &str) -> Visitor {
        let meta = self
            .anonymous(Method::GET, &format!("{PUBLIC}/{alias}"), None, None)
            .await;
        assert_eq!(meta.status, StatusCode::OK, "{}", meta.text());
        let csrf = meta
            .set_cookies()
            .iter()
            .find(|cookie| cookie.starts_with("palmyra_csrf="))
            .map(|cookie| cookie_pair(cookie)["palmyra_csrf=".len()..].to_owned())
            .expect("the page issues an anonymous CSRF cookie");
        Visitor {
            session: None,
            csrf,
        }
    }

    async fn rs_start(&self, alias: &str, visitor: &Visitor, body: &Value) -> Fetched {
        self.anonymous(
            Method::POST,
            &format!("{PUBLIC}/{alias}/sessions"),
            Some(visitor),
            Some(body),
        )
        .await
    }

    async fn rs_opened(&self, alias: &str, body: &Value) -> Visitor {
        let mut visitor = self.visit(alias).await;
        let started = self.rs_start(alias, &visitor, body).await;
        assert_eq!(started.status, StatusCode::CREATED, "{}", started.text());
        let set = started
            .set_cookies()
            .into_iter()
            .find(|cookie| cookie.starts_with("palmyra_rs_"))
            .expect("the session cookie");
        assert!(set.contains("HttpOnly"), "{set}");
        assert!(set.contains("SameSite=Strict"), "{set}");
        assert!(set.contains("Path=/api/v1/public/reverse-shares"), "{set}");
        visitor.session = Some(cookie_pair(&set));
        visitor
    }

    async fn rs_transfer(&self, alias: &str, visitor: &Visitor, files: &[(&str, u64)]) -> Fetched {
        let files: Vec<Value> = files
            .iter()
            .enumerate()
            .map(|(n, (name, size))| json!({ "clientId": format!("c{n}"), "name": name, "sizeBytes": size }))
            .collect();
        self.anonymous(
            Method::POST,
            &format!("{PUBLIC}/{alias}/transfers"),
            Some(visitor),
            Some(&json!({ "files": files })),
        )
        .await
    }

    /// Plans, creates and fully sends one file; returns the transfer view.
    async fn rs_upload(&self, alias: &str, visitor: &Visitor, name: &str, data: &[u8]) -> Value {
        let planned = self
            .rs_transfer(alias, visitor, &[(name, data.len() as u64)])
            .await;
        assert_eq!(planned.status, StatusCode::CREATED, "{}", planned.text());
        let view = planned.json();
        let session = view["id"].as_str().unwrap().to_owned();
        let item = view["files"][0]["itemId"].as_str().unwrap().to_owned();
        let mount = view["files"][0]["tus"]["createUrl"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(mount, format!("{PUBLIC}/{alias}/uploads/tus"));
        let created = self
            .tus_send(
                TusReq::anonymous(Method::POST, &mount)
                    .header("cookie", &visitor.cookie())
                    .header("x-palmyra-csrf", &visitor.csrf)
                    .header("upload-length", &data.len().to_string())
                    .header("upload-metadata", &metadata(&session, &item, name, &[])),
            )
            .await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.text());
        assert!(header(&created, "location").contains(&mount));
        let upload = upload_id_of(&created);
        let patched = self
            .tus_send(
                TusReq::anonymous(Method::PATCH, &format!("{mount}/{upload}"))
                    .header("cookie", &visitor.cookie())
                    .header("x-palmyra-csrf", &visitor.csrf)
                    .header("upload-offset", "0")
                    .bytes(data),
            )
            .await;
        assert_eq!(patched.status, StatusCode::NO_CONTENT, "{}", patched.text());
        view
    }

    async fn rs_scalar(&self, sql: &str) -> i64 {
        self.scalar_i64(sql).await
    }
}

fn alias_of(view: &Value) -> String {
    view["alias"].as_str().unwrap().to_owned()
}

fn id_of(view: &Value) -> String {
    view["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn it_rs_owner_crud_and_isolation() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let bob = stack.member("bob", HOST_B).await;
    let created = stack
        .rs_create(
            &rig.alice,
            &json!({ "name": "Inbox", "alias": "Alice-Inbox", "password": "correct horse 7", "allowedExtensions": [".PDF", "jpg"], "maxFiles": 3 }),
        )
        .await;
    assert_eq!(created["alias"], "alice-inbox");
    assert_eq!(created["state"], "active");
    assert_eq!(created["passwordProtected"], true);
    assert_eq!(created["allowedExtensions"], json!(["pdf", "jpg"]));
    assert_eq!(created["nameField"], "optional");
    assert_eq!(created["notifyOwner"], true);
    let id = id_of(&created);
    let path = format!("{OWNER_API}/{id}");

    let taken = stack
        .api(
            Method::POST,
            OWNER_API,
            &bob,
            Some(&json!({ "alias": "alice-inbox" })),
        )
        .await;
    assert_code(&taken, StatusCode::CONFLICT, "SHARE_ALIAS_TAKEN");

    let listed = stack.read(OWNER_API, &rig.alice).await;
    assert_eq!(listed.json()["items"].as_array().unwrap().len(), 1);
    assert_eq!(stack.read(OWNER_API, &bob).await.json()["items"], json!([]));
    assert_code(
        &stack.read(&path, &bob).await,
        StatusCode::NOT_FOUND,
        "REVERSE_SHARE_NOT_FOUND",
    );
    assert_code(
        &stack.api(Method::DELETE, &path, &bob, None).await,
        StatusCode::NOT_FOUND,
        "REVERSE_SHARE_NOT_FOUND",
    );

    let patched = stack
        .api(
            Method::PATCH,
            &path,
            &rig.alice,
            Some(&json!({ "maxFiles": null, "nameField": "required", "isActive": false })),
        )
        .await;
    assert_eq!(patched.status, StatusCode::OK, "{}", patched.text());
    assert_eq!(patched.json()["maxFiles"], Value::Null);
    assert_eq!(patched.json()["state"], "inactive");
    let invalid = stack
        .api(Method::PATCH, &path, &rig.alice, Some(&json!({})))
        .await;
    assert_code(
        &invalid,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    );

    let removed = stack
        .api(
            Method::DELETE,
            &format!("{path}/password"),
            &rig.alice,
            None,
        )
        .await;
    assert_eq!(removed.json()["passwordProtected"], false);
    let short = stack
        .api(
            Method::PUT,
            &format!("{path}/password"),
            &rig.alice,
            Some(&json!({ "password": "short" })),
        )
        .await;
    assert_code(&short, StatusCode::UNPROCESSABLE_ENTITY, "VALIDATION_ERROR");
    let set = stack
        .api(
            Method::PUT,
            &format!("{path}/password"),
            &rig.alice,
            Some(&json!({ "password": "a long secret 7" })),
        )
        .await;
    assert_eq!(set.json()["passwordProtected"], true);

    let deleted = stack.api(Method::DELETE, &path, &rig.alice, None).await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.text());
    assert_code(
        &stack.read(&path, &rig.alice).await,
        StatusCode::NOT_FOUND,
        "REVERSE_SHARE_NOT_FOUND",
    );
    assert_eq!(
        stack.rs_scalar("SELECT COUNT(*) FROM reverse_shares").await,
        0,
        "an unused link is purged"
    );
    let actions = stack
        .rs_scalar("SELECT COUNT(*) FROM audit_events WHERE action LIKE 'REVERSE_SHARE_%'")
        .await;
    assert!(actions >= 4, "{actions}");
}

#[tokio::test]
async fn it_rs_public_meta_answers_uniformly() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let unknown = stack
        .anonymous(Method::GET, &format!("{PUBLIC}/nobody-here"), None, None)
        .await;
    assert_code(&unknown, StatusCode::NOT_FOUND, "REVERSE_SHARE_NOT_FOUND");

    let view = stack
        .rs_create(
            &rig.alice,
            &json!({ "maxFiles": 5, "maxFileSizeBytes": 1000, "emailField": "hidden" }),
        )
        .await;
    let alias = alias_of(&view);
    let meta = stack
        .anonymous(Method::GET, &format!("{PUBLIC}/{alias}"), None, None)
        .await;
    assert_eq!(meta.status, StatusCode::OK, "{}", meta.text());
    let body = meta.json();
    assert_eq!(body["passwordRequired"], false);
    assert_eq!(body["remainingFiles"], 5);
    assert_eq!(body["maxFileSizeBytes"], 1000);
    assert_eq!(body["emailField"], "hidden");
    assert_eq!(body["sessionActive"], false);
    for leaked in ["id", "owner", "ownerId", "fileCount", "publicId"] {
        assert!(body.get(leaked).is_none(), "{leaked} leaked");
    }

    let id = id_of(&view);
    stack
        .execute(&format!(
            "UPDATE reverse_shares SET expires_at = '2000-01-01T00:00:00.000Z' WHERE id = '{id}'"
        ))
        .await;
    assert_code(
        &stack
            .anonymous(Method::GET, &format!("{PUBLIC}/{alias}"), None, None)
            .await,
        StatusCode::GONE,
        "REVERSE_SHARE_EXPIRED",
    );
    stack
        .execute(&format!(
            "UPDATE reverse_shares SET expires_at = NULL, is_active = 0 WHERE id = '{id}'"
        ))
        .await;
    assert_code(
        &stack
            .anonymous(Method::GET, &format!("{PUBLIC}/{alias}"), None, None)
            .await,
        StatusCode::GONE,
        "REVERSE_SHARE_INACTIVE",
    );
    stack
        .execute(&format!(
            "UPDATE reverse_shares SET is_active = 1 WHERE id = '{id}';
             UPDATE users SET is_active = 0, deactivated_at = created_at WHERE id = '{}'",
            rig.alice.id
        ))
        .await;
    assert_code(
        &stack
            .anonymous(Method::GET, &format!("{PUBLIC}/{alias}"), None, None)
            .await,
        StatusCode::GONE,
        "REVERSE_SHARE_INACTIVE",
    );
}

#[tokio::test]
async fn it_rs_password_failures_lock_out_the_client() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack
        .rs_create(&rig.alice, &json!({ "password": "open sesame 7" }))
        .await;
    let alias = alias_of(&view);
    let visitor = stack.visit(&alias).await;
    for _ in 0..5 {
        assert_code(
            &stack
                .rs_start(&alias, &visitor, &json!({ "password": "wrong guess" }))
                .await,
            StatusCode::UNAUTHORIZED,
            "SHARE_PASSWORD_INVALID",
        );
    }
    // The sixth attempt is refused even with the right password.
    let refused = stack
        .rs_start(&alias, &visitor, &json!({ "password": "open sesame 7" }))
        .await;
    assert_code(&refused, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED");
    assert_eq!(refused.retry_after(), Some(900));
    // The lockout ends with the window.
    stack.clock.advance(Duration::from_secs(901));
    let later = stack
        .rs_start(&alias, &visitor, &json!({ "password": "open sesame 7" }))
        .await;
    assert_eq!(later.status, StatusCode::CREATED, "{}", later.text());
}

#[tokio::test]
async fn it_rs_password_gate_and_failure_budget() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack
        .rs_create(&rig.alice, &json!({ "password": "open sesame 7" }))
        .await;
    let alias = alias_of(&view);
    let visitor = stack.visit(&alias).await;
    assert_code(
        &stack.rs_start(&alias, &visitor, &json!({})).await,
        StatusCode::UNAUTHORIZED,
        "SHARE_PASSWORD_INVALID",
    );
    assert_code(
        &stack
            .rs_start(&alias, &visitor, &json!({ "password": "wrong guess" }))
            .await,
        StatusCode::UNAUTHORIZED,
        "SHARE_PASSWORD_INVALID",
    );
    // No session yet: every upload route refuses.
    assert_code(
        &stack.rs_transfer(&alias, &visitor, &[("a.txt", 1)]).await,
        StatusCode::UNAUTHORIZED,
        "REVERSE_SHARE_SESSION_REQUIRED",
    );
    let opened = stack
        .rs_opened(&alias, &json!({ "password": "open sesame 7" }))
        .await;
    let meta = stack
        .anonymous(
            Method::GET,
            &format!("{PUBLIC}/{alias}"),
            Some(&opened),
            None,
        )
        .await;
    assert_eq!(meta.json()["sessionActive"], true);

    let id = id_of(&view);
    let now = Timestamp::try_from(stack.clock.now()).unwrap().to_string();
    for _ in 0..50 {
        stack
            .execute(&format!(
                "INSERT INTO reverse_share_password_failures (id, reverse_share_id, occurred_at)
                 VALUES ('{}', '{id}', '{now}')",
                stack.fresh_id()
            ))
            .await;
    }
    let limited = stack
        .rs_start(&alias, &visitor, &json!({ "password": "open sesame 7" }))
        .await;
    assert_code(&limited, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED");
    assert!(limited.headers.get("retry-after").is_some());

    // Changing the password ends the open session.
    let changed = stack
        .api(
            Method::PUT,
            &format!("{OWNER_API}/{id}/password"),
            &rig.alice,
            Some(&json!({ "password": "new secret 7!" })),
        )
        .await;
    assert_eq!(changed.status, StatusCode::OK);
    assert_code(
        &stack.rs_transfer(&alias, &opened, &[("a.txt", 1)]).await,
        StatusCode::UNAUTHORIZED,
        "REVERSE_SHARE_SESSION_REQUIRED",
    );
}

#[tokio::test]
async fn it_rs_uploader_fields_follow_the_link() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack
        .rs_create(
            &rig.alice,
            &json!({ "nameField": "required", "emailField": "hidden", "descriptionField": "optional" }),
        )
        .await;
    let alias = alias_of(&view);
    let visitor = stack.visit(&alias).await;
    for body in [
        json!({}),
        json!({ "uploaderName": "Eve", "uploaderEmail": "eve@example.com" }),
        json!({ "uploaderName": "Eve", "locale": "xx-XX" }),
    ] {
        assert_code(
            &stack.rs_start(&alias, &visitor, &body).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "VALIDATION_ERROR",
        );
    }
    let open = stack
        .rs_start(
            &alias,
            &visitor,
            &json!({ "uploaderName": "Eve", "description": "notes" }),
        )
        .await;
    assert_eq!(open.status, StatusCode::CREATED, "{}", open.text());

    let email_view = stack
        .rs_create(&rig.alice, &json!({ "emailField": "required" }))
        .await;
    let email_alias = alias_of(&email_view);
    let visitor = stack.visit(&email_alias).await;
    assert_code(
        &stack
            .rs_start(
                &email_alias,
                &visitor,
                &json!({ "uploaderEmail": "not-an-email" }),
            )
            .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    );
}

#[tokio::test]
async fn it_rs_anonymous_upload_reaches_the_owner() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack
        .rs_create(
            &rig.alice,
            &json!({ "name": "Tax papers", "allowedExtensions": ["txt"] }),
        )
        .await;
    let alias = alias_of(&view);
    let id = id_of(&view);
    let visitor = stack
        .rs_opened(
            &alias,
            &json!({ "uploaderName": "Eve", "uploaderEmail": "eve@example.com" }),
        )
        .await;
    let data = b"hello from an anonymous uploader";
    let transfer = stack.rs_upload(&alias, &visitor, "Report.TXT", data).await;
    rig.settle().await;
    let session = id_of(&transfer);
    let completed = stack
        .anonymous(
            Method::POST,
            &format!("{PUBLIC}/{alias}/transfers/{session}/complete"),
            Some(&visitor),
            None,
        )
        .await;
    assert_eq!(completed.status, StatusCode::OK, "{}", completed.text());
    assert_eq!(completed.json()["state"], "completed");
    assert_eq!(completed.json()["files"][0]["fileId"], Value::Null);

    assert_eq!(
        stack
            .rs_scalar(&format!(
                "SELECT COUNT(*) FROM received_files WHERE reverse_share_id = '{id}'
                   AND name = 'Report.TXT' AND uploader_name = 'Eve'
                   AND uploader_email = 'eve@example.com' AND size_bytes = {}",
                data.len()
            ))
            .await,
        1
    );
    assert_eq!(
        stack
            .rs_scalar(&format!(
                "SELECT file_count FROM reverse_shares WHERE id = '{id}'"
            ))
            .await,
        1
    );
    assert_eq!(
        stack.rs_scalar("SELECT COUNT(*) FROM files").await,
        0,
        "nothing lands in My Files"
    );

    let finished = stack
        .anonymous(
            Method::POST,
            &format!("{PUBLIC}/{alias}/sessions/current/complete"),
            Some(&visitor),
            None,
        )
        .await;
    assert_eq!(finished.status, StatusCode::OK, "{}", finished.text());
    assert_eq!(finished.json()["filesUploaded"], 1);
    assert!(finished
        .set_cookies()
        .iter()
        .any(|cookie| cookie.starts_with("palmyra_rs_") && cookie.contains("Max-Age=0")));
    assert_eq!(
        stack
            .rs_scalar(
                "SELECT COUNT(*) FROM email_outbox WHERE kind = 'reverse_share_owner_notify'"
            )
            .await,
        1
    );
    assert_eq!(
        stack
            .rs_scalar("SELECT COUNT(*) FROM audit_events WHERE action IN ('RECEIVED_FILE_UPLOADED', 'REVERSE_SHARE_UPLOAD_COMPLETED')")
            .await,
        2
    );

    // The owner sees, reads, archives, copies and deletes it.
    let files = stack
        .read(&format!("{OWNER_API}/{id}/files"), &rig.alice)
        .await;
    assert_eq!(files.status, StatusCode::OK, "{}", files.text());
    let received = files.json()[0]["id"].as_str().unwrap().to_owned();
    assert_eq!(files.json()[0]["uploaderName"], "Eve");
    let bob = stack.member("bob", HOST_B).await;
    assert_code(
        &stack.read(&format!("{OWNER_API}/{id}/files"), &bob).await,
        StatusCode::NOT_FOUND,
        "REVERSE_SHARE_NOT_FOUND",
    );
    assert_code(
        &stack
            .read(&format!("{RECEIVED}/{received}/content"), &bob)
            .await,
        StatusCode::NOT_FOUND,
        "FILE_NOT_FOUND",
    );
    let content = stack
        .read(&format!("{RECEIVED}/{received}/content"), &rig.alice)
        .await;
    assert_eq!(content.status, StatusCode::OK, "{}", content.text());
    assert_eq!(&content.body[..], data);
    let preview = stack
        .read(&format!("{RECEIVED}/{received}/preview"), &rig.alice)
        .await;
    assert_eq!(preview.status, StatusCode::OK, "{}", preview.text());
    let archive = stack
        .read(&format!("{OWNER_API}/{id}/archive"), &rig.alice)
        .await;
    assert_eq!(archive.status, StatusCode::OK, "{}", archive.text());
    assert_eq!(header(&archive, "content-type"), "application/zip");
    assert!(archive.body.windows(10).any(|w| w == b"Report.TXT"));

    let used_before = stack
        .rs_scalar(&format!(
            "SELECT used_bytes FROM users WHERE id = '{}'",
            rig.alice.id
        ))
        .await;
    let copied = stack
        .api(
            Method::POST,
            &format!("{RECEIVED}/{received}/copy"),
            &rig.alice,
            Some(&json!({ "folderId": null })),
        )
        .await;
    assert_eq!(copied.status, StatusCode::CREATED, "{}", copied.text());
    let file = copied.json()["fileId"].as_str().unwrap().to_owned();
    let copy = stack
        .read(&format!("/api/v1/files/{file}/content"), &rig.alice)
        .await;
    assert_eq!(&copy.body[..], data);
    assert_eq!(
        stack
            .rs_scalar(&format!(
                "SELECT used_bytes FROM users WHERE id = '{}'",
                rig.alice.id
            ))
            .await,
        used_before + data.len() as i64
    );

    let deleted = stack
        .api(
            Method::DELETE,
            &format!("{RECEIVED}/{received}"),
            &rig.alice,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.text());
    assert_eq!(
        stack
            .rs_scalar(&format!(
                "SELECT file_count FROM reverse_shares WHERE id = '{id}'"
            ))
            .await,
        0
    );
    assert_eq!(
        stack
            .rs_scalar(&format!(
                "SELECT used_bytes FROM users WHERE id = '{}'",
                rig.alice.id
            ))
            .await,
        used_before
    );
    assert_code(
        &stack
            .read(&format!("{RECEIVED}/{received}/content"), &rig.alice)
            .await,
        StatusCode::NOT_FOUND,
        "FILE_NOT_FOUND",
    );
}

#[tokio::test]
async fn it_rs_limits_are_enforced_at_admission() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack
        .rs_create(
            &rig.alice,
            &json!({ "maxFiles": 2, "maxFileSizeBytes": 10, "allowedExtensions": ["pdf"] }),
        )
        .await;
    let alias = alias_of(&view);
    let visitor = stack.rs_opened(&alias, &json!({})).await;
    assert_code(
        &stack.rs_transfer(&alias, &visitor, &[("a.txt", 1)]).await,
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "REVERSE_SHARE_FILE_TYPE_NOT_ALLOWED",
    );
    assert_code(
        &stack
            .rs_transfer(&alias, &visitor, &[("a.pdf.exe", 1)])
            .await,
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "REVERSE_SHARE_FILE_TYPE_NOT_ALLOWED",
    );
    assert_code(
        &stack.rs_transfer(&alias, &visitor, &[("a.PDF", 11)]).await,
        StatusCode::PAYLOAD_TOO_LARGE,
        "FILE_TOO_LARGE",
    );
    assert_code(
        &stack
            .rs_transfer(
                &alias,
                &visitor,
                &[("a.pdf", 1), ("b.pdf", 1), ("c.pdf", 1)],
            )
            .await,
        StatusCode::CONFLICT,
        "REVERSE_SHARE_LIMIT_REACHED",
    );
    let first = stack
        .rs_transfer(&alias, &visitor, &[("a.pdf", 1), ("b.pdf", 1)])
        .await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.text());
    // The planned files are still uploading and count against the limit.
    assert_code(
        &stack.rs_transfer(&alias, &visitor, &[("c.pdf", 1)]).await,
        StatusCode::CONFLICT,
        "REVERSE_SHARE_LIMIT_REACHED",
    );
    let folder = stack
        .anonymous(
            Method::POST,
            &format!("{PUBLIC}/{alias}/transfers"),
            Some(&visitor),
            Some(&json!({ "files": [{ "clientId": "d", "name": "d.pdf", "sizeBytes": 1, "relativePath": "x/d.pdf" }] })),
        )
        .await;
    assert_code(
        &folder,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    );

    let quota_view = stack.rs_create(&rig.alice, &json!({})).await;
    let quota_alias = alias_of(&quota_view);
    stack
        .execute(&format!(
            "UPDATE users SET quota_override_mode = 'bytes', quota_bytes = 5 WHERE id = '{}'",
            rig.alice.id
        ))
        .await;
    let visitor = stack.rs_opened(&quota_alias, &json!({})).await;
    assert_code(
        &stack
            .rs_transfer(&quota_alias, &visitor, &[("big.bin", 6)])
            .await,
        StatusCode::INSUFFICIENT_STORAGE,
        "QUOTA_EXCEEDED",
    );
}

#[tokio::test]
async fn it_rs_link_is_checked_again_when_a_file_is_stored() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack.rs_create(&rig.alice, &json!({})).await;
    let alias = alias_of(&view);
    let id = id_of(&view);
    let visitor = stack.rs_opened(&alias, &json!({})).await;
    let transfer = {
        let planned = stack
            .rs_transfer(&alias, &visitor, &[("notes.txt", 4)])
            .await;
        assert_eq!(planned.status, StatusCode::CREATED, "{}", planned.text());
        // The owner narrows the link after the batch was admitted.
        stack
            .execute(&format!(
                "UPDATE reverse_shares SET allowed_extensions = '[\"pdf\"]' WHERE id = '{id}'"
            ))
            .await;
        planned.json()
    };
    let session = id_of(&transfer);
    let item = transfer["files"][0]["itemId"].as_str().unwrap().to_owned();
    let mount = format!("{PUBLIC}/{alias}/uploads/tus");
    let created = stack
        .tus_send(
            TusReq::anonymous(Method::POST, &mount)
                .header("cookie", &visitor.cookie())
                .header("x-palmyra-csrf", &visitor.csrf)
                .header("upload-length", "4")
                .header(
                    "upload-metadata",
                    &metadata(&session, &item, "notes.txt", &[]),
                ),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text());
    let upload = upload_id_of(&created);
    let _ = stack
        .tus_send(
            TusReq::anonymous(Method::PATCH, &format!("{mount}/{upload}"))
                .header("cookie", &visitor.cookie())
                .header("x-palmyra-csrf", &visitor.csrf)
                .header("upload-offset", "0")
                .bytes(b"abcd"),
        )
        .await;
    rig.settle().await;
    let (state, code): (String, Option<String>) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT state, error_code FROM transfer_session_files WHERE id = '{item}'"
    )))
    .fetch_one(stack.pools.reader().executor())
    .await
    .unwrap();
    assert_eq!(state, "failed");
    assert_eq!(code.as_deref(), Some("REVERSE_SHARE_FILE_TYPE_NOT_ALLOWED"));
    assert_eq!(
        stack.rs_scalar("SELECT COUNT(*) FROM received_files").await,
        0
    );

    // Turning the link off ends the session at once.
    let off = stack
        .api(
            Method::PATCH,
            &format!("{OWNER_API}/{id}"),
            &rig.alice,
            Some(&json!({ "isActive": false })),
        )
        .await;
    assert_eq!(off.status, StatusCode::OK);
    assert_code(
        &stack.rs_transfer(&alias, &visitor, &[("a.txt", 1)]).await,
        StatusCode::GONE,
        "REVERSE_SHARE_INACTIVE",
    );
    let head = stack
        .tus_send(
            TusReq::anonymous(Method::HEAD, &format!("{mount}/{upload}"))
                .header("cookie", &visitor.cookie()),
        )
        .await;
    assert_eq!(head.status, StatusCode::GONE);
}

#[tokio::test]
async fn it_rs_deleting_a_link_removes_what_it_received() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack.rs_create(&rig.alice, &json!({})).await;
    let alias = alias_of(&view);
    let id = id_of(&view);
    let visitor = stack.rs_opened(&alias, &json!({})).await;
    stack.rs_upload(&alias, &visitor, "one.bin", b"12345").await;
    rig.settle().await;
    assert_eq!(
        stack.rs_scalar("SELECT COUNT(*) FROM received_files").await,
        1
    );
    let object = stack
        .rs_scalar("SELECT COUNT(*) FROM storage_objects o JOIN received_files r ON r.storage_object_id = o.id WHERE o.state = 'active'")
        .await;
    assert_eq!(object, 1);
    let used = stack
        .rs_scalar(&format!(
            "SELECT used_bytes FROM users WHERE id = '{}'",
            rig.alice.id
        ))
        .await;

    let deleted = stack
        .api(
            Method::DELETE,
            &format!("{OWNER_API}/{id}"),
            &rig.alice,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.text());
    assert_eq!(
        stack.rs_scalar("SELECT COUNT(*) FROM received_files").await,
        0
    );
    assert_eq!(
        stack
            .rs_scalar("SELECT COUNT(*) FROM storage_objects WHERE state = 'tombstoned'")
            .await,
        1
    );
    assert_eq!(
        stack
            .rs_scalar(&format!(
                "SELECT used_bytes FROM users WHERE id = '{}'",
                rig.alice.id
            ))
            .await,
        used - 5
    );
    assert_eq!(
        stack
            .rs_scalar("SELECT COUNT(*) FROM reverse_share_upload_sessions WHERE state = 'active'")
            .await,
        0
    );
    assert_code(
        &stack
            .anonymous(Method::GET, &format!("{PUBLIC}/{alias}"), None, None)
            .await,
        StatusCode::NOT_FOUND,
        "REVERSE_SHARE_NOT_FOUND",
    );
    assert_code(
        &stack.read(&format!("{OWNER_API}/{id}"), &rig.alice).await,
        StatusCode::NOT_FOUND,
        "REVERSE_SHARE_NOT_FOUND",
    );
    assert_eq!(
        stack.read(OWNER_API, &rig.alice).await.json()["items"],
        json!([])
    );
}

const GIB: i64 = 1 << 30;

#[tokio::test]
async fn it_rs_total_size_defaults_from_the_instance_setting() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let admin = stack.operator(60).await;

    // Fresh installs prefill new links with 1 GiB.
    assert_eq!(
        stack.effective(&rig.alice.creds).await["reverseShareDefaultMaxTotalBytes"],
        GIB
    );
    let defaulted = stack.rs_create(&rig.alice, &json!({})).await;
    assert_eq!(defaulted["maxTotalBytes"], GIB);
    // The owner may clear it or pick another value per link.
    let unlimited = stack
        .rs_create(&rig.alice, &json!({ "maxTotalBytes": null }))
        .await;
    assert_eq!(unlimited["maxTotalBytes"], Value::Null);
    let own = stack
        .rs_create(&rig.alice, &json!({ "maxTotalBytes": 4096 }))
        .await;
    assert_eq!(own["maxTotalBytes"], 4096);
    for invalid in [
        json!(0),
        json!(-1),
        json!("1"),
        json!(9_007_199_254_740_992_u64),
    ] {
        assert_code(
            &stack
                .api(
                    Method::POST,
                    OWNER_API,
                    &rig.alice,
                    Some(&json!({ "maxTotalBytes": invalid })),
                )
                .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "VALIDATION_ERROR",
        );
    }

    // The administrator changes the default; existing links keep theirs.
    let links = stack
        .patch_ok(
            "public-links",
            &admin,
            &json!({ "reverseShareDefaultMaxTotalBytes": 2048 }),
        )
        .await;
    assert_eq!(links["reverseShareDefaultMaxTotalBytes"], 2048);
    assert_eq!(
        stack.effective(&rig.alice.creds).await["reverseShareDefaultMaxTotalBytes"],
        2048
    );
    assert_eq!(
        stack.rs_create(&rig.alice, &json!({})).await["maxTotalBytes"],
        2048
    );
    let kept = stack
        .read(&format!("{OWNER_API}/{}", id_of(&defaulted)), &rig.alice)
        .await
        .json();
    assert_eq!(kept["maxTotalBytes"], GIB);
    assert_eq!(
        stack
            .patch_settings(
                "public-links",
                &admin,
                &json!({ "reverseShareDefaultMaxTotalBytes": 0 }),
            )
            .await
            .status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let cleared = stack
        .patch_ok(
            "public-links",
            &admin,
            &json!({ "reverseShareDefaultMaxTotalBytes": null }),
        )
        .await;
    assert_eq!(cleared["reverseShareDefaultMaxTotalBytes"], Value::Null);
    assert_eq!(
        stack.rs_create(&rig.alice, &json!({})).await["maxTotalBytes"],
        Value::Null
    );
    // A non-admin cannot change it.
    assert_eq!(
        stack
            .patch_settings(
                "public-links",
                &rig.alice.creds,
                &json!({ "reverseShareDefaultMaxTotalBytes": 1 }),
            )
            .await
            .status,
        StatusCode::FORBIDDEN
    );

    // PATCH on a link sets and clears it.
    let path = format!("{OWNER_API}/{}", id_of(&own));
    let set = stack
        .api(
            Method::PATCH,
            &path,
            &rig.alice,
            Some(&json!({ "maxTotalBytes": 10 })),
        )
        .await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.text());
    assert_eq!(set.json()["maxTotalBytes"], 10);
    let clear = stack
        .api(
            Method::PATCH,
            &path,
            &rig.alice,
            Some(&json!({ "maxTotalBytes": null })),
        )
        .await;
    assert_eq!(clear.json()["maxTotalBytes"], Value::Null);
    let listed = stack.read(OWNER_API, &rig.alice).await.json();
    assert!(listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item.get("maxTotalBytes").is_some()));
}

#[tokio::test]
async fn it_rs_total_size_counts_received_and_in_flight_bytes() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack
        .rs_create(&rig.alice, &json!({ "maxTotalBytes": 10, "maxFiles": 5 }))
        .await;
    let alias = alias_of(&view);
    let meta = stack
        .anonymous(Method::GET, &format!("{PUBLIC}/{alias}"), None, None)
        .await
        .json();
    assert_eq!(meta["maxTotalBytes"], 10);
    assert_eq!(meta["remainingBytes"], 10);
    let visitor = stack.rs_opened(&alias, &json!({})).await;

    // One batch larger than the link: refused, naming the limit.
    let too_big = stack
        .rs_transfer(&alias, &visitor, &[("a.txt", 6), ("b.txt", 5)])
        .await;
    assert_code(
        &too_big,
        StatusCode::CONFLICT,
        "REVERSE_SHARE_LIMIT_REACHED",
    );
    assert_eq!(too_big.json()["error"]["details"]["limit"], "totalBytes");

    // Six bytes received, then three planned but not yet sent.
    stack
        .rs_upload(&alias, &visitor, "six.txt", b"123456")
        .await;
    rig.settle().await;
    let planned = stack
        .rs_transfer(&alias, &visitor, &[("three.txt", 3)])
        .await;
    assert_eq!(planned.status, StatusCode::CREATED, "{}", planned.text());
    let meta = stack
        .anonymous(Method::GET, &format!("{PUBLIC}/{alias}"), None, None)
        .await
        .json();
    assert_eq!(meta["remainingBytes"], 1);
    let over = stack.rs_transfer(&alias, &visitor, &[("two.txt", 2)]).await;
    assert_code(&over, StatusCode::CONFLICT, "REVERSE_SHARE_LIMIT_REACHED");
    assert_eq!(over.json()["error"]["details"]["limit"], "totalBytes");
    let fits = stack.rs_transfer(&alias, &visitor, &[("one.txt", 1)]).await;
    assert_eq!(fits.status, StatusCode::CREATED, "{}", fits.text());

    // The file-count limit names itself the same way.
    let counted = stack
        .rs_create(&rig.alice, &json!({ "maxFiles": 1, "maxTotalBytes": null }))
        .await;
    let counted_alias = alias_of(&counted);
    let other = stack.rs_opened(&counted_alias, &json!({})).await;
    let many = stack
        .rs_transfer(&counted_alias, &other, &[("a.txt", 1), ("b.txt", 1)])
        .await;
    assert_code(&many, StatusCode::CONFLICT, "REVERSE_SHARE_LIMIT_REACHED");
    assert_eq!(many.json()["error"]["details"]["limit"], "files");
}

#[tokio::test]
async fn it_rs_total_size_is_checked_again_when_a_file_is_stored() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack
        .rs_create(&rig.alice, &json!({ "maxTotalBytes": 100 }))
        .await;
    let alias = alias_of(&view);
    let id = id_of(&view);
    let visitor = stack.rs_opened(&alias, &json!({})).await;
    stack
        .rs_upload(&alias, &visitor, "first.txt", b"0123456789")
        .await;
    rig.settle().await;
    let planned = stack
        .rs_transfer(&alias, &visitor, &[("second.txt", 10)])
        .await;
    assert_eq!(planned.status, StatusCode::CREATED, "{}", planned.text());
    let transfer = planned.json();
    // The owner lowers the ceiling below what the second file needs.
    let lowered = stack
        .api(
            Method::PATCH,
            &format!("{OWNER_API}/{id}"),
            &rig.alice,
            Some(&json!({ "maxTotalBytes": 15 })),
        )
        .await;
    assert_eq!(lowered.status, StatusCode::OK, "{}", lowered.text());
    let session = id_of(&transfer);
    let item = transfer["files"][0]["itemId"].as_str().unwrap().to_owned();
    let mount = format!("{PUBLIC}/{alias}/uploads/tus");
    let created = stack
        .tus_send(
            TusReq::anonymous(Method::POST, &mount)
                .header("cookie", &visitor.cookie())
                .header("x-palmyra-csrf", &visitor.csrf)
                .header("upload-length", "10")
                .header(
                    "upload-metadata",
                    &metadata(&session, &item, "second.txt", &[]),
                ),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text());
    let upload = upload_id_of(&created);
    let _ = stack
        .tus_send(
            TusReq::anonymous(Method::PATCH, &format!("{mount}/{upload}"))
                .header("cookie", &visitor.cookie())
                .header("x-palmyra-csrf", &visitor.csrf)
                .header("upload-offset", "0")
                .bytes(b"abcdefghij"),
        )
        .await;
    rig.settle().await;
    let (state, code): (String, Option<String>) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT state, error_code FROM transfer_session_files WHERE id = '{item}'"
    )))
    .fetch_one(stack.pools.reader().executor())
    .await
    .unwrap();
    assert_eq!(state, "failed");
    assert_eq!(code.as_deref(), Some("REVERSE_SHARE_LIMIT_REACHED"));
    assert_eq!(
        stack
            .rs_scalar(&format!(
                "SELECT COALESCE(SUM(size_bytes), 0) FROM received_files WHERE reverse_share_id = '{id}'"
            ))
            .await,
        10
    );
}
