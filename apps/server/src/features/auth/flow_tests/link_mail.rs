//! Mails an owner sends about a link: share recipients and receive-link
//! invites, their limits and what the mails may contain.

use super::folders::{Member, HOST_A, HOST_B};
use super::profile::assert_code;
use super::*;
use crate::domain::clock::Clock;

const SHARES: &str = "/api/v1/shares";
const RECEIVE: &str = "/api/v1/reverse-shares";
const LINK_PASSWORD: &str = "correct horse 7";

fn id_of(value: &Value) -> String {
    value["id"].as_str().unwrap().to_owned()
}

/// The HTML part escapes `/` and quotes; compare its text in plain form.
fn unescape(html: &str) -> String {
    html.replace("&#x2f;", "/")
        .replace("&#x27;", "'")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

fn scope_of(fetched: &Fetched) -> String {
    fetched.json()["error"]["details"]["scope"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

impl Stack {
    async fn deliver_all_mail(&self) {
        let queued = self
            .scalar_i64("SELECT COUNT(*) FROM email_outbox WHERE state IN ('pending','sending')")
            .await;
        for _ in 0..queued {
            self.deliver_mail().await;
        }
    }

    async fn link_mail_count(&self, owner: &Member) -> i64 {
        self.scalar_i64(&format!(
            "SELECT COUNT(*) FROM email_outbox WHERE batch_key = 'link-mail:{}'",
            owner.id
        ))
        .await
    }

    /// Fills the owner's hourly budget up to `count` mails queued now.
    async fn seed_link_mail(&self, owner: &Member, count: usize) {
        let now = Timestamp::try_from(self.clock.now()).unwrap();
        for _ in 0..count {
            self.execute(&format!(
                "INSERT INTO email_outbox (id, kind, to_email, locale, params_json, state, batch_key,
                                           scheduled_at, created_at, updated_at)
                 VALUES ('{}', 'share_recipient_notify', 'seed@example.test', 'en-US', '{{}}',
                         'canceled', 'link-mail:{}', '{now}', '{now}', '{now}')",
                self.fresh_id(),
                owner.id
            ))
            .await;
        }
    }

    async fn share_with(&self, member: &Member, body: &Value) -> Fetched {
        self.api(Method::POST, SHARES, member, Some(body)).await
    }
}

#[tokio::test]
async fn it_link_mail_share_recipients_are_mailed_without_the_password() {
    let root = TempDir::new().unwrap();
    let mut stack = Stack::start(root.path(), &TestClock::new(START)).await;
    stack.enable_smtp().await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.seed_owned_file(alice.id, None, "plan.pdf", 1).await;

    let created = stack
        .share_with(
            &alice,
            &json!({
                "name": "Q4",
                "password": LINK_PASSWORD,
                "fileIds": [file],
                "recipients": ["Bob@Example.com", " bob@example.com ", "carol@example.com"]
            }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text());
    let share = created.json();
    let alias = share["alias"].as_str().unwrap().to_owned();
    let recipients = share["recipients"].as_array().unwrap();
    assert_eq!(recipients.len(), 2);
    assert_eq!(recipients[0]["email"], "Bob@Example.com");
    assert_eq!(recipients[1]["email"], "carol@example.com");
    for recipient in recipients {
        assert_eq!(recipient["lastNotifyState"], "pending");
        assert_eq!(recipient["notifyCount"], 1);
        assert!(recipient["lastNotifiedAt"].is_string());
        assert!(recipient["addedAt"].is_string());
    }
    assert_eq!(stack.link_mail_count(&alice).await, 2);

    stack.deliver_all_mail().await;
    let captured = stack.mail.captured();
    assert_eq!(captured.len(), 2);
    for mail in &captured {
        let message = &mail.message;
        for body in [message.text.clone(), unescape(&message.html)] {
            assert!(!body.contains(LINK_PASSWORD), "{body}");
            assert!(body.contains("Ask the sender"), "{body}");
            assert!(body.contains(&format!("/s/{alias}")), "{body}");
            assert!(body.contains("Ada Lovelace"), "{body}");
            assert!(body.contains("plan.pdf"), "{body}");
        }
        assert!(message.subject.contains("Ada Lovelace"));
        assert!(!message.subject.contains(LINK_PASSWORD));
    }
    let to: Vec<String> = captured
        .iter()
        .map(|mail| mail.message.to.email.as_str().to_owned())
        .collect();
    assert!(to.contains(&"Bob@Example.com".to_owned()), "{to:?}");

    let detail = stack
        .read(&format!("{SHARES}/{}", id_of(&share)), &alice)
        .await;
    assert_eq!(detail.status, StatusCode::OK);
    for recipient in detail.json()["recipients"].as_array().unwrap() {
        assert_eq!(recipient["lastNotifyState"], "sent");
    }

    stack.flush_audit().await;
    let rows = stack.audit_rows("SHARE_RECIPIENTS_CHANGED").await;
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].2.contains('@'), "{}", rows[0].2);
    let metadata: Value = serde_json::from_str(&rows[0].2).unwrap();
    assert_eq!(metadata, json!({ "added": 2, "removed": 0, "mailed": 2 }));
}

#[tokio::test]
async fn it_link_mail_share_without_smtp_stores_skipped() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.seed_owned_file(alice.id, None, "plan.pdf", 1).await;

    let created = stack
        .share_with(
            &alice,
            &json!({ "fileIds": [file], "recipients": ["bob@example.com"] }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text());
    let share = created.json();
    let recipient = &share["recipients"][0];
    assert_eq!(recipient["lastNotifyState"], "skipped_no_smtp");
    assert_eq!(recipient["notifyCount"], 0);
    assert_eq!(recipient["lastNotifiedAt"], Value::Null);
    assert_eq!(
        stack.scalar_i64("SELECT COUNT(*) FROM email_outbox").await,
        0
    );

    // A resend without a mail server is recorded, not refused.
    let resend = stack
        .api(
            Method::POST,
            &format!(
                "{SHARES}/{}/recipients/{}/notify",
                id_of(&share),
                id_of(recipient)
            ),
            &alice,
            None,
        )
        .await;
    assert_eq!(resend.status, StatusCode::OK, "{}", resend.text());
    assert_eq!(resend.json()["lastNotifyState"], "skipped_no_smtp");

    // Added without mail: no state at all.
    let added = stack
        .api(
            Method::POST,
            &format!("{SHARES}/{}/recipients", id_of(&share)),
            &alice,
            Some(&json!({ "emails": ["carol@example.com"], "notify": false })),
        )
        .await;
    assert_eq!(added.status, StatusCode::OK, "{}", added.text());
    assert_eq!(
        added.json()["recipients"][1]["lastNotifyState"],
        Value::Null
    );
}

#[tokio::test]
async fn it_link_mail_share_limits_cooldown_and_hourly_budget() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    stack.enable_smtp().await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.seed_owned_file(alice.id, None, "plan.pdf", 1).await;

    let too_many: Vec<String> = (0..21).map(|n| format!("u{n}@example.com")).collect();
    let refused = stack
        .share_with(
            &alice,
            &json!({ "fileIds": [file], "recipients": too_many }),
        )
        .await;
    assert_code(
        &refused,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    );
    assert!(refused.text().contains("recipients"), "{}", refused.text());
    let invalid = stack
        .share_with(
            &alice,
            &json!({ "fileIds": [file], "recipients": ["nope"] }),
        )
        .await;
    assert_code(
        &invalid,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    );
    assert_eq!(stack.scalar_i64("SELECT COUNT(*) FROM shares").await, 0);

    let share = stack
        .share_with(
            &alice,
            &json!({ "fileIds": [file], "recipients": ["bob@example.com"] }),
        )
        .await
        .json();
    let id = id_of(&share);
    let recipient = id_of(&share["recipients"][0]);
    let notify = format!("{SHARES}/{id}/recipients/{recipient}/notify");

    let cooling = stack.api(Method::POST, &notify, &alice, None).await;
    assert_code(&cooling, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED");
    assert_eq!(scope_of(&cooling), "link_mail.recipient_cooldown");
    assert_eq!(cooling.retry_after(), Some(900));

    stack.clock.advance(Duration::from_secs(16 * 60));
    let resent = stack.api(Method::POST, &notify, &alice, None).await;
    assert_eq!(resent.status, StatusCode::OK, "{}", resent.text());
    assert_eq!(resent.json()["notifyCount"], 2);
    assert_eq!(resent.json()["lastNotifyState"], "pending");

    // 1 recipient on the share: 20 more would be 21.
    let twenty: Vec<String> = (0..20).map(|n| format!("v{n}@example.com")).collect();
    let full = stack
        .api(
            Method::POST,
            &format!("{SHARES}/{id}/recipients"),
            &alice,
            Some(&json!({ "emails": twenty })),
        )
        .await;
    assert_code(&full, StatusCode::UNPROCESSABLE_ENTITY, "VALIDATION_ERROR");
    assert!(full.text().contains("emails"), "{}", full.text());

    // Two mails are queued; 48 more fill the hour.
    stack.seed_link_mail(&alice, 48).await;
    let over = stack
        .api(
            Method::POST,
            &format!("{SHARES}/{id}/recipients"),
            &alice,
            Some(&json!({ "emails": ["carol@example.com"] })),
        )
        .await;
    assert_code(&over, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED");
    assert_eq!(scope_of(&over), "link_mail.user_hourly");
    let wait = over.retry_after().unwrap();
    assert!(wait > 0 && wait <= 3600, "{wait}");
    assert_eq!(
        stack
            .scalar_i64("SELECT COUNT(*) FROM share_recipients")
            .await,
        1
    );
    let create_over = stack
        .share_with(
            &alice,
            &json!({ "fileIds": [file], "recipients": ["dave@example.com"] }),
        )
        .await;
    assert_code(&create_over, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED");
    assert_eq!(scope_of(&create_over), "link_mail.user_hourly");
    assert_eq!(stack.scalar_i64("SELECT COUNT(*) FROM shares").await, 1);

    // Adding without mail is not limited by the mail budget.
    let quiet = stack
        .api(
            Method::POST,
            &format!("{SHARES}/{id}/recipients"),
            &alice,
            Some(&json!({ "emails": ["carol@example.com"], "notify": false })),
        )
        .await;
    assert_eq!(quiet.status, StatusCode::OK, "{}", quiet.text());

    // The window rolls.
    stack.clock.advance(Duration::from_secs(3601));
    let later = stack
        .api(
            Method::POST,
            &format!("{SHARES}/{id}/recipients"),
            &alice,
            Some(&json!({ "emails": ["erin@example.com"] })),
        )
        .await;
    assert_eq!(later.status, StatusCode::OK, "{}", later.text());
    assert_eq!(later.json()["recipients"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn it_link_mail_share_isolation_state_and_cascade() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    stack.enable_smtp().await;
    let alice = stack.member("alice", HOST_A).await;
    let bob = stack.member("bob", HOST_B).await;
    let file = stack.seed_owned_file(alice.id, None, "plan.pdf", 1).await;
    let share = stack
        .share_with(
            &alice,
            &json!({ "fileIds": [file], "recipients": ["carol@example.com", "dave@example.com"] }),
        )
        .await
        .json();
    let id = id_of(&share);
    let recipient = id_of(&share["recipients"][0]);

    for (method, path, body) in [
        (
            Method::POST,
            format!("{SHARES}/{id}/recipients"),
            Some(json!({ "emails": ["x@example.com"] })),
        ),
        (
            Method::DELETE,
            format!("{SHARES}/{id}/recipients/{recipient}"),
            None,
        ),
        (
            Method::POST,
            format!("{SHARES}/{id}/recipients/{recipient}/notify"),
            None,
        ),
    ] {
        let fetched = stack.api(method.clone(), &path, &bob, body.as_ref()).await;
        assert_code(&fetched, StatusCode::NOT_FOUND, "SHARE_NOT_FOUND");
    }
    let unknown = stack
        .api(
            Method::DELETE,
            &format!("{SHARES}/{id}/recipients/not-an-id"),
            &alice,
            None,
        )
        .await;
    assert_code(&unknown, StatusCode::NOT_FOUND, "NOT_FOUND");

    // Removing a recipient drops its queued mail.
    let removed = stack
        .api(
            Method::DELETE,
            &format!("{SHARES}/{id}/recipients/{recipient}"),
            &alice,
            None,
        )
        .await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT, "{}", removed.text());
    assert_eq!(
        stack
            .scalar_i64("SELECT COUNT(*) FROM email_outbox WHERE state = 'canceled'")
            .await,
        1
    );

    // An inactive share is not mailed; storing without mail still works.
    let off = stack
        .api(
            Method::PATCH,
            &format!("{SHARES}/{id}"),
            &alice,
            Some(&json!({ "isActive": false })),
        )
        .await;
    assert_eq!(off.status, StatusCode::OK, "{}", off.text());
    let refused = stack
        .api(
            Method::POST,
            &format!("{SHARES}/{id}/recipients"),
            &alice,
            Some(&json!({ "emails": ["erin@example.com"] })),
        )
        .await;
    assert_code(&refused, StatusCode::NOT_FOUND, "SHARE_NOT_AVAILABLE");
    assert_eq!(refused.json()["error"]["details"]["state"], "inactive");
    let quiet = stack
        .api(
            Method::POST,
            &format!("{SHARES}/{id}/recipients"),
            &alice,
            Some(&json!({ "emails": ["erin@example.com"], "notify": false })),
        )
        .await;
    assert_eq!(quiet.status, StatusCode::OK, "{}", quiet.text());

    let deleted = stack
        .api(Method::DELETE, &format!("{SHARES}/{id}"), &alice, None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    assert_eq!(
        stack
            .scalar_i64("SELECT COUNT(*) FROM share_recipients")
            .await,
        0
    );
    assert_eq!(
        stack
            .scalar_i64("SELECT COUNT(*) FROM email_outbox WHERE state = 'pending'")
            .await,
        0,
        "queued mail for a deleted share is canceled"
    );
}

#[tokio::test]
async fn it_link_mail_reverse_share_invites() {
    let root = TempDir::new().unwrap();
    let mut stack = Stack::start(root.path(), &TestClock::new(START)).await;
    stack.enable_smtp().await;
    let alice = stack.member("alice", HOST_A).await;
    let bob = stack.member("bob", HOST_B).await;
    let created = stack
        .api(
            Method::POST,
            RECEIVE,
            &alice,
            Some(&json!({
                "name": "Tax forms",
                "alias": "tax-2026",
                "password": LINK_PASSWORD,
                "expiresAt": "2026-10-01T12:00:00.000Z"
            })),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text());
    let id = id_of(&created.json());
    let invites = format!("{RECEIVE}/{id}/invites");

    let empty = stack.read(&invites, &alice).await;
    assert_eq!(empty.status, StatusCode::OK, "{}", empty.text());
    assert_eq!(empty.json(), json!([]));

    let invited = stack
        .api(
            Method::POST,
            &invites,
            &alice,
            Some(&json!({ "emails": ["ann@example.com", "ben@example.com", "ANN@example.com"] })),
        )
        .await;
    assert_eq!(invited.status, StatusCode::OK, "{}", invited.text());
    let list = invited.json();
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert_eq!(list[0]["email"], "ann@example.com");
    assert_eq!(list[0]["lastSendState"], "pending");
    assert_eq!(list[0]["sendCount"], 1);
    assert!(list[0]["invitedAt"].is_string());
    assert!(list[0]["lastSentAt"].is_string());
    let ann = id_of(&list[0]);

    stack.deliver_all_mail().await;
    let captured = stack.mail.captured();
    assert_eq!(captured.len(), 2);
    for mail in &captured {
        for body in [mail.message.text.clone(), unescape(&mail.message.html)] {
            assert!(!body.contains(LINK_PASSWORD), "{body}");
            assert!(body.contains("/r/tax-2026"), "{body}");
            assert!(body.contains("Tax forms"), "{body}");
            assert!(body.contains("Ada Lovelace"), "{body}");
            assert!(body.contains("2026-10-01 12:00 UTC"), "{body}");
            assert!(body.contains("Ask the sender"), "{body}");
        }
    }
    let listed = stack.read(&invites, &alice).await.json();
    assert_eq!(listed[0]["lastSendState"], "sent");

    // Inside the cooldown a known address is skipped silently; a new one is mailed.
    let again = stack
        .api(
            Method::POST,
            &invites,
            &alice,
            Some(&json!({ "emails": ["ann@example.com", "cid@example.com"] })),
        )
        .await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.text());
    let list = again.json();
    assert_eq!(list.as_array().unwrap().len(), 3);
    assert_eq!(list[0]["sendCount"], 1);
    assert_eq!(list[2]["email"], "cid@example.com");
    assert_eq!(list[2]["lastSendState"], "pending");
    let cid = id_of(&list[2]);

    let resend = format!("{invites}/{ann}/resend");
    let cooling = stack.api(Method::POST, &resend, &alice, None).await;
    assert_code(&cooling, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED");
    assert_eq!(scope_of(&cooling), "link_mail.recipient_cooldown");
    assert!(cooling.retry_after().is_some());
    stack.clock.advance(Duration::from_secs(16 * 60));
    let resent = stack.api(Method::POST, &resend, &alice, None).await;
    assert_eq!(resent.status, StatusCode::OK, "{}", resent.text());
    assert_eq!(resent.json()["sendCount"], 2);
    assert_eq!(resent.json()["lastSendState"], "pending");

    // Another user's link answers like an unknown one.
    for (method, path, body) in [
        (Method::GET, invites.clone(), None),
        (
            Method::POST,
            invites.clone(),
            Some(json!({ "emails": ["x@example.com"] })),
        ),
        (Method::POST, resend.clone(), None),
        (Method::DELETE, format!("{invites}/{cid}"), None),
    ] {
        let fetched = stack.api(method.clone(), &path, &bob, body.as_ref()).await;
        assert_code(&fetched, StatusCode::NOT_FOUND, "REVERSE_SHARE_NOT_FOUND");
    }

    let removed = stack
        .api(Method::DELETE, &format!("{invites}/{cid}"), &alice, None)
        .await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    let gone = stack
        .api(Method::DELETE, &format!("{invites}/{cid}"), &alice, None)
        .await;
    assert_code(&gone, StatusCode::NOT_FOUND, "NOT_FOUND");
    assert_eq!(
        stack
            .read(&invites, &alice)
            .await
            .json()
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // 2 invited: 19 more would be 21.
    let many: Vec<String> = (0..19).map(|n| format!("w{n}@example.com")).collect();
    let full = stack
        .api(
            Method::POST,
            &invites,
            &alice,
            Some(&json!({ "emails": many })),
        )
        .await;
    assert_code(&full, StatusCode::UNPROCESSABLE_ENTITY, "VALIDATION_ERROR");
    let empty = stack
        .api(
            Method::POST,
            &invites,
            &alice,
            Some(&json!({ "emails": [] })),
        )
        .await;
    assert_code(&empty, StatusCode::UNPROCESSABLE_ENTITY, "VALIDATION_ERROR");

    stack.flush_audit().await;
    let rows = stack.audit_rows("REVERSE_SHARE_INVITES_CHANGED").await;
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|row| !row.2.contains('@')));

    // A link that takes no uploads is not mailed.
    let off = stack
        .api(
            Method::PATCH,
            &format!("{RECEIVE}/{id}"),
            &alice,
            Some(&json!({ "isActive": false })),
        )
        .await;
    assert_eq!(off.status, StatusCode::OK, "{}", off.text());
    let refused = stack
        .api(
            Method::POST,
            &invites,
            &alice,
            Some(&json!({ "emails": ["dan@example.com"] })),
        )
        .await;
    assert_code(&refused, StatusCode::GONE, "REVERSE_SHARE_INACTIVE");

    // Deleting the link removes its invitations.
    let deleted = stack
        .api(Method::DELETE, &format!("{RECEIVE}/{id}"), &alice, None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.text());
    assert_eq!(
        stack
            .scalar_i64("SELECT COUNT(*) FROM reverse_share_invites")
            .await,
        0
    );
}

#[tokio::test]
async fn it_link_mail_reverse_share_hourly_budget_counts_both_kinds() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    stack.enable_smtp().await;
    let alice = stack.member("alice", HOST_A).await;
    let created = stack
        .api(
            Method::POST,
            RECEIVE,
            &alice,
            Some(&json!({ "name": "Inbox" })),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text());
    let invites = format!("{RECEIVE}/{}/invites", id_of(&created.json()));

    stack.seed_link_mail(&alice, 49).await;
    let over = stack
        .api(
            Method::POST,
            &invites,
            &alice,
            Some(&json!({ "emails": ["a@example.com", "b@example.com"] })),
        )
        .await;
    assert_code(&over, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED");
    assert_eq!(scope_of(&over), "link_mail.user_hourly");
    assert!(over.retry_after().is_some());
    assert_eq!(stack.read(&invites, &alice).await.json(), json!([]));

    let one = stack
        .api(
            Method::POST,
            &invites,
            &alice,
            Some(&json!({ "emails": ["a@example.com"] })),
        )
        .await;
    assert_eq!(one.status, StatusCode::OK, "{}", one.text());
    assert_eq!(stack.link_mail_count(&alice).await, 50);
}

impl Stack {
    async fn queued_link_mail(&self, owner: &Member) -> i64 {
        self.scalar_i64(&format!(
            "SELECT COUNT(*) FROM email_outbox
              WHERE batch_key = 'link-mail:{}' AND state IN ('pending', 'sending')",
            owner.id
        ))
        .await
    }

    async fn receive_link(&self, owner: &Member, name: &str) -> String {
        let created = self
            .api(Method::POST, RECEIVE, owner, Some(&json!({ "name": name })))
            .await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.text());
        id_of(&created.json())
    }
}

#[tokio::test]
async fn it_link_mail_cooldown_spans_links_and_re_added_addresses() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    stack.enable_smtp().await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.seed_owned_file(alice.id, None, "plan.pdf", 1).await;
    let first = stack
        .share_with(
            &alice,
            &json!({ "fileIds": [file], "recipients": ["bob@example.com"] }),
        )
        .await
        .json();
    let first_id = id_of(&first);
    assert_eq!(stack.link_mail_count(&alice).await, 1);

    // Removing the address and adding it again does not mail it again.
    let removed = stack
        .api(
            Method::DELETE,
            &format!(
                "{SHARES}/{first_id}/recipients/{}",
                id_of(&first["recipients"][0])
            ),
            &alice,
            None,
        )
        .await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT, "{}", removed.text());
    let again = stack
        .api(
            Method::POST,
            &format!("{SHARES}/{first_id}/recipients"),
            &alice,
            Some(&json!({ "emails": ["Bob@Example.com"] })),
        )
        .await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.text());
    assert_eq!(
        again.json()["recipients"][0]["lastNotifyState"],
        Value::Null
    );
    assert_eq!(stack.link_mail_count(&alice).await, 1);

    // Neither does naming it on another share or on a receive link.
    let second = stack
        .share_with(
            &alice,
            &json!({ "fileIds": [file], "recipients": ["BOB@example.com"] }),
        )
        .await
        .json();
    assert_eq!(second["recipients"][0]["lastNotifyState"], Value::Null);
    let link = stack.receive_link(&alice, "Inbox").await;
    let invited = stack
        .api(
            Method::POST,
            &format!("{RECEIVE}/{link}/invites"),
            &alice,
            Some(&json!({ "emails": ["bob@example.com"] })),
        )
        .await;
    assert_eq!(invited.status, StatusCode::OK, "{}", invited.text());
    assert_eq!(stack.link_mail_count(&alice).await, 1);

    // An explicit resend names the cooldown that holds it back.
    let notify = format!(
        "{SHARES}/{}/recipients/{}/notify",
        id_of(&second),
        id_of(&second["recipients"][0])
    );
    let cooling = stack.api(Method::POST, &notify, &alice, None).await;
    assert_code(&cooling, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED");
    assert_eq!(scope_of(&cooling), "link_mail.recipient_cooldown");
    let resend_invite = stack
        .api(
            Method::POST,
            &format!(
                "{RECEIVE}/{link}/invites/{}/resend",
                id_of(&invited.json()[0])
            ),
            &alice,
            None,
        )
        .await;
    assert_code(
        &resend_invite,
        StatusCode::TOO_MANY_REQUESTS,
        "RATE_LIMITED",
    );
    assert_eq!(scope_of(&resend_invite), "link_mail.recipient_cooldown");

    // Another owner is not held back by alice's mails.
    let carol = stack.member("carol", HOST_B).await;
    let carol_file = stack.seed_owned_file(carol.id, None, "c.pdf", 2).await;
    let theirs = stack
        .share_with(
            &carol,
            &json!({ "fileIds": [carol_file], "recipients": ["bob@example.com"] }),
        )
        .await
        .json();
    assert_eq!(theirs["recipients"][0]["lastNotifyState"], "pending");

    stack.clock.advance(Duration::from_secs(16 * 60));
    let resent = stack.api(Method::POST, &notify, &alice, None).await;
    assert_eq!(resent.status, StatusCode::OK, "{}", resent.text());
    assert_eq!(resent.json()["lastNotifyState"], "pending");
    assert_eq!(stack.link_mail_count(&alice).await, 2);
}

#[tokio::test]
async fn it_link_mail_resend_and_removal_cancel_queued_mail() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    stack.enable_smtp().await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.seed_owned_file(alice.id, None, "plan.pdf", 1).await;
    let share = stack
        .share_with(
            &alice,
            &json!({ "fileIds": [file], "recipients": ["bob@example.com", "dan@example.com"] }),
        )
        .await
        .json();
    let id = id_of(&share);
    let bob = id_of(&share["recipients"][0]);
    assert_eq!(stack.queued_link_mail(&alice).await, 2);

    // A resend replaces the mail still waiting instead of adding a second.
    stack.clock.advance(Duration::from_secs(16 * 60));
    let resent = stack
        .api(
            Method::POST,
            &format!("{SHARES}/{id}/recipients/{bob}/notify"),
            &alice,
            None,
        )
        .await;
    assert_eq!(resent.status, StatusCode::OK, "{}", resent.text());
    assert_eq!(stack.link_mail_count(&alice).await, 3);
    assert_eq!(stack.queued_link_mail(&alice).await, 2);
    assert_eq!(
        stack
            .scalar_i64("SELECT COUNT(*) FROM email_outbox WHERE state = 'canceled'")
            .await,
        1
    );

    // Removing bob leaves no mail of his queued.
    let removed = stack
        .api(
            Method::DELETE,
            &format!("{SHARES}/{id}/recipients/{bob}"),
            &alice,
            None,
        )
        .await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT, "{}", removed.text());
    assert_eq!(
        stack
            .scalar_i64(
                "SELECT COUNT(*) FROM email_outbox
                  WHERE to_email = 'bob@example.com' AND state IN ('pending', 'sending')"
            )
            .await,
        0
    );

    // A receive link resend replaces its waiting mail too, and deleting
    // the link cancels what is left.
    let link = stack.receive_link(&alice, "Inbox").await;
    let invited = stack
        .api(
            Method::POST,
            &format!("{RECEIVE}/{link}/invites"),
            &alice,
            Some(&json!({ "emails": ["erin@example.com"] })),
        )
        .await;
    assert_eq!(invited.status, StatusCode::OK, "{}", invited.text());
    stack.clock.advance(Duration::from_secs(16 * 60));
    let resent = stack
        .api(
            Method::POST,
            &format!(
                "{RECEIVE}/{link}/invites/{}/resend",
                id_of(&invited.json()[0])
            ),
            &alice,
            None,
        )
        .await;
    assert_eq!(resent.status, StatusCode::OK, "{}", resent.text());
    assert_eq!(
        stack
            .scalar_i64(
                "SELECT COUNT(*) FROM email_outbox
                  WHERE to_email = 'erin@example.com' AND state IN ('pending', 'sending')"
            )
            .await,
        1
    );
    let deleted = stack
        .api(Method::DELETE, &format!("{RECEIVE}/{link}"), &alice, None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.text());
    let deleted = stack
        .api(Method::DELETE, &format!("{SHARES}/{id}"), &alice, None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.text());
    assert_eq!(stack.queued_link_mail(&alice).await, 0);
}

