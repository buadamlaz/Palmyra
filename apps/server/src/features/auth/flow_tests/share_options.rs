//! The owner's per-share options: download notification mail, deleting the
//! shared files once the share expires, and the link card of the share page.

use super::folders::HOST_A;
use super::*;
use crate::features::public_shares::LinkCards;
use crate::features::seo::PageHeads;
use crate::features::shares::expiry;
use crate::infra::http::shell::{PagePath, Robots, ShellPage};

const SHARES: &str = "/api/v1/shares";
const PUBLIC: &str = "/api/v1/public/shares";
const VISITOR: u8 = 40;
const OTHER_VISITOR: u8 = 41;
const NOTIFY: &str = "share_owner_download_notify";

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap().to_owned()
}

impl Stack {
    async fn option_visit(&self, path: &str, cookie: Option<&str>, host: u8) -> Fetched {
        let mut builder = Request::builder()
            .method(Method::GET)
            .uri(path)
            .header(ORIGIN, BASE_URL);
        if let Some(cookie) = cookie {
            builder = builder.header(COOKIE, cookie);
        }
        self.send(with_peer(builder.body(Body::empty()).unwrap(), host))
            .await
    }

    async fn visitor_grant(&self, alias: &str, host: u8) -> String {
        let request = Request::builder()
            .method(Method::POST)
            .uri(format!("{PUBLIC}/{alias}/authorize"))
            .header(ORIGIN, BASE_URL)
            .body(Body::empty())
            .unwrap();
        let fetched = self.send(with_peer(request, host)).await;
        assert_eq!(fetched.status, StatusCode::NO_CONTENT, "{}", fetched.text());
        fetched.set_cookies()[0]
            .split(';')
            .next()
            .unwrap()
            .to_owned()
    }

    async fn download(&self, alias: &str, file: &str, cookie: &str, host: u8) {
        let fetched = self
            .option_visit(
                &format!("{PUBLIC}/{alias}/files/{file}/content"),
                Some(cookie),
                host,
            )
            .await;
        assert_eq!(fetched.status, StatusCode::OK, "{}", fetched.text());
    }

    async fn notify_mails(&self) -> i64 {
        self.scalar_i64(&format!(
            "SELECT COUNT(*) FROM email_outbox WHERE kind = '{NOTIFY}'"
        ))
        .await
    }

    fn link_cards(&self) -> LinkCards {
        LinkCards::new(
            self.pools.clone(),
            Arc::new(self.clock.clone()),
            self.settings.handle(),
            self.address.clone(),
        )
    }

    async fn page(&self, path: PagePath) -> ShellPage {
        PageHeads::source(
            self.settings.handle(),
            self.address.clone(),
            self.link_cards(),
        )
        .0
        .page(&path)
        .await
    }

    async fn expiry_pass(&self) -> expiry::ExpiryReport {
        expiry::run_pass(&self.pools, &self.clock, &self.audit)
            .await
            .unwrap()
    }
}

fn in_a_day() -> String {
    (START + Duration::from_secs(24 * 60 * 60))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap()
}

#[tokio::test]
async fn it_share_options_default_off_and_round_trip() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.stored_file(alice.id, None, "a.txt", 1).await;

    let plain = stack
        .make_share(&alice, &json!({ "fileIds": [file] }))
        .await;
    assert_eq!(plain["notifyOnDownload"], false);
    assert_eq!(plain["deleteFilesOnExpiry"], false);

    // Deleting on expiry needs an expiry.
    let refused = stack
        .api(
            Method::POST,
            SHARES,
            &alice,
            Some(&json!({ "fileIds": [file], "deleteFilesOnExpiry": true })),
        )
        .await;
    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.text()
    );

    let share = stack
        .make_share(
            &alice,
            &json!({
                "fileIds": [file],
                "expiresAt": in_a_day(),
                "notifyOnDownload": true,
                "deleteFilesOnExpiry": true,
            }),
        )
        .await;
    assert_eq!(share["notifyOnDownload"], true);
    assert_eq!(share["deleteFilesOnExpiry"], true);
    let id = text(&share, "id");

    // Clearing the expiry turns deleting off with it.
    let cleared = stack
        .api(
            Method::PATCH,
            &format!("{SHARES}/{id}"),
            &alice,
            Some(&json!({ "expiresAt": null })),
        )
        .await;
    assert_eq!(cleared.status, StatusCode::OK, "{}", cleared.text());
    assert_eq!(cleared.json()["deleteFilesOnExpiry"], false);
    assert_eq!(cleared.json()["notifyOnDownload"], true);

    let refused = stack
        .api(
            Method::PATCH,
            &format!("{SHARES}/{id}"),
            &alice,
            Some(&json!({ "deleteFilesOnExpiry": true })),
        )
        .await;
    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.text()
    );

    let off = stack
        .api(
            Method::PATCH,
            &format!("{SHARES}/{id}"),
            &alice,
            Some(&json!({ "notifyOnDownload": false })),
        )
        .await;
    assert_eq!(off.status, StatusCode::OK, "{}", off.text());
    assert_eq!(off.json()["notifyOnDownload"], false);
}

