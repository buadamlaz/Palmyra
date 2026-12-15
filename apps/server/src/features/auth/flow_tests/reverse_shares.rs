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
        // The page issues an anonymous CSRF cookie.
        let csrf = meta.cookie("palmyra_csrf");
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
        self.rs_upload_at(alias, visitor, name, data).await
    }

    /// Like `rs_upload`, for a file at `path` (`Folder/Sub/name.ext`) inside an
    /// uploaded folder; a bare name sends it on its own.
    async fn rs_upload_at(&self, alias: &str, visitor: &Visitor, path: &str, data: &[u8]) -> Value {
        let name = path.rsplit('/').next().unwrap();
        let mut file = json!({ "clientId": "c0", "name": name, "sizeBytes": data.len() });
        if path.contains('/') {
            file["relativePath"] = json!(path);
        }
        let planned = self
            .anonymous(
                Method::POST,
                &format!("{PUBLIC}/{alias}/transfers"),
                Some(visitor),
                Some(&json!({ "files": [file] })),
            )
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
                    .header(
                        "upload-metadata",
                        &if path.contains('/') {
                            metadata(&session, &item, name, &[("relativePath", path)])
                        } else {
                            metadata(&session, &item, name, &[])
                        },
                    ),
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
    for reserved in ["admin", "Support"] {
        let refused = stack
            .api(
                Method::POST,
                OWNER_API,
                &bob,
                Some(&json!({ "alias": reserved })),
            )
            .await;
        assert_code(&refused, StatusCode::CONFLICT, "SHARE_ALIAS_TAKEN");
    }
    let renamed = stack
        .api(
            Method::PATCH,
            &path,
            &rig.alice,
            Some(&json!({ "alias": "setup" })),
        )
        .await;
    assert_code(&renamed, StatusCode::CONFLICT, "SHARE_ALIAS_TAKEN");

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

    // The owner sees, reads, archives and deletes it.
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
    // Deleting gives the bytes back to the owner's usage.
    assert_eq!(
        stack
            .rs_scalar(&format!(
                "SELECT used_bytes FROM users WHERE id = '{}'",
                rig.alice.id
            ))
            .await,
        used_before - data.len() as i64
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
async fn it_rs_uploaded_folder_keeps_its_tree() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack
        .rs_create(&rig.alice, &json!({ "name": "Print" }))
        .await;
    let alias = alias_of(&view);
    let id = id_of(&view);
    let visitor = stack.rs_opened(&alias, &json!({})).await;
    for (path, data) in [
        ("Brochure/brochure.indd", b"indd".as_slice()),
        ("Brochure/Links/logo.png", b"png-1".as_slice()),
        ("brochure.indd", b"loose".as_slice()),
        ("Brochure/Links/LOGO.png", b"png-2".as_slice()),
    ] {
        stack.rs_upload_at(&alias, &visitor, path, data).await;
        rig.settle().await;
    }
    assert_eq!(
        stack.rs_scalar("SELECT COUNT(*) FROM folders").await,
        0,
        "no folder is created in the owner's My Files"
    );

    // The owner sees each file in its folder; a name is unique per folder.
    let files = stack
        .read(&format!("{OWNER_API}/{id}/files"), &rig.alice)
        .await;
    assert_eq!(files.status, StatusCode::OK, "{}", files.text());
    let mut listed: Vec<(String, String)> = files
        .json()
        .as_array()
        .unwrap()
        .iter()
        .map(|file| {
            (
                file["directory"].as_str().unwrap().to_owned(),
                file["name"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    listed.sort();
    assert_eq!(
        listed,
        [
            ("".to_owned(), "brochure.indd".to_owned()),
            ("Brochure".to_owned(), "brochure.indd".to_owned()),
            ("Brochure/Links".to_owned(), "LOGO (1).png".to_owned()),
            ("Brochure/Links".to_owned(), "logo.png".to_owned()),
        ]
    );

    // The archive holds the same tree.
    let archive = stack
        .read(&format!("{OWNER_API}/{id}/archive"), &rig.alice)
        .await;
    assert_eq!(archive.status, StatusCode::OK, "{}", archive.text());
    let contains = |needle: &[u8]| archive.body.windows(needle.len()).any(|w| w == needle);
    assert!(contains(b"Brochure/Links/logo.png"));
    assert!(contains(b"Brochure/brochure.indd"));

    // Moving all of them into My Files rebuilds the same tree, joining a
    // folder of that name already there; nothing is copied and the owner's
    // usage does not change.
    let existing = stack.create(&rig.alice, "Brochure", None).await;
    assert_eq!(existing.status, StatusCode::CREATED, "{}", existing.text());
    let objects_before = stack
        .rs_scalar("SELECT COUNT(*) FROM storage_objects")
        .await;
    let used_before = stack
        .rs_scalar(&format!(
            "SELECT used_bytes FROM users WHERE id = '{}'",
            rig.alice.id
        ))
        .await;
    let moved = stack
        .api(
            Method::POST,
            &format!("{OWNER_API}/{id}/received/move"),
            &rig.alice,
            Some(&json!({ "folderId": null })),
        )
        .await;
    assert_eq!(moved.status, StatusCode::OK, "{}", moved.text());
    assert_eq!(moved.json(), json!({ "moved": 4, "renamed": 0 }));
    assert_eq!(
        stack.rs_scalar("SELECT COUNT(*) FROM folders").await,
        2,
        "Brochure is joined, Brochure/Links is created"
    );
    assert_eq!(
        my_files_tree(stack).await,
        [
            "/brochure.indd",
            "Brochure/Links/LOGO (1).png",
            "Brochure/Links/logo.png",
            "Brochure/brochure.indd",
        ]
    );
    for (path, data) in [
        ("Brochure/Links/logo.png", b"png-1".as_slice()),
        ("Brochure/Links/LOGO (1).png", b"png-2".as_slice()),
        ("Brochure/brochure.indd", b"indd".as_slice()),
        ("/brochure.indd", b"loose".as_slice()),
    ] {
        let file = my_file_id(stack, path).await;
        let content = stack
            .read(&format!("/api/v1/files/{file}/content"), &rig.alice)
            .await;
        assert_eq!(&content.body[..], data, "{path}");
    }
    assert_eq!(
        stack
            .rs_scalar("SELECT COUNT(*) FROM storage_objects")
            .await,
        objects_before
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
    let left = stack
        .read(&format!("{OWNER_API}/{id}/files"), &rig.alice)
        .await;
    assert_eq!(left.json(), json!([]));
    assert_eq!(
        stack
            .rs_scalar("SELECT COUNT(*) FROM audit_events WHERE action = 'RECEIVED_FILE_MOVED'")
            .await,
        4
    );
    // The link still counts what it took in.
    assert_eq!(
        stack
            .rs_scalar(&format!(
                "SELECT file_count FROM reverse_shares WHERE id = '{id}'"
            ))
            .await,
        4
    );
}

/// Every My Files file as `folder/path/name`, or `/name` at the root, sorted.
async fn my_files_tree(stack: &Stack) -> Vec<String> {
    let joined = stack
        .rs_text(
            "WITH RECURSIVE tree(id, path) AS (
                 SELECT id, name FROM folders WHERE parent_id IS NULL
                 UNION ALL
                 SELECT f.id, tree.path || '/' || f.name FROM folders f JOIN tree ON f.parent_id = tree.id)
             SELECT group_concat(COALESCE(tree.path, '') || '/' || files.name, char(10))
               FROM files LEFT JOIN tree ON tree.id = files.folder_id",
        )
        .await;
    let mut paths: Vec<String> = joined.lines().map(str::to_owned).collect();
    paths.sort();
    paths
}

async fn my_file_id(stack: &Stack, path: &str) -> String {
    let (folder, name) = path.rsplit_once('/').unwrap();
    let mut parent = String::from("IS NULL");
    for segment in folder.split('/').filter(|segment| !segment.is_empty()) {
        let id = stack
            .rs_text(&format!(
                "SELECT id FROM folders WHERE name = '{segment}' AND parent_id {parent}"
            ))
            .await;
        parent = format!("= '{id}'");
    }
    stack
        .rs_text(&format!(
            "SELECT id FROM files WHERE name = '{name}' AND folder_id {parent}"
        ))
        .await
}

#[tokio::test]
async fn it_rs_move_keeps_the_link_limit_and_names_a_clash() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack
        .rs_create(&rig.alice, &json!({ "name": "Print", "maxFiles": 1 }))
        .await;
    let alias = alias_of(&view);
    let id = id_of(&view);
    let visitor = stack.rs_opened(&alias, &json!({})).await;
    stack
        .rs_upload_at(&alias, &visitor, "Job/cover.pdf", b"cover")
        .await;
    rig.settle().await;
    let received = stack
        .read(&format!("{OWNER_API}/{id}/files"), &rig.alice)
        .await
        .json()[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // A file of that name is already in the destination tree.
    let target = stack.create(&rig.alice, "Inbox", None).await.json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let job = stack.create(&rig.alice, "Job", Some(&target)).await.json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    stack
        .execute(&format!(
            "INSERT INTO storage_objects (id, object_key, provider, size_bytes, state, refcount,
                 created_at, updated_at, finalized_at)
             VALUES ('0192f3a1-0000-7000-8000-00000000c1a5', 'objects/c1/a5/0000000000000000000000000000c1a5', 'local', 1, 'active', 1,
                 '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
             INSERT INTO files (id, owner_id, folder_id, storage_object_id, name, name_normalized,
                 size_bytes, created_at, updated_at)
             VALUES ('0192f3a1-0000-7000-8000-00000000f11e', '{}', '{job}',
                 '0192f3a1-0000-7000-8000-00000000c1a5', 'cover.pdf', 'cover.pdf', 1,
                 '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            rig.alice.id
        ))
        .await;

    let moved = stack
        .api(
            Method::POST,
            &format!("{RECEIVED}/{received}/move"),
            &rig.alice,
            Some(&json!({ "folderId": target })),
        )
        .await;
    assert_eq!(moved.status, StatusCode::OK, "{}", moved.text());
    assert_eq!(moved.json()["folderId"], json!(job), "joined Inbox/Job");
    assert_eq!(moved.json()["renamedTo"], json!("cover (1).pdf"));
    assert_eq!(moved.json()["name"], json!("cover (1).pdf"));

    // A second move of the same file finds nothing to move.
    assert_code(
        &stack
            .api(
                Method::POST,
                &format!("{RECEIVED}/{received}/move"),
                &rig.alice,
                Some(&json!({ "folderId": target })),
            )
            .await,
        StatusCode::NOT_FOUND,
        "FILE_NOT_FOUND",
    );

    // Another user cannot move into or out of someone else's files.
    let bob = stack.member("bob", HOST_B).await;
    assert_code(
        &stack
            .api(
                Method::POST,
                &format!("{OWNER_API}/{id}/received/move"),
                &bob,
                Some(&json!({})),
            )
            .await,
        StatusCode::NOT_FOUND,
        "REVERSE_SHARE_NOT_FOUND",
    );

    // The link promised one file: moving it out does not free the room.
    assert_code(
        &stack
            .rs_transfer(&alias, &visitor, &[("again.pdf", 1)])
            .await,
        StatusCode::CONFLICT,
        "REVERSE_SHARE_LIMIT_REACHED",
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
    // A folder path is accepted, but its last segment must be the file name.
    let folder = stack
        .anonymous(
            Method::POST,
            &format!("{PUBLIC}/{alias}/transfers"),
            Some(&visitor),
            Some(&json!({ "files": [{ "clientId": "d", "name": "d.pdf", "sizeBytes": 1, "relativePath": "x/e.pdf" }] })),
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

// ---- receive-link lifecycle ----

const MINUTE: Duration = Duration::from_secs(60);

impl Stack {
    async fn rs_meta(&self, alias: &str) -> Value {
        let meta = self
            .anonymous(Method::GET, &format!("{PUBLIC}/{alias}"), None, None)
            .await;
        assert_eq!(meta.status, StatusCode::OK, "{}", meta.text());
        meta.json()
    }

    /// Sends every byte of one planned item over TUS.
    async fn rs_send_item(
        &self,
        alias: &str,
        visitor: &Visitor,
        transfer: &Value,
        index: usize,
        data: &[u8],
    ) {
        let session = id_of(transfer);
        let item = transfer["files"][index]["itemId"]
            .as_str()
            .unwrap()
            .to_owned();
        let name = transfer["files"][index]["name"]
            .as_str()
            .unwrap_or("file.bin")
            .to_owned();
        let mount = format!("{PUBLIC}/{alias}/uploads/tus");
        let created = self
            .tus_send(
                TusReq::anonymous(Method::POST, &mount)
                    .header("cookie", &visitor.cookie())
                    .header("x-palmyra-csrf", &visitor.csrf)
                    .header("upload-length", &data.len().to_string())
                    .header("upload-metadata", &metadata(&session, &item, &name, &[])),
            )
            .await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.text());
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
    }

    async fn rs_finish(&self, alias: &str, visitor: &Visitor) -> Fetched {
        self.anonymous(
            Method::POST,
            &format!("{PUBLIC}/{alias}/sessions/current/complete"),
            Some(visitor),
            None,
        )
        .await
    }

    async fn rs_text(&self, sql: &str) -> String {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
            .fetch_one(self.pools.reader().executor())
            .await
            .unwrap()
    }

    async fn rs_held(&self, transfer: &str) -> i64 {
        self.rs_scalar(&format!(
            "SELECT COUNT(*) FROM quota_reservations
              WHERE transfer_session_id = '{transfer}' AND state = 'held'"
        ))
        .await
    }
}

#[tokio::test]
async fn it_rs_idle_planned_files_give_their_room_back() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack
        .rs_create(&rig.alice, &json!({ "maxTotalBytes": 100 }))
        .await;
    let alias = alias_of(&view);
    let visitor = stack.rs_opened(&alias, &json!({})).await;
    let planned = stack
        .rs_transfer(&alias, &visitor, &[("big.bin", 100)])
        .await;
    assert_eq!(planned.status, StatusCode::CREATED, "{}", planned.text());
    let transfer = id_of(&planned.json());
    assert_eq!(stack.rs_meta(&alias).await["remainingBytes"], 0);
    assert_eq!(stack.rs_held(&transfer).await, 1);

    // An anonymous transfer never outlives the upload session that opened it.
    let expiry_sql = format!(
        "SELECT ts.expires_at <= s.expires_at FROM transfer_sessions ts
           JOIN reverse_share_upload_sessions s ON s.id = ts.reverse_share_upload_session_id
          WHERE ts.id = '{transfer}'"
    );
    assert_eq!(stack.rs_scalar(&expiry_sql).await, 1);

    // Four silent minutes are not yet idle.
    stack.clock.advance(4 * MINUTE);
    assert_eq!(super::transfer_reaper::pass(&rig).await.items_idled, 0);
    assert_eq!(stack.rs_meta(&alias).await["remainingBytes"], 0);

    // A request of the session keeps it alive and renews the cookie (the
    // session records activity at most every five minutes).
    stack.clock.advance(MINUTE);
    let touched = stack
        .rs_transfer(&alias, &visitor, &[("more.bin", 1)])
        .await;
    assert_code(
        &touched,
        StatusCode::CONFLICT,
        "REVERSE_SHARE_LIMIT_REACHED",
    );
    let renewed = touched
        .set_cookies()
        .into_iter()
        .find(|cookie| cookie.starts_with("palmyra_rs_"))
        .expect("the session cookie is sent again when its expiry moves");
    assert!(renewed.contains("Max-Age=86400"), "{renewed}");
    assert!(renewed.contains("HttpOnly"), "{renewed}");
    assert_eq!(stack.rs_scalar(&expiry_sql).await, 1);
    let followed = format!(
        "SELECT ts.expires_at = s.expires_at FROM transfer_sessions ts
           JOIN reverse_share_upload_sessions s ON s.id = ts.reverse_share_upload_session_id
          WHERE ts.id = '{transfer}'"
    );
    assert_eq!(
        stack.rs_scalar(&followed).await,
        1,
        "the transfer follows its session"
    );

    assert_eq!(super::transfer_reaper::pass(&rig).await.items_idled, 0);
    stack.clock.advance(4 * MINUTE);
    assert_eq!(super::transfer_reaper::pass(&rig).await.items_idled, 0);

    // Five minutes after the last request the file that has not sent a byte
    // is given up.
    stack.clock.advance(MINUTE);
    let report = super::transfer_reaper::pass(&rig).await;
    assert_eq!(report.items_idled, 1, "{report:?}");
    assert_eq!(report.errors, 0, "{report:?}");
    assert_eq!(stack.rs_meta(&alias).await["remainingBytes"], 100);
    assert_eq!(stack.rs_held(&transfer).await, 0);
    assert_eq!(
        stack
            .rs_text(&format!(
                "SELECT state FROM transfer_sessions WHERE id = '{transfer}'"
            ))
            .await,
        "expired"
    );
    // The session itself is still open and can plan again.
    let again = stack
        .rs_transfer(&alias, &visitor, &[("big.bin", 100)])
        .await;
    assert_eq!(again.status, StatusCode::CREATED, "{}", again.text());
}

#[tokio::test]
async fn it_rs_idle_files_with_progress_get_the_long_timeout() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack
        .rs_create(&rig.alice, &json!({ "maxTotalBytes": 300 }))
        .await;
    let alias = alias_of(&view);
    let visitor = stack.rs_opened(&alias, &json!({})).await;
    let planned = stack
        .rs_transfer(
            &alias,
            &visitor,
            &[("signed.bin", 100), ("bare.bin", 100), ("leased.bin", 100)],
        )
        .await;
    assert_eq!(planned.status, StatusCode::CREATED, "{}", planned.text());
    let planned = planned.json();
    let transfer = id_of(&planned);
    let item = |index: usize| {
        planned["files"][index]["itemId"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let (signed, bare, leased) = (item(0), item(1), item(2));
    let upload_session = stack
        .rs_text(&format!(
            "SELECT reverse_share_upload_session_id FROM transfer_sessions WHERE id = '{transfer}'"
        ))
        .await;
    for id in [&signed, &bare, &leased] {
        stack
            .execute(&format!(
                "UPDATE transfer_session_files SET state = 'uploading' WHERE id = '{id}'"
            ))
            .await;
    }
    // Two direct-to-S3 files: one with a part signed, one with none yet.
    for (upload, id) in [
        ("0192f3a7-2a01-7c4d-8e11-aa0192f3a701", &signed),
        ("0192f3a7-2a01-7c4d-8e11-aa0192f3a702", &bare),
    ] {
        stack
            .execute(&format!(
                "INSERT INTO s3_multipart_uploads
                        (id, transfer_session_file_id, s3_upload_id, bucket, object_key,
                         owner_user_id, reverse_share_upload_session_id, total_size_bytes,
                         part_size_bytes, part_count, state, created_at, updated_at, expires_at)
                 SELECT '{upload}', t.id, 'upload-{upload}', 'palmyra', t.final_object_key,
                        NULL, '{upload_session}', 100, 5242880, 1, 'in_progress',
                        '2026-09-25T12:00:00.000Z', '2026-09-25T12:00:00.000Z',
                        '2026-09-26T12:00:00.000Z'
                   FROM transfer_session_files t WHERE t.id = '{id}'"
            ))
            .await;
    }
    stack
        .execute(
            "INSERT INTO s3_multipart_parts
                    (s3_multipart_upload_id, part_number, size_bytes, state, attempts,
                     signed_at, signed_expires_at)
             VALUES ('0192f3a7-2a01-7c4d-8e11-aa0192f3a701', 1, 100, 'signed', 1,
                     '2026-09-25T12:00:00.000Z', '2026-09-25T13:00:00.000Z')",
        )
        .await;
    // A tus file with nothing written yet, but a PATCH holding its lease
    // until 12:40.
    stack
        .execute(&format!(
            "INSERT INTO tus_uploads
                    (id, transfer_session_file_id, owner_user_id, reverse_share_upload_session_id,
                     upload_length, upload_defer_length, upload_offset, staging_path, state,
                     locked_by, lock_expires_at, created_at, updated_at, expires_at)
             VALUES ('0192f3a7-2a01-7c4d-8e11-aa0192f3a703', '{leased}', NULL,
                     '{upload_session}', 100, 0, 0,
                     'uploads/0192f3a72a017c4d8e11aa0192f3a703/blob', 'in_progress',
                     'test-instance', '2026-09-25T12:40:00.000Z',
                     '2026-09-25T12:00:00.000Z', '2026-09-25T12:00:00.000Z',
                     '2026-09-26T12:00:00.000Z')"
        ))
        .await;
    let state_of = |id: &str| format!("SELECT state FROM transfer_session_files WHERE id = '{id}'");

    // Six silent minutes: only the file without progress or lease is given up.
    stack.clock.advance(6 * MINUTE);
    let report = super::transfer_reaper::pass(&rig).await;
    assert_eq!(report.items_idled, 1, "{report:?}");
    assert_eq!(report.errors, 0, "{report:?}");
    assert_eq!(stack.rs_text(&state_of(&bare)).await, "expired");
    assert_eq!(stack.rs_text(&state_of(&signed)).await, "uploading");
    assert_eq!(stack.rs_text(&state_of(&leased)).await, "uploading");
    assert_eq!(stack.rs_meta(&alias).await["remainingBytes"], 100);

    // Still short of thirty minutes: the signed part keeps its file.
    stack.clock.advance(20 * MINUTE);
    assert_eq!(super::transfer_reaper::pass(&rig).await.items_idled, 0);
    assert_eq!(stack.rs_text(&state_of(&signed)).await, "uploading");

    // Thirty-one silent minutes: the S3 file with parts goes too; the live
    // tus lease still protects its file.
    stack.clock.advance(5 * MINUTE);
    let report = super::transfer_reaper::pass(&rig).await;
    assert_eq!(report.items_idled, 1, "{report:?}");
    assert_eq!(report.errors, 0, "{report:?}");
    assert_eq!(stack.rs_text(&state_of(&signed)).await, "expired");
    assert_eq!(stack.rs_text(&state_of(&leased)).await, "uploading");

    // Once the lease lapses with nothing written, that file is given up too.
    stack.clock.advance(10 * MINUTE);
    let report = super::transfer_reaper::pass(&rig).await;
    assert_eq!(report.items_idled, 1, "{report:?}");
    assert_eq!(stack.rs_text(&state_of(&leased)).await, "expired");
    assert_eq!(stack.rs_meta(&alias).await["remainingBytes"], 300);
    assert_eq!(stack.rs_held(&transfer).await, 0);
}

#[tokio::test]
async fn it_rs_visitor_cancels_only_its_own_transfer() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack.rs_create(&rig.alice, &json!({ "maxFiles": 1 })).await;
    let alias = alias_of(&view);
    let visitor = stack.rs_opened(&alias, &json!({})).await;
    let planned = stack.rs_transfer(&alias, &visitor, &[("a.txt", 3)]).await;
    assert_eq!(planned.status, StatusCode::CREATED, "{}", planned.text());
    let transfer = id_of(&planned.json());
    assert_eq!(stack.rs_meta(&alias).await["remainingFiles"], 0);

    let path = format!("{PUBLIC}/{alias}/transfers/{transfer}");
    let stranger = stack.rs_opened(&alias, &json!({})).await;
    assert_code(
        &stack
            .anonymous(Method::DELETE, &path, Some(&stranger), None)
            .await,
        StatusCode::NOT_FOUND,
        "TRANSFER_SESSION_NOT_FOUND",
    );
    assert_ne!(
        stack
            .anonymous(Method::DELETE, &path, None, None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );

    for _ in 0..2 {
        let canceled = stack
            .anonymous(Method::DELETE, &path, Some(&visitor), None)
            .await;
        assert_eq!(
            canceled.status,
            StatusCode::NO_CONTENT,
            "{}",
            canceled.text()
        );
    }
    assert_eq!(stack.rs_meta(&alias).await["remainingFiles"], 1);
    assert_eq!(stack.rs_held(&transfer).await, 0);
    assert_eq!(
        stack
            .rs_text(&format!(
                "SELECT state FROM transfer_sessions WHERE id = '{transfer}'"
            ))
            .await,
        "canceled"
    );
}

#[tokio::test]
async fn it_rs_finish_gives_up_unsent_files_and_notifies_the_owner() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack.rs_create(&rig.alice, &json!({ "maxFiles": 5 })).await;
    let alias = alias_of(&view);
    let visitor = stack
        .rs_opened(&alias, &json!({ "uploaderName": "Eve" }))
        .await;
    let planned = stack
        .rs_transfer(&alias, &visitor, &[("sent.txt", 5), ("never.txt", 5)])
        .await;
    assert_eq!(planned.status, StatusCode::CREATED, "{}", planned.text());
    let transfer = planned.json();
    let transfer_id = id_of(&transfer);
    stack
        .rs_send_item(&alias, &visitor, &transfer, 0, b"12345")
        .await;
    rig.settle().await;
    assert_eq!(stack.rs_meta(&alias).await["remainingFiles"], 3);

    // The second file never comes; finishing does not wait for it.
    let finished = stack.rs_finish(&alias, &visitor).await;
    assert_eq!(finished.status, StatusCode::OK, "{}", finished.text());
    assert_eq!(finished.json()["filesUploaded"], 1);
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
            .rs_text(&format!(
                "SELECT state FROM transfer_sessions WHERE id = '{transfer_id}'"
            ))
            .await,
        "completed"
    );
    let never = transfer["files"][1]["itemId"].as_str().unwrap();
    assert_eq!(
        stack
            .rs_text(&format!(
                "SELECT state FROM transfer_session_files WHERE id = '{never}'"
            ))
            .await,
        "canceled"
    );
    assert_eq!(stack.rs_held(&transfer_id).await, 0);
    assert_eq!(stack.rs_meta(&alias).await["remainingFiles"], 4);
}

#[tokio::test]
async fn it_rs_owner_mail_is_sent_at_most_every_ten_minutes_per_link() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack.rs_create(&rig.alice, &json!({})).await;
    let alias = alias_of(&view);
    let mails = "SELECT COUNT(*) FROM email_outbox WHERE kind = 'reverse_share_owner_notify'";

    for (name, expected) in [("one.txt", 1), ("two.txt", 1)] {
        let visitor = stack.rs_opened(&alias, &json!({})).await;
        stack.rs_upload(&alias, &visitor, name, b"data").await;
        rig.settle().await;
        let finished = stack.rs_finish(&alias, &visitor).await;
        assert_eq!(finished.status, StatusCode::OK, "{}", finished.text());
        assert_eq!(stack.rs_scalar(mails).await, expected, "{name}");
        stack.clock.advance(MINUTE);
    }

    stack.clock.advance(9 * MINUTE);
    let visitor = stack.rs_opened(&alias, &json!({})).await;
    stack
        .rs_upload(&alias, &visitor, "three.txt", b"data")
        .await;
    rig.settle().await;
    let finished = stack.rs_finish(&alias, &visitor).await;
    assert_eq!(finished.status, StatusCode::OK, "{}", finished.text());
    assert_eq!(stack.rs_scalar(mails).await, 2);
    // The next mail summarises what arrived while mails were held back.
    let latest = stack
        .rs_text(
            "SELECT params_json FROM email_outbox WHERE kind = 'reverse_share_owner_notify'
              ORDER BY created_at DESC, id DESC LIMIT 1",
        )
        .await;
    assert!(latest.contains("two.txt"), "{latest}");
    assert!(latest.contains("three.txt"), "{latest}");
    assert!(!latest.contains("one.txt"), "{latest}");
}

#[tokio::test]
async fn it_rs_parallel_wrong_passwords_cannot_overrun_the_budget() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack
        .rs_create(&rig.alice, &json!({ "password": "open sesame 7" }))
        .await;
    let alias = alias_of(&view);
    let visitor = stack.visit(&alias).await;
    let wrong = json!({ "password": "wrong guess" });
    let results =
        futures_util::future::join_all((0..10).map(|_| stack.rs_start(&alias, &visitor, &wrong)))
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
    assert_eq!(
        stack
            .rs_scalar("SELECT COUNT(*) FROM reverse_share_password_failures")
            .await,
        5
    );
}

#[tokio::test]
async fn it_rs_link_budget_slows_down_instead_of_locking_everyone_out() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack
        .rs_create(&rig.alice, &json!({ "password": "open sesame 7" }))
        .await;
    let alias = alias_of(&view);
    let id = id_of(&view);
    let failure_at = |offset: Duration| {
        Timestamp::try_from(stack.clock.now() - offset)
            .unwrap()
            .to_string()
    };
    // Twenty wrong guesses from elsewhere during the last hour.
    let earlier = failure_at(Duration::from_secs(60));
    for _ in 0..20 {
        stack
            .execute(&format!(
                "INSERT INTO reverse_share_password_failures (id, reverse_share_id, occurred_at, ip)
                 VALUES ('{}', '{id}', '{earlier}', '203.0.113.7')",
                stack.fresh_id()
            ))
            .await;
    }
    let visitor = stack.visit(&alias).await;
    let right = json!({ "password": "open sesame 7" });
    let opened = stack.rs_start(&alias, &visitor, &right).await;
    assert_eq!(opened.status, StatusCode::CREATED, "{}", opened.text());
    // A right password is never counted.
    assert_eq!(
        stack
            .rs_scalar("SELECT COUNT(*) FROM reverse_share_password_failures")
            .await,
        20
    );

    // Right after another wrong guess the link asks for a short pause.
    let now = failure_at(Duration::ZERO);
    stack
        .execute(&format!(
            "INSERT INTO reverse_share_password_failures (id, reverse_share_id, occurred_at, ip)
             VALUES ('{}', '{id}', '{now}', '203.0.113.8')",
            stack.fresh_id()
        ))
        .await;
    let paused = stack.rs_start(&alias, &visitor, &right).await;
    assert_code(&paused, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED");
    let wait = paused.retry_after().unwrap();
    assert!((1..=3).contains(&wait), "{wait}");
    stack.clock.advance(Duration::from_secs(4));
    let later = stack.rs_start(&alias, &visitor, &right).await;
    assert_eq!(later.status, StatusCode::CREATED, "{}", later.text());
}

#[tokio::test]
async fn it_rs_delete_ends_live_transfers_frees_the_alias_and_is_purged_later() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack
        .rs_create(&rig.alice, &json!({ "alias": "drop-box" }))
        .await;
    let id = id_of(&view);
    let visitor = stack.rs_opened("drop-box", &json!({})).await;
    stack
        .rs_upload("drop-box", &visitor, "kept.txt", b"12345")
        .await;
    rig.settle().await;
    let planned = stack
        .rs_transfer("drop-box", &visitor, &[("later.bin", 50)])
        .await;
    assert_eq!(planned.status, StatusCode::CREATED, "{}", planned.text());
    let live = id_of(&planned.json());
    assert_eq!(stack.rs_held(&live).await, 1);

    let path = format!("{OWNER_API}/{id}");
    let deleted = stack.api(Method::DELETE, &path, &rig.alice, None).await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.text());
    // The live transfer ended and gave its hold back in the delete.
    assert_eq!(stack.rs_held(&live).await, 0);
    assert_eq!(
        stack
            .rs_text(&format!(
                "SELECT state FROM transfer_sessions WHERE id = '{live}'"
            ))
            .await,
        "canceled"
    );
    assert_eq!(
        stack
            .rs_scalar("SELECT COUNT(*) FROM quota_reservations WHERE state = 'held'")
            .await,
        0
    );
    // Transfer history keeps a tombstone, but the alias is free at once.
    assert_eq!(
        stack
            .rs_text(&format!(
                "SELECT alias FROM reverse_shares WHERE id = '{id}'"
            ))
            .await,
        format!("--{id}")
    );
    let reused = stack
        .rs_create(&rig.alice, &json!({ "alias": "drop-box" }))
        .await;
    assert_eq!(reused["alias"], "drop-box");
    // Owners cannot pick tombstone aliases.
    let reserved = stack
        .api(
            Method::POST,
            OWNER_API,
            &rig.alice,
            Some(&json!({ "alias": "--mine" })),
        )
        .await;
    assert_code(
        &reserved,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    );
    // An interrupted delete can be sent again.
    let again = stack.api(Method::DELETE, &path, &rig.alice, None).await;
    assert_eq!(again.status, StatusCode::NO_CONTENT, "{}", again.text());

    // Once the transfer history is gone the reaper purges the tombstone.
    stack.clock.advance(Duration::from_secs(31 * 24 * 60 * 60));
    stack
        .execute("DELETE FROM quota_reservations WHERE state <> 'held'")
        .await;
    super::transfer_reaper::pass(&rig).await;
    stack.clock.advance(Duration::from_secs(8 * 24 * 60 * 60));
    let report = super::transfer_reaper::pass(&rig).await;
    assert_eq!(report.links.links_purged, 1, "{report:?}");
    assert_eq!(
        stack
            .rs_scalar(&format!(
                "SELECT COUNT(*) FROM reverse_shares WHERE id = '{id}'"
            ))
            .await,
        0
    );
}

#[tokio::test]
async fn it_rs_received_files_past_retention_are_hidden_then_removed() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack.rs_create(&rig.alice, &json!({})).await;
    let alias = alias_of(&view);
    let id = id_of(&view);
    let visitor = stack.rs_opened(&alias, &json!({})).await;
    stack.rs_upload(&alias, &visitor, "old.txt", b"12345").await;
    rig.settle().await;
    let files = stack
        .read(&format!("{OWNER_API}/{id}/files"), &rig.alice)
        .await
        .json();
    let received = files[0]["id"].as_str().unwrap().to_owned();
    let used = format!("SELECT used_bytes FROM users WHERE id = '{}'", rig.alice.id);
    let used_before = stack.rs_scalar(&used).await;

    stack
        .execute("UPDATE received_files SET expires_at = '2000-01-01T00:00:00.000Z'")
        .await;
    assert_eq!(
        stack
            .read(&format!("{OWNER_API}/{id}/files"), &rig.alice)
            .await
            .json(),
        json!([])
    );
    assert_code(
        &stack
            .read(&format!("{RECEIVED}/{received}/content"), &rig.alice)
            .await,
        StatusCode::NOT_FOUND,
        "FILE_NOT_FOUND",
    );
    assert_eq!(
        stack
            .read(&format!("{OWNER_API}/{id}/archive"), &rig.alice)
            .await
            .status,
        StatusCode::NOT_FOUND
    );

    let report = super::transfer_reaper::pass(&rig).await;
    assert_eq!(report.links.received_expired, 1, "{report:?}");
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
    assert_eq!(stack.rs_scalar(&used).await, used_before - 5);
    assert_eq!(
        stack
            .rs_scalar(&format!(
                "SELECT file_count + total_bytes FROM reverse_shares WHERE id = '{id}'"
            ))
            .await,
        0
    );
}

#[tokio::test]
async fn it_rs_upload_sessions_expire_and_old_ones_are_removed() {
    let rig = Rig::new().await;
    let stack = &rig.stack;
    let view = stack.rs_create(&rig.alice, &json!({})).await;
    let alias = alias_of(&view);
    let visitor = stack.rs_opened(&alias, &json!({})).await;

    stack.clock.advance(Duration::from_secs(25 * 60 * 60));
    let report = super::transfer_reaper::pass(&rig).await;
    assert_eq!(report.links.sessions_expired, 1, "{report:?}");
    assert_eq!(
        stack
            .rs_scalar("SELECT COUNT(*) FROM reverse_share_upload_sessions WHERE state = 'expired'")
            .await,
        1
    );
    assert_code(
        &stack.rs_transfer(&alias, &visitor, &[("a.txt", 1)]).await,
        StatusCode::UNAUTHORIZED,
        "REVERSE_SHARE_SESSION_REQUIRED",
    );

    stack.clock.advance(Duration::from_secs(31 * 24 * 60 * 60));
    let report = super::transfer_reaper::pass(&rig).await;
    assert_eq!(report.links.sessions_removed, 1, "{report:?}");
    assert_eq!(
        stack
            .rs_scalar("SELECT COUNT(*) FROM reverse_share_upload_sessions")
            .await,
        0
    );
}