#[tokio::test]
async fn it_link_mail_missing_outbox_row_reads_as_sent() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    stack.enable_smtp().await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.seed_owned_file(alice.id, None, "plan.pdf", 1).await;
    let share = stack
        .share_with(
            &alice,
            &json!({ "fileIds": [file], "recipients": ["bob@example.com"] }),
        )
        .await
        .json();
    assert_eq!(share["recipients"][0]["lastNotifyState"], "pending");
    stack.execute("DELETE FROM email_outbox").await;
    let detail = stack
        .read(&format!("{SHARES}/{}", id_of(&share)), &alice)
        .await;
    assert_eq!(detail.status, StatusCode::OK, "{}", detail.text());
    assert_eq!(detail.json()["recipients"][0]["lastNotifyState"], "sent");
}

#[tokio::test]
async fn it_link_mail_switch_and_instance_hourly_cap() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    stack.enable_smtp().await;
    let alice = stack.member("alice", HOST_A).await;
    let bob = stack.member("bob", HOST_B).await;
    let file = stack.seed_owned_file(alice.id, None, "plan.pdf", 1).await;
    assert_eq!(stack.effective(&alice.creds).await["linkMailEnabled"], true);

    stack
        .setting_in("public_links", "link_mail_enabled", "boolean", "false")
        .await;
    assert_eq!(
        stack.effective(&alice.creds).await["linkMailEnabled"],
        false
    );
    let refused = stack
        .share_with(
            &alice,
            &json!({ "fileIds": [file], "recipients": ["carol@example.com"] }),
        )
        .await;
    assert_code(&refused, StatusCode::FORBIDDEN, "LINK_MAIL_DISABLED");
    assert_eq!(stack.scalar_i64("SELECT COUNT(*) FROM shares").await, 0);
    // Sharing, and storing addresses without mail, stay possible.
    let created = stack
        .share_with(&alice, &json!({ "fileIds": [file] }))
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text());
    let quiet = stack
        .api(
            Method::POST,
            &format!("{SHARES}/{}/recipients", id_of(&created.json())),
            &alice,
            Some(&json!({ "emails": ["carol@example.com"], "notify": false })),
        )
        .await;
    assert_eq!(quiet.status, StatusCode::OK, "{}", quiet.text());
    let share = quiet.json();
    let mailing = stack
        .api(
            Method::POST,
            &format!("{SHARES}/{}/recipients", id_of(&share)),
            &alice,
            Some(&json!({ "emails": ["dave@example.com"] })),
        )
        .await;
    assert_code(&mailing, StatusCode::FORBIDDEN, "LINK_MAIL_DISABLED");
    let notify = stack
        .api(
            Method::POST,
            &format!(
                "{SHARES}/{}/recipients/{}/notify",
                id_of(&share),
                id_of(&share["recipients"][0])
            ),
            &alice,
            None,
        )
        .await;
    assert_code(&notify, StatusCode::FORBIDDEN, "LINK_MAIL_DISABLED");
    let link = stack.receive_link(&alice, "Inbox").await;
    let invite = stack
        .api(
            Method::POST,
            &format!("{RECEIVE}/{link}/invites"),
            &alice,
            Some(&json!({ "emails": ["dan@example.com"] })),
        )
        .await;
    assert_code(&invite, StatusCode::FORBIDDEN, "LINK_MAIL_DISABLED");
    assert_eq!(
        stack.scalar_i64("SELECT COUNT(*) FROM email_outbox").await,
        0
    );

    // On again, with room for three link mails an hour on the instance.
    stack
        .setting_in("public_links", "link_mail_enabled", "boolean", "true")
        .await;
    stack
        .setting_in(
            "public_links",
            "link_mail_instance_hourly_limit",
            "integer",
            "3",
        )
        .await;
    stack.seed_link_mail(&bob, 2).await;
    let over = stack
        .api(
            Method::POST,
            &format!("{RECEIVE}/{link}/invites"),
            &alice,
            Some(&json!({ "emails": ["dan@example.com", "erin@example.com"] })),
        )
        .await;
    assert_code(&over, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED");
    assert_eq!(scope_of(&over), "link_mail.instance_hourly");
    assert!(over.retry_after().is_some());
    let one = stack
        .api(
            Method::POST,
            &format!("{RECEIVE}/{link}/invites"),
            &alice,
            Some(&json!({ "emails": ["dan@example.com"] })),
        )
        .await;
    assert_eq!(one.status, StatusCode::OK, "{}", one.text());
}