#[tokio::test]
async fn it_share_download_notification_is_batched() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let first = stack.stored_file(alice.id, None, "one.txt", 1).await;
    let second = stack.stored_file(alice.id, None, "two.txt", 2).await;
    let quiet = stack
        .make_share(&alice, &json!({ "fileIds": [first] }))
        .await;
    let share = stack
        .make_share(
            &alice,
            &json!({ "fileIds": [first, second], "notifyOnDownload": true, "maxDownloads": 10 }),
        )
        .await;
    let alias = text(&share, "alias");

    // A share without the option mails nobody.
    let quiet_alias = text(&quiet, "alias");
    let cookie = stack.visitor_grant(&quiet_alias, VISITOR).await;
    stack.download(&quiet_alias, &first, &cookie, VISITOR).await;
    assert_eq!(stack.notify_mails().await, 0);

    let cookie = stack.visitor_grant(&alias, VISITOR).await;
    stack.download(&alias, &first, &cookie, VISITOR).await;
    assert_eq!(stack.notify_mails().await, 1);
    let mail: (String, String) = sqlx::query_as(
        "SELECT to_email, params_json FROM email_outbox WHERE kind = 'share_owner_download_notify'",
    )
    .fetch_one(stack.pools.reader().executor())
    .await
    .unwrap();
    assert!(mail.0.contains("alice@example.test"), "{}", mail.0);
    assert!(mail.1.contains("one.txt"), "{}", mail.1);
    assert!(mail.1.contains("1 / 10"), "{}", mail.1);

    // Within ten minutes another download is held for the next mail.
    stack.download(&alias, &second, &cookie, VISITOR).await;
    assert_eq!(stack.notify_mails().await, 1);

    stack.clock.advance(Duration::from_secs(11 * 60));
    let other = stack.visitor_grant(&alias, OTHER_VISITOR).await;
    stack.download(&alias, &first, &other, OTHER_VISITOR).await;
    assert_eq!(stack.notify_mails().await, 2);
}

#[tokio::test]
async fn it_share_expiry_deletes_files_not_offered_elsewhere() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let gone = stack.stored_file(alice.id, None, "gone.txt", 1).await;
    let kept = stack.stored_file(alice.id, None, "kept.txt", 2).await;
    let folder = stack.seed_folder(alice.id, None, "Album", 0).await;
    stack
        .stored_file(alice.id, Some(&folder), "in.txt", 3)
        .await;
    let untouched = stack.stored_file(alice.id, None, "other.txt", 4).await;

    let share = stack
        .make_share(
            &alice,
            &json!({
                "fileIds": [gone, kept],
                "folderIds": [folder],
                "expiresAt": in_a_day(),
                "deleteFilesOnExpiry": true,
            }),
        )
        .await;
    let id = text(&share, "id");
    // `kept.txt` is also offered by a share that does not expire.
    stack
        .make_share(&alice, &json!({ "fileIds": [kept] }))
        .await;

    // Nothing happens before the expiry.
    assert_eq!(stack.expiry_pass().await.shares, 0);
    assert_eq!(stack.scalar_i64("SELECT COUNT(*) FROM files").await, 4);

    stack
        .clock
        .set(START + Duration::from_secs(24 * 60 * 60 + 1));
    let report = stack.expiry_pass().await;
    assert_eq!(report.shares, 1);
    assert_eq!(report.files, 1);
    assert_eq!(report.folders, 1);
    assert_eq!(
        stack
            .scalar_i64(&format!("SELECT COUNT(*) FROM files WHERE id = '{gone}'"))
            .await,
        0
    );
    for file in [&kept, &untouched] {
        assert_eq!(
            stack
                .scalar_i64(&format!("SELECT COUNT(*) FROM files WHERE id = '{file}'"))
                .await,
            1
        );
    }
    assert_eq!(
        stack
            .scalar_i64(&format!(
                "SELECT deleting FROM folders WHERE id = '{folder}'"
            ))
            .await,
        1
    );
    assert_eq!(
        stack
            .scalar_i64(&format!(
                "SELECT COUNT(*) FROM audit_events
                  WHERE action = 'SHARE_EXPIRED_FILES_DELETED' AND target_id = '{id}'"
            ))
            .await,
        1
    );
    // The share stays, expired; a second pass finds nothing to do.
    assert!(stack.share_column(&id, "id").await.is_some());
    assert_eq!(stack.expiry_pass().await.shares, 0);
}

