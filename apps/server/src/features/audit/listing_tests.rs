use std::collections::BTreeSet;

use serde_json::{json, Value};
use sqlx::{QueryBuilder, Row, Sqlite};
use tempfile::TempDir;

use super::listing::{
    group_of, group_of_code, parse_query, AuditActorType, AuditEventItem, AuditGroup, AuditRecord,
    AuditResult, ContainsPattern,
};
use super::listing_repo::{self as repo, push_list};
use super::model::AuditAction;
use crate::config::SqliteSynchronous;
use crate::infra::crypto::hkdf::KeyRing;
use crate::infra::crypto::instance_key::InstanceKey;
use crate::infra::db::{DbPools, MIGRATOR};
use crate::infra::http::pagination::SearchQuery;

const SHARE_METADATA: &str = r#"{"itemCount":3,"passwordProtected":true}"#;

fn keys() -> KeyRing {
    let dir = TempDir::new().unwrap();
    let (key, _) = InstanceKey::load_or_create(dir.path()).unwrap();
    KeyRing::new(&key)
}

fn rejected_field(raw_query: &str) -> Value {
    let error = parse_query(Some(raw_query), &keys()).err().unwrap();
    serde_json::to_value(error.details()).unwrap()
}

#[test]
fn unit_audit_every_action_has_one_group_and_every_group_has_actions() {
    let mut seen = BTreeSet::new();
    for group in AuditGroup::ALL {
        let actions = group.actions();
        assert!(!actions.is_empty(), "{}", group.as_str());
        for action in &actions {
            assert!(seen.insert(*action), "{action} is in two groups");
        }
        assert_eq!(
            actions.len() + group.other_actions().len(),
            AuditAction::ALL.len()
        );
    }
    assert_eq!(seen.len(), AuditAction::ALL.len());
    for action in AuditAction::ALL {
        assert_eq!(group_of_code(action.as_str()), group_of(*action));
    }
}

#[test]
fn unit_audit_groups_follow_the_page_filters() {
    for (action, group) in [
        (AuditAction::LoginFailed, AuditGroup::Security),
        (AuditAction::TrustedDeviceRevoked, AuditGroup::Security),
        (AuditAction::IdentityLinkRemoved, AuditGroup::Security),
        (AuditAction::InviteConsumed, AuditGroup::Users),
        (AuditAction::QuotaOverrideChanged, AuditGroup::Users),
        (AuditAction::TransferExpired, AuditGroup::Files),
        (AuditAction::ShareRecipientsChanged, AuditGroup::Shares),
        (AuditAction::ReceivedFileMoved, AuditGroup::ReceiveLinks),
        (AuditAction::IdentityProviderCreated, AuditGroup::System),
        (AuditAction::OperatorCliPasswordReset, AuditGroup::System),
    ] {
        assert_eq!(group_of(action), group, "{}", action.as_str());
    }
    let unknown = group_of_code("SOMETHING_FROM_THE_FUTURE");
    assert_eq!(unknown, AuditGroup::System);
    assert_eq!(
        AuditGroup::ALL.map(AuditGroup::as_str),
        [
            "security",
            "users",
            "files",
            "shares",
            "receiveLinks",
            "system"
        ]
    );
    for group in AuditGroup::ALL {
        assert_eq!(serde_json::to_value(group).unwrap(), json!(group.as_str()));
    }
}

#[test]
fn unit_audit_search_is_a_literal_substring() {
    let query = SearchQuery::parse(Some(" 50%_a\\b ")).unwrap();
    let pattern = ContainsPattern::parse(query.as_ref()).unwrap().unwrap();
    assert_eq!(pattern.as_str(), "%50\\%\\_a\\\\b%");

    let blank = SearchQuery::parse(Some("   ")).unwrap();
    assert!(ContainsPattern::parse(blank.as_ref()).is_err());
    assert_eq!(ContainsPattern::parse(None).unwrap(), None);
}