#[tokio::test]
async fn it_link_mail_deactivation_cancels_queued_mail() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    stack.enable_smtp().await;
    let alice = stack.member("alice", HOST_A).await;
    let bob = stack.member("bob", HOST_B).await;
    let file = stack.seed_owned_file(alice.id, None, "plan.pdf", 1).await;
    let bob_file = stack.seed_owned_file(bob.id, None, "b.pdf", 2).await;
    for (owner, file) in [(&alice, &file), (&bob, &bob_file)] {
        let created = stack
            .share_with(
                owner,
                &json!({ "fileIds": [file], "recipients": ["x@example.com", "y@example.com"] }),
            )
            .await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.text());
    }
    assert_eq!(stack.queued_link_mail(&alice).await, 2);

    let admin = stack.member("root2", 90).await;
    stack
        .execute(&format!(
            "UPDATE users SET role = 'admin' WHERE id = '{}'",
            admin.id
        ))
        .await;
    let actor = crate::features::auth::sessions::AuthenticatedPrincipal {
        user_id: admin.id,
        username: "root2".to_owned(),
        session_id: crate::domain::id::Id::generate(&stack.clock),
        role: Role::Admin,
        restriction: crate::features::auth::sessions::SessionRestriction::None,
        last_auth_at: Timestamp::try_from(stack.clock.now()).unwrap(),
        recent_auth: true,
        auth_method: crate::features::auth::sessions::AuthMethod::Password,
    };
    stack
        .admin_users
        .deactivate(
            &actor,
            alice.id,
            &crate::features::audit::model::ClientMetadata::none(),
        )
        .await
        .unwrap();
    assert_eq!(stack.queued_link_mail(&alice).await, 0);
    assert_eq!(stack.queued_link_mail(&bob).await, 2);
}
