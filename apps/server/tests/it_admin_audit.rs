pub mod support;

use std::collections::BTreeSet;

use anyhow::{ensure, Context, Result};
use reqwest::StatusCode;
use serde_json::{json, Value};

use support::client::{v7, Creds, Db, Http, SessionSpec};
use support::TestApplication;

const AUDIT: &str = "/api/v1/admin/audit";
/// Every seeded event lies in 2025, before the clock of the test instance,
/// so the events setup records itself never mix into these windows.
const WINDOW: &str = "from=2025-01-01T00:00:00Z&to=2025-12-31T23:59:59Z";
const EARLIER_DAY: &str = "2025-02-01T00:00:00.000Z";
const LATER_DAY: &str = "2025-02-02T00:00:00.000Z";

struct Event {
    n: u64,
    at: &'static str,
    action: &'static str,
    actor_type: &'static str,
    actor_user_id: Option<String>,
    actor_label: Option<&'static str>,
    target_label: Option<&'static str>,
    result: &'static str,
    error_code: Option<&'static str>,
    client_ip: Option<&'static str>,
    metadata: Option<&'static str>,
}

impl Event {
    const fn new(n: u64, at: &'static str, action: &'static str) -> Self {
        Self {
            n,
            at,
            action,
            actor_type: "system",
            actor_user_id: None,
            actor_label: None,
            target_label: None,
            result: "success",
            error_code: None,
            client_ip: None,
            metadata: None,
        }
    }
}

struct World {
    app: TestApplication,
    http: Http,
    db: Db,
    admin: Creds,
    admin_id: String,
}

impl World {
    async fn start(name: &str) -> Result<Self> {
        let app = TestApplication::start(name).await?;
        let http = Http::new(app.url("/")?)?;
        let db = Db::new(app.data_dir());
        let admin = http.setup_admin().await?;
        let admin_id = db
            .scalar_string("SELECT id FROM users WHERE username = 'ada'")
            .await?;
        Ok(Self {
            app,
            http,
            db,
            admin,
            admin_id,
        })
    }

    async fn seed(&self, event: &Event) -> Result<String> {
        let id = v7(9_000 + event.n);
        let mut connection = self.db.writer().await?;
        sqlx::query(
            "INSERT INTO audit_events (id, occurred_at, action, actor_type, actor_user_id,
                actor_label, target_type, target_id, target_label, result, error_code,
                request_id, client_ip, user_agent, metadata_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, CASE WHEN ?7 IS NULL THEN NULL ELSE 'share' END,
                NULL, ?7, ?8, ?9, 'req-seeded', ?10, 'Mozilla/5.0 Firefox/140.0', ?11)",
        )
        .bind(&id)
        .bind(event.at)
        .bind(event.action)
        .bind(event.actor_type)
        .bind(event.actor_user_id.as_deref())
        .bind(event.actor_label)
        .bind(event.target_label)
        .bind(event.result)
        .bind(event.error_code)
        .bind(event.client_ip)
        .bind(event.metadata)
        .execute(&mut connection)
        .await
        .context("seed audit event")?;
        Ok(id)
    }

    async fn get(&self, query: &str) -> Result<Value> {
        self.http
            .get(&format!("{AUDIT}?{query}"), Some(&self.admin))
            .await?
            .expect(StatusCode::OK)?
            .json()
    }

    async fn fails(&self, query: &str, status: StatusCode, code: &str) -> Result<Value> {
        let reply = self
            .http
            .get(&format!("{AUDIT}?{query}"), Some(&self.admin))
            .await?;
        ensure!(
            reply.status == status && reply.error_code()? == code,
            "{query}: expected {status} {code}, got {} {}",
            reply.status,
            reply.body
        );
        reply.json()
    }

    async fn actions(&self, query: &str) -> Result<Vec<String>> {
        let page = self.get(query).await?;
        Ok(page["items"]
            .as_array()
            .context("items")?
            .iter()
            .filter_map(|item| item["action"].as_str().map(str::to_owned))
            .collect())
    }
}

fn keys(value: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = value
        .as_object()
        .map(|object| object.keys().map(String::as_str).collect())
        .unwrap_or_default();
    keys.sort_unstable();
    keys
}

