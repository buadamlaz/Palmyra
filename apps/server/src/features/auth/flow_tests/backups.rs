use super::profile::{assert_code, Call};
use super::*;

const BACKUPS: &str = "/api/v1/admin/backups";
const SCHEDULE: &str = "/api/v1/admin/backups/schedule";

impl Stack {
    async fn backup_call(
        &self,
        method: Method,
        path: &str,
        creds: &Credentials,
        body: Option<&Value>,
    ) -> Fetched {
        self.clock.advance(Duration::from_secs(1));
        let mut call = Call::new(method, path, creds);
        if let Some(body) = body {
            call = call.json(body);
        }
        self.call(call, 21).await
    }

    async fn backup_actions(&mut self) -> Vec<String> {
        self.flush_audit().await;
        self.strings(
            "SELECT action FROM audit_events WHERE action LIKE 'BACKUP_%' ORDER BY occurred_at, rowid",
        )
        .await
    }
}

/// The names of the entries of a stored ZIP, read from its central directory.
fn zip_entries(bytes: &[u8]) -> Vec<String> {
    const CENTRAL: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
    let mut names = Vec::new();
    let mut at = 0;
    while at + 46 <= bytes.len() {
        if bytes[at..at + 4] == CENTRAL {
            let length = usize::from(u16::from_le_bytes([bytes[at + 28], bytes[at + 29]]));
            names.push(String::from_utf8(bytes[at + 46..at + 46 + length].to_vec()).unwrap());
            at += 46 + length;
        } else {
            at += 1;
        }
    }
    names
}

#[tokio::test(flavor = "multi_thread")]
async fn it_backups_are_taken_listed_downloaded_and_deleted_by_an_admin() {
    let root = TempDir::new().unwrap();
    let clock = TestClock::new(START);
    let mut stack = Stack::start(root.path(), &clock).await;
    let (admin, _) = stack.settings_admin().await;

    let empty = stack.backup_call(Method::GET, BACKUPS, &admin, None).await;
    assert_eq!(empty.status, StatusCode::OK, "{}", empty.text());
    assert_eq!(
        empty.json()["schedule"],
        json!({ "frequency": "off", "keepCount": 7 })
    );
    assert_eq!(empty.json()["backups"], json!([]));

    let created = stack.backup_call(Method::POST, BACKUPS, &admin, None).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text());
    let name = created.json()["name"].as_str().unwrap().to_owned();
    assert!(name.starts_with("palmyra-backup-") && name.ends_with("-manual.zip"));
    assert_eq!(created.json()["automatic"], json!(false));

    let listed = stack.backup_call(Method::GET, BACKUPS, &admin, None).await;
    assert_eq!(listed.json()["backups"][0]["name"], json!(name));

    let check = stack
        .backup_call(
            Method::POST,
            &format!("{BACKUPS}/{name}/check"),
            &admin,
            None,
        )
        .await;
    assert_eq!(check.status, StatusCode::NO_CONTENT, "{}", check.text());

    let download = stack
        .backup_call(Method::GET, &format!("{BACKUPS}/{name}"), &admin, None)
        .await;
    assert_eq!(download.status, StatusCode::OK, "{}", download.text());
    assert_eq!(download.headers[CONTENT_TYPE], "application/zip");
    assert_eq!(zip_entries(&download.body), ["palmyra.db", "instance.key"]);

    for unknown in [
        "palmyra.db",
        "..%2Finstance.key",
        "palmyra-backup-20260101T000000Z-auto.zip",
    ] {
        let missing = stack
            .backup_call(Method::GET, &format!("{BACKUPS}/{unknown}"), &admin, None)
            .await;
        assert_eq!(
            missing.status,
            StatusCode::NOT_FOUND,
            "{unknown}: {}",
            missing.text()
        );
    }

    let deleted = stack
        .backup_call(Method::DELETE, &format!("{BACKUPS}/{name}"), &admin, None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.text());
    let after = stack.backup_call(Method::GET, BACKUPS, &admin, None).await;
    assert_eq!(after.json()["backups"], json!([]));

    assert_eq!(
        stack.backup_actions().await,
        ["BACKUP_CREATED", "BACKUP_DOWNLOADED", "BACKUP_DELETED"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn it_backup_schedule_is_validated_and_audited() {
    let root = TempDir::new().unwrap();
    let clock = TestClock::new(START);
    let mut stack = Stack::start(root.path(), &clock).await;
    let (admin, _) = stack.settings_admin().await;

    for body in [
        json!({ "frequency": "hourly", "keepCount": 7 }),
        json!({ "frequency": "daily", "keepCount": 0 }),
        json!({ "frequency": "daily", "keepCount": 101 }),
        json!({ "frequency": "daily", "keepCount": 7, "extra": true }),
    ] {
        let refused = stack
            .backup_call(Method::PUT, SCHEDULE, &admin, Some(&body))
            .await;
        assert_code(
            &refused,
            StatusCode::UNPROCESSABLE_ENTITY,
            "VALIDATION_ERROR",
        );
    }

    let body = json!({ "frequency": "weekly", "keepCount": 3 });
    let saved = stack
        .backup_call(Method::PUT, SCHEDULE, &admin, Some(&body))
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text());
    assert_eq!(saved.json(), body);
    let read = stack.backup_call(Method::GET, BACKUPS, &admin, None).await;
    assert_eq!(read.json()["schedule"], body);

    // The same schedule again changes nothing and is not audited twice.
    stack
        .backup_call(Method::PUT, SCHEDULE, &admin, Some(&body))
        .await;
    assert_eq!(stack.backup_actions().await, ["BACKUP_SCHEDULE_CHANGED"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn it_backups_need_an_admin_and_a_recent_sign_in_to_leave_the_server() {
    let root = TempDir::new().unwrap();
    let clock = TestClock::new(START);
    let stack = Stack::start(root.path(), &clock).await;
    let (admin, _) = stack.settings_admin().await;
    let user = stack.settings_user("ordinary", 12).await;

    let forbidden = stack.backup_call(Method::GET, BACKUPS, &user, None).await;
    assert_code(&forbidden, StatusCode::FORBIDDEN, "FORBIDDEN");
    let forbidden = stack.backup_call(Method::POST, BACKUPS, &user, None).await;
    assert_code(&forbidden, StatusCode::FORBIDDEN, "FORBIDDEN");

    let created = stack.backup_call(Method::POST, BACKUPS, &admin, None).await;
    let name = created.json()["name"].as_str().unwrap().to_owned();

    // Past the recent sign-in window a backup is still listed, but not handed out or deleted.
    clock.advance(Duration::from_secs(60 * 60));
    let listed = stack.backup_call(Method::GET, BACKUPS, &admin, None).await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.text());
    for (method, path) in [
        (Method::POST, format!("{BACKUPS}/{name}/check")),
        (Method::GET, format!("{BACKUPS}/{name}")),
        (Method::DELETE, format!("{BACKUPS}/{name}")),
    ] {
        let refused = stack.backup_call(method, &path, &admin, None).await;
        assert_code(&refused, StatusCode::FORBIDDEN, "AUTH_RECENT_AUTH_REQUIRED");
    }
}