#[test]
fn unit_audit_query_parameters_are_closed() {
    let keys = keys();
    let query = parse_query(
        Some("q=ada&group=receiveLinks&result=denied&from=2026-12-01T00:00:00%2B03:00&to=2026-12-02T00:00:00Z&limit=25"),
        &keys,
    )
    .unwrap();
    assert_eq!(query.filter.group, Some(AuditGroup::ReceiveLinks));
    assert_eq!(query.filter.result, Some(AuditResult::Denied));
    assert_eq!(
        query.filter.from.unwrap().to_string(),
        "2026-11-30T21:00:00.000Z"
    );
    assert_eq!(
        query.filter.to.unwrap().to_string(),
        "2026-12-02T00:00:00.000Z"
    );
    assert_eq!(query.page.limit().get(), 25);
    assert!(parse_query(None, &keys).is_ok());

    for (raw, field) in [
        ("group=all", "group"),
        ("group=Security", "group"),
        ("group=users&group=files", "group"),
        ("result=ok", "result"),
        ("from=yesterday", "from"),
        ("from=2026-12-01", "from"),
        ("to=2026-12-01T00:00:00", "to"),
        ("from=2026-12-02T00:00:00Z&to=2026-12-01T00:00:00Z", "to"),
        ("sort=occurredAt:desc", "sort"),
        ("q=a", "q"),
        ("q=%20%20%20", "q"),
        ("limit=0", "limit"),
    ] {
        assert_eq!(rejected_field(raw), json!({ "fields": [field] }), "{raw}");
    }
}

#[test]
fn unit_audit_list_sql_binds_every_value() {
    let keys = keys();
    let query = parse_query(
        Some("q=evil%27%20OR%201%3D1&group=system&result=failure&from=2026-12-01T00:00:00Z"),
        &keys,
    )
    .unwrap();
    let mut sql = QueryBuilder::<Sqlite>::new("");
    push_list(&mut sql, &query.filter, &query.page);
    let text = sql.sql().as_str().to_owned();
    assert!(!text.contains("evil"), "{text}");
    assert!(!text.contains("LOGIN_SUCCEEDED"), "{text}");
    assert!(!text.contains("failure"), "{text}");
    assert!(text.contains("e.action NOT IN ("), "{text}");
    assert!(
        text.contains("LEFT JOIN users u ON u.id = e.actor_user_id"),
        "{text}"
    );
    assert!(text.contains("ESCAPE '\\'"), "{text}");
    assert!(
        text.contains("ORDER BY e.occurred_at DESC, e.id DESC"),
        "{text}"
    );
}

fn record(action: &str, metadata: Option<&str>) -> AuditRecord {
    AuditRecord {
        id: "0192f3a1-0000-7000-8000-000000000001".parse().unwrap(),
        occurred_at: "2026-12-01T10:00:00.000Z".parse().unwrap(),
        action: action.to_owned(),
        actor_type: AuditActorType::User,
        actor_username: Some("ada".to_owned()),
        actor_role: Some("admin".to_owned()),
        actor_label: Some("Ada Lovelace".to_owned()),
        target_type: None,
        target_id: None,
        target_label: None,
        result: AuditResult::Success,
        error_code: None,
        client_ip: Some("198.51.100.7".to_owned()),
        user_agent: None,
        request_id: Some("req-1".to_owned()),
        metadata_json: metadata.map(str::to_owned),
    }
}

#[test]
fn unit_audit_item_parses_metadata_and_names_its_group() {
    let event = AuditEventItem::new(record("SHARE_CREATED", Some(SHARE_METADATA)));
    let item = serde_json::to_value(event).unwrap();
    assert_eq!(item["group"], "shares");
    assert_eq!(item["actorType"], "user");
    assert_eq!(item["actorUsername"], "ada");
    assert_eq!(item["result"], "success");
    assert_eq!(
        item["metadata"],
        json!({ "itemCount": "3", "passwordProtected": "true" })
    );
    let mut keys: Vec<&str> = item
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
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

    for raw in [None, Some("[1,2]"), Some("not json")] {
        let event = AuditEventItem::new(record("LOGOUT", raw));
        let item = serde_json::to_value(event).unwrap();
        assert_eq!(item["metadata"], Value::Null, "{raw:?}");
        assert_eq!(item["group"], "security");
    }
}

#[tokio::test]
async fn it_audit_list_reads_newest_first_through_the_time_index() {
    let root = TempDir::new().unwrap();
    let pools = DbPools::open(root.path(), 4, SqliteSynchronous::Full)
        .await
        .unwrap();
    pools.migrate(&MIGRATOR).await.unwrap();
    let keys = keys();
    let query = parse_query(Some("limit=50"), &keys).unwrap();

    let mut plan = QueryBuilder::<Sqlite>::new("EXPLAIN QUERY PLAN ");
    push_list(&mut plan, &query.filter, &query.page);
    let detail = plan
        .build()
        .fetch_all(pools.reader().executor())
        .await
        .unwrap()
        .iter()
        .map(|row| row.get::<String, _>("detail"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(detail.contains("ix_audit_events_occurred"), "{detail}");
    assert!(!detail.contains("TEMP B-TREE"), "{detail}");

    let rows = repo::list(pools.reader(), &query.filter, &query.page)
        .await
        .unwrap();
    assert!(rows.is_empty());
}