#[tokio::test(flavor = "multi_thread")]
async fn it_admin_audit_requires_an_admin() -> Result<()> {
    let world = World::start("it_admin_audit_authz").await?;
    let anonymous = world.http.get(AUDIT, None).await?;
    ensure!(
        anonymous.status == StatusCode::UNAUTHORIZED && anonymous.error_code()? == "AUTH_REQUIRED",
        "{} {}",
        anonymous.status,
        anonymous.body
    );

    let member = v7(1);
    world.db.insert_user(&member, "member", "user").await?;
    let (_, creds) = world
        .db
        .insert_session(&SessionSpec::active(&member))
        .await?;
    let refused = world.http.get(AUDIT, Some(&creds)).await?;
    ensure!(
        refused.status == StatusCode::FORBIDDEN && refused.error_code()? == "FORBIDDEN",
        "{} {}",
        refused.status,
        refused.body
    );

    world
        .http
        .get(AUDIT, Some(&world.admin))
        .await?
        .expect(StatusCode::OK)?;
    world.app.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn it_admin_audit_list_contract() -> Result<()> {
    let world = World::start("it_admin_audit_contract").await?;
    let mut share = Event::new(1, "2025-06-01T10:00:00.000Z", "SHARE_CREATED");
    share.actor_type = "user";
    share.actor_user_id = Some(world.admin_id.clone());
    share.actor_label = Some("Label recorded at the time");
    share.target_label = Some("Quarterly report");
    share.client_ip = Some("198.51.100.7");
    share.metadata = Some(r#"{"itemCount":3,"passwordProtected":true}"#);
    let share_id = world.seed(&share).await?;

    let reply = world
        .http
        .get(&format!("{AUDIT}?{WINDOW}"), Some(&world.admin))
        .await?
        .expect(StatusCode::OK)?;
    assert_eq!(
        reply
            .headers
            .get("cache-control")
            .map(|value| value.as_bytes()),
        Some(b"no-store".as_slice())
    );
    let page = reply.json()?;
    assert_eq!(keys(&page), ["items", "nextCursor", "totalCount"]);
    assert_eq!(page["totalCount"], Value::Null);
    assert_eq!(page["nextCursor"], Value::Null);
    let items = page["items"].as_array().context("items")?;
    assert_eq!(items.len(), 1);
    let item = &items[0];
    assert_eq!(
        keys(item),
        [
            "action",
            "actorLabel",
            "actorRole",
            "actorType",
            "actorUsername",
            "clientIp",
            "errorCode",
            "group",
            "id",
            "metadata",
            "occurredAt",
            "requestId",
            "result",
            "targetId",
            "targetLabel",
            "targetType",
            "userAgent",
        ]
    );
    assert_eq!(item["id"], share_id.as_str());
    assert_eq!(item["occurredAt"], "2025-06-01T10:00:00.000Z");
    assert_eq!(item["action"], "SHARE_CREATED");
    assert_eq!(item["group"], "shares");
    assert_eq!(item["actorType"], "user");
    assert_eq!(item["actorUsername"], "ada");
    assert_eq!(item["actorRole"], "admin");
    assert_eq!(item["actorLabel"], "Label recorded at the time");
    assert_eq!(item["targetType"], "share");
    assert_eq!(item["targetLabel"], "Quarterly report");
    assert_eq!(item["result"], "success");
    assert_eq!(item["errorCode"], Value::Null);
    assert_eq!(item["clientIp"], "198.51.100.7");
    assert_eq!(item["requestId"], "req-seeded");
    assert_eq!(
        item["metadata"],
        json!({ "itemCount": "3", "passwordProtected": "true" })
    );

    // A renamed account shows its current name, not the one it had then.
    world
        .db
        .execute("UPDATE users SET username = 'countess' WHERE username = 'ada'")
        .await?;
    let renamed = world.get(WINDOW).await?;
    assert_eq!(renamed["items"][0]["actorUsername"], "countess");
    world.app.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn it_admin_audit_filters_by_group_result_time_and_search() -> Result<()> {
    let world = World::start("it_admin_audit_filters").await?;
    let mut failed = Event::new(1, "2025-03-01T08:00:00.000Z", "LOGIN_FAILED");
    failed.actor_type = "anonymous";
    failed.actor_label = Some("mallory_50%");
    failed.result = "denied";
    failed.error_code = Some("AUTH_INVALID_CREDENTIALS");
    failed.client_ip = Some("203.0.113.9");
    world.seed(&failed).await?;
    let mut upload = Event::new(2, "2025-04-01T08:00:00.000Z", "FILE_UPLOADED");
    upload.actor_type = "user";
    upload.actor_user_id = Some(world.admin_id.clone());
    upload.target_label = Some("holiday.jpg");
    upload.client_ip = Some("198.51.100.7");
    world.seed(&upload).await?;
    let mut job = Event::new(3, "2025-05-01T08:00:00.000Z", "JOB_DEAD_LETTERED");
    job.result = "failure";
    job.error_code = Some("JOB_HANDLER_FAILED");
    world.seed(&job).await?;
    world
        .seed(&Event::new(
            4,
            "2025-06-01T08:00:00.000Z",
            "SOME_RETIRED_ACTION",
        ))
        .await?;
    world
        .seed(&Event::new(
            5,
            "2025-07-01T08:00:00.000Z",
            "RECEIVED_FILE_MOVED",
        ))
        .await?;

    assert_eq!(
        world.actions(WINDOW).await?,
        [
            "RECEIVED_FILE_MOVED",
            "SOME_RETIRED_ACTION",
            "JOB_DEAD_LETTERED",
            "FILE_UPLOADED",
            "LOGIN_FAILED",
        ]
    );
    for (filter, expected) in [
        ("group=security", vec!["LOGIN_FAILED"]),
        ("group=files", vec!["FILE_UPLOADED"]),
        ("group=receiveLinks", vec!["RECEIVED_FILE_MOVED"]),
        ("group=users", vec![]),
        (
            "group=system",
            vec!["SOME_RETIRED_ACTION", "JOB_DEAD_LETTERED"],
        ),
        ("result=denied", vec!["LOGIN_FAILED"]),
        ("result=failure", vec!["JOB_DEAD_LETTERED"]),
        ("q=ADA", vec!["FILE_UPLOADED"]),
        ("q=holiday", vec!["FILE_UPLOADED"]),
        ("q=203.0.113", vec!["LOGIN_FAILED"]),
        ("q=50%25", vec!["LOGIN_FAILED"]),
        ("q=lor_", vec![]),
        ("q=%25%25", vec![]),
    ] {
        let actions = world.actions(&format!("{WINDOW}&{filter}")).await?;
        assert_eq!(actions, expected, "{filter}");
    }
    let inclusive = "from=2025-04-01T08:00:00Z&to=2025-05-01T08:00:00Z";
    let both_ends = world.actions(inclusive).await?;
    assert_eq!(both_ends, ["JOB_DEAD_LETTERED", "FILE_UPLOADED"]);
    let offset = "from=2025-04-01T11:00:00%2B03:00&to=2025-04-01T11:00:00%2B03:00";
    assert_eq!(world.actions(offset).await?, ["FILE_UPLOADED"]);

    for (query, field) in [
        ("group=everything", "group"),
        ("result=ok", "result"),
        ("from=2025-01-01", "from"),
        ("from=2025-02-01T00:00:00Z&to=2025-01-01T00:00:00Z", "to"),
        ("sort=occurredAt:asc", "sort"),
        ("q=a", "q"),
        ("limit=201", "limit"),
    ] {
        let error = world
            .fails(query, StatusCode::UNPROCESSABLE_ENTITY, "VALIDATION_ERROR")
            .await?;
        assert_eq!(
            error["error"]["details"]["fields"],
            json!([field]),
            "{query}"
        );
    }
    world.app.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn it_admin_audit_pages_newest_first_with_an_id_tiebreak() -> Result<()> {
    let world = World::start("it_admin_audit_paging").await?;
    let mut seeded = Vec::new();
    for n in 0..7 {
        // Pairs share a timestamp, so the id decides their order.
        let at = if n % 2 == 0 { LATER_DAY } else { EARLIER_DAY };
        let id = world.seed(&Event::new(n, at, "SETTING_CHANGED")).await?;
        seeded.push((at, id));
    }
    seeded.sort_by(|left, right| right.cmp(left));
    let expected: Vec<String> = seeded.into_iter().map(|(_, id)| id).collect();

    let mut listed = Vec::new();
    let mut cursor: Option<String> = None;
    let mut pages = 0;
    loop {
        let query = match &cursor {
            Some(cursor) => format!("{WINDOW}&limit=3&cursor={cursor}"),
            None => format!("{WINDOW}&limit=3"),
        };
        let page = world.get(&query).await?;
        for item in page["items"].as_array().context("items")? {
            listed.push(item["id"].as_str().context("id")?.to_owned());
        }
        pages += 1;
        cursor = page["nextCursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
        ensure!(pages < 10, "pagination does not terminate");
    }
    assert_eq!(pages, 3);
    assert_eq!(listed, expected);
    assert_eq!(listed.iter().collect::<BTreeSet<_>>().len(), 7);

    let first = world.get(&format!("{WINDOW}&limit=3")).await?;
    let cursor = first["nextCursor"].as_str().context("cursor")?.to_owned();
    let mut tampered = cursor.into_bytes();
    let last = tampered.len() - 1;
    tampered[last] = if tampered[last] == b'A' { b'B' } else { b'A' };
    let tampered = String::from_utf8(tampered)?;
    world
        .fails(
            &format!("{WINDOW}&limit=3&cursor={tampered}"),
            StatusCode::BAD_REQUEST,
            "CURSOR_INVALID",
        )
        .await?;
    world
        .fails(
            "cursor=not-a-cursor",
            StatusCode::BAD_REQUEST,
            "CURSOR_INVALID",
        )
        .await?;
    world.app.shutdown().await;
    Ok(())
}