#[tokio::test]
async fn it_share_link_card_says_only_what_the_page_would() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let first = stack.stored_file(alice.id, None, "one.txt", 1).await;
    let second = stack.stored_file(alice.id, None, "two.txt", 2).await;
    let cards = stack.link_cards();

    let open = stack
        .make_share(
            &alice,
            &json!({ "name": "Holiday", "fileIds": [first, second], "expiresAt": in_a_day() }),
        )
        .await;
    let alias = text(&open, "alias");
    let card = cards.share_card(&alias).await.unwrap();
    assert_eq!(card.title, "Holiday");
    assert!(
        card.description.contains("Files: 2"),
        "{}",
        card.description
    );
    assert!(
        card.description.contains("Size: 84 B"),
        "{}",
        card.description
    );
    assert!(
        card.description.contains("Expires: "),
        "{}",
        card.description
    );
    assert!(
        !card.description.contains("Shared by"),
        "{}",
        card.description
    );
    assert_eq!(card.url, format!("{BASE_URL}/s/{alias}"));
    // Looking at the card is not a visit.
    assert_eq!(
        stack
            .share_column(&text(&open, "id"), "view_count")
            .await
            .as_deref(),
        Some("0")
    );

    let single = stack
        .make_share(&alice, &json!({ "fileIds": [first], "showOwner": true }))
        .await;
    let card = cards.share_card(&text(&single, "alias")).await.unwrap();
    assert_eq!(card.title, "one.txt");
    assert!(
        card.description.contains("Shared by Ada Lovelace"),
        "{}",
        card.description
    );

    let protected = stack
        .make_share(
            &alice,
            &json!({ "name": "Secret", "fileIds": [first], "password": "pass-word-123" }),
        )
        .await;
    let card = cards.share_card(&text(&protected, "alias")).await.unwrap();
    assert_eq!(card.title, "Password-protected share");
    assert!(!card.description.contains("Secret"));

    // An expired, paused or unknown link keeps the default tags.
    stack
        .clock
        .set(START + Duration::from_secs(24 * 60 * 60 + 1));
    assert!(cards.share_card(&alias).await.is_none());
    let paused = text(&single, "id");
    let fetched = stack
        .api(
            Method::PATCH,
            &format!("{SHARES}/{paused}"),
            &alice,
            Some(&json!({ "isActive": false })),
        )
        .await;
    assert_eq!(fetched.status, StatusCode::OK, "{}", fetched.text());
    assert!(cards.share_card(&text(&single, "alias")).await.is_none());
    assert!(cards.share_card("no-such-link").await.is_none());
}

#[tokio::test]
async fn it_page_heads_follow_the_seo_settings() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let (admin, _) = stack.settings_admin().await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.stored_file(alice.id, None, "one.txt", 1).await;
    let open = stack
        .make_share(&alice, &json!({ "name": "Holiday", "fileIds": [file] }))
        .await;
    let protected = stack
        .make_share(
            &alice,
            &json!({ "name": "Secret", "fileIds": [file], "password": "pass-word-123" }),
        )
        .await;
    let open = PagePath::Share(text(&open, "alias"));
    let protected = PagePath::Share(text(&protected, "alias"));
    let unknown = PagePath::Share("no-such-link".to_owned());
    let listed = Robots {
        index: true,
        follow: true,
    };

    // Until setup is done there is nothing to list.
    assert_eq!(stack.page(PagePath::Home).await.robots, Robots::CLOSED);
    stack.complete_setup().await;

    // As installed: the home page is open to search engines, shares are not.
    let home = stack.page(PagePath::Home).await;
    assert_eq!(home.robots, listed);
    assert_eq!(home.title, "Palmyra");
    assert_eq!(home.url, Some(format!("{BASE_URL}/")));
    let cover = Some(format!("{BASE_URL}/api/v1/public/branding/cover"));
    assert_eq!(home.image, cover);
    let share = stack.page(open.clone()).await;
    assert_eq!(share.robots, Robots::CLOSED);
    assert_eq!(share.title, "Palmyra");
    assert_eq!(share.card_title, "Holiday");
    assert_eq!(share.image, cover);

    stack
        .patch_ok(
            "seo",
            &admin,
            &json!({
                "title": "Nova Files",
                "description": "Our files",
                "homeFollow": false,
                "shareIndex": true,
                "shareFollow": true,
                "verificationCode": "AbC-12",
                "analyticsId": "G-AB12CD34EF",
            }),
        )
        .await;
    let home = stack.page(PagePath::Home).await;
    assert_eq!(home.robots.as_str(), "index, nofollow");
    assert_eq!(home.title, "Nova Files");
    assert_eq!(home.description, "Our files");
    assert_eq!(home.verification.as_deref(), Some("AbC-12"));
    assert_eq!(home.analytics.as_deref(), Some("G-AB12CD34EF"));
    let share = stack.page(open).await;
    assert_eq!(share.robots, listed);
    assert_eq!(share.title, "Holiday · Palmyra");
    assert_eq!(share.verification, None);
    assert_eq!(share.analytics, None);

    // Never listed, whatever the settings say.
    for path in [protected, unknown, PagePath::Other] {
        let page = stack.page(path.clone()).await;
        assert_eq!(page.robots, Robots::CLOSED, "{path:?}");
        assert_eq!(page.title, "Nova Files", "{path:?}");
        assert_eq!(page.analytics, None, "{path:?}");
    }
    stack
        .patch_ok("general", &admin, &json!({ "showHomePage": false }))
        .await;
    let home = stack.page(PagePath::Home).await;
    assert_eq!(home.robots, Robots::CLOSED);
    assert_eq!(home.analytics, None);
}
