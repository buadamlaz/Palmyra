use super::deletion_tests::World;
use super::files::FILES;
use super::folders::{Member, FOLDERS, HOST_A, HOST_B, SEEDED_AT};
use super::profile::assert_code;
use super::*;
use crate::app::router::RateLimitClass;

const OVERVIEW: &str = "/api/v1/profile/overview";
const RECENT: &str = "/api/v1/files/recent";
const SHARES: &str = "/api/v1/shares";
const RECEIVE_LINKS: &str = "/api/v1/reverse-shares";

// START is 2026-09-25T12:00:00.000Z; the windows reach 7 days either way.
const WEEK_AGO: &str = "2026-09-18T12:00:00.000Z";
const JUST_OUTSIDE_WEEK_AGO: &str = "2026-09-18T11:59:59.999Z";
const IN_A_DAY: &str = "2026-09-26T12:00:00.000Z";
const IN_A_WEEK: &str = "2026-10-02T12:00:00.000Z";
const JUST_AFTER_A_WEEK: &str = "2026-10-02T12:00:00.001Z";
const YESTERDAY: &str = "2026-09-24T12:00:00.000Z";

fn sql_text(value: Option<&str>) -> String {
    value.map_or_else(|| "NULL".to_owned(), |value| format!("'{value}'"))
}

fn sql_int(value: Option<i64>) -> String {
    value.map_or_else(|| "NULL".to_owned(), |value| value.to_string())
}

#[derive(Default)]
struct ShareSeed {
    expires_at: Option<&'static str>,
    max_views: Option<i64>,
    max_downloads: Option<i64>,
    views: i64,
    downloads: i64,
    inactive: bool,
    suspended: bool,
}

#[derive(Default)]
struct LinkSeed {
    expires_at: Option<&'static str>,
    inactive: bool,
    suspended: Option<&'static str>,
}

impl Stack {
    async fn seed_share(&self, owner: UserId, n: u32, seed: ShareSeed) {
        let (suspended_at, reason) = if seed.suspended {
            (format!("'{SEEDED_AT}'"), "'admin_action'".to_owned())
        } else {
            ("NULL".to_owned(), "NULL".to_owned())
        };
        self.execute(&format!(
            "INSERT INTO shares (id, owner_id, public_id, alias, expires_at, max_views, max_downloads,
                                 view_count, download_count, is_active, suspended_at, suspended_reason,
                                 created_at, updated_at)
             VALUES ('{}', '{owner}', 'overviewshare{n:06}', 'overview-share-{n}', {}, {}, {}, {}, {}, {},
                     {suspended_at}, {reason}, '{SEEDED_AT}', '{SEEDED_AT}')",
            self.fresh_id(),
            sql_text(seed.expires_at),
            sql_int(seed.max_views),
            sql_int(seed.max_downloads),
            seed.views,
            seed.downloads,
            i32::from(!seed.inactive),
        ))
        .await;
    }

    async fn seed_link(&self, owner: UserId, n: u32, seed: LinkSeed) -> String {
        let id = self.fresh_id();
        let (suspended_at, reason) = match seed.suspended {
            Some(reason) => (format!("'{SEEDED_AT}'"), format!("'{reason}'")),
            None => ("NULL".to_owned(), "NULL".to_owned()),
        };
        self.execute(&format!(
            "INSERT INTO reverse_shares (id, owner_id, public_id, alias, is_active, suspended_at,
                                         suspended_reason, expires_at, created_at, updated_at)
             VALUES ('{id}', '{owner}', 'overviewlink{n:06}', 'overview-link-{n}', {}, {suspended_at},
                     {reason}, {}, '{SEEDED_AT}', '{SEEDED_AT}')",
            i32::from(!seed.inactive),
            sql_text(seed.expires_at),
        ))
        .await;
        id
    }

    async fn seed_received(
        &self,
        owner: UserId,
        link: &str,
        n: u32,
        received_at: &str,
        object_state: &str,
    ) {
        let tombstoned_at = if object_state == "active" {
            "NULL".to_owned()
        } else {
            format!("'{SEEDED_AT}'")
        };
        let refcount = i32::from(object_state == "active");
        self.execute(&format!(
            "INSERT INTO storage_objects (id, object_key, provider, size_bytes, state, refcount, created_at, updated_at,
                                          finalized_at, tombstoned_at)
             VALUES ('received-object-{n}', 'objects/ee/ee/{n:032x}', 'local', 1, '{object_state}', {refcount},
                     '{SEEDED_AT}', '{SEEDED_AT}', '{SEEDED_AT}', {tombstoned_at});
             INSERT INTO received_files (id, owner_id, reverse_share_id, storage_object_id, name, name_normalized,
                                         size_bytes, received_at, updated_at)
             VALUES ('{}', '{owner}', '{link}', 'received-object-{n}', 'upload-{n}.txt', 'upload-{n}.txt', 1,
                     '{received_at}', '{received_at}')",
            self.fresh_id(),
        ))
        .await;
    }

    async fn overview(&self, member: &Member) -> Value {
        let fetched = self.read(OVERVIEW, member).await;
        assert_eq!(fetched.status, StatusCode::OK, "{}", fetched.text());
        fetched.json()
    }

    async fn active_states(&self, path: &str, member: &Member) -> u64 {
        let page = self.read(&format!("{path}?limit=200"), member).await;
        assert_eq!(page.status, StatusCode::OK, "{}", page.text());
        let page = page.json();
        assert!(page["nextCursor"].is_null());
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["state"] == "active")
            .count() as u64
    }
}

fn zero_overview() -> Value {
    json!({
        "fileCount": 0,
        "filesAddedLast7Days": 0,
        "folderCount": 0,
        "activeShares": 0,
        "sharesExpiringSoon": 0,
        "shareDownloads": 0,
        "shareViews": 0,
        "activeReceiveLinks": 0,
        "receivedFiles": 0,
        "receivedLast7Days": 0,
    })
}

#[tokio::test]
async fn it_profile_overview_counts_only_the_callers_live_data() {
    let world = World::start().await;
    let stack = &world.stack;
    let alice = stack.member("alice", HOST_A).await;
    let bob = stack.member("bob", HOST_B).await;
    let carol = stack.member("carol", HOST_A).await;

    assert_eq!(stack.overview(&alice).await, zero_overview());

    // My Files: three live files, two of them inside the 7-day window (the
    // boundary is inclusive), two live folders, and one file deleted outright.
    let docs = stack.make(&alice, "Docs", None).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let sub = stack.make(&alice, "Sub", Some(&docs)).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    stack
        .put_file_at(alice.id, None, "now.txt", 1, SEEDED_AT, SEEDED_AT)
        .await;
    stack
        .put_file_at(alice.id, Some(&docs), "edge.txt", 1, WEEK_AGO, WEEK_AGO)
        .await;
    stack
        .put_file_at(
            alice.id,
            Some(&sub),
            "old.txt",
            1,
            JUST_OUTSIDE_WEEK_AGO,
            JUST_OUTSIDE_WEEK_AGO,
        )
        .await;
    let gone = world.blob(alice.id, None, "gone.txt", b"bytes").await;
    let deleted = world.delete(&alice, &format!("{FILES}/{}", gone.id)).await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.text());

    // A folder being deleted hides itself, its subfolders and their files.
    let doomed = world.folder(&alice, "Doomed", None).await;
    let inner = world.folder(&alice, "Inner", Some(&doomed)).await;
    world.blob(alice.id, Some(&doomed), "a.txt", b"a").await;
    world.blob(alice.id, Some(&inner), "b.txt", b"b").await;
    let claimed = world.delete(&alice, &format!("{FOLDERS}/{doomed}")).await;
    assert!(claimed.status.is_success(), "{}", claimed.text());
    assert_eq!(
        stack
            .scalar_i64("SELECT COUNT(*) FROM folders WHERE deleting = 1")
            .await,
        1,
        "the deletion must still be pending for this test"
    );

    // Shares in every state.
    let shares = [
        ShareSeed {
            views: 3,
            downloads: 2,
            ..ShareSeed::default()
        },
        ShareSeed {
            expires_at: Some(IN_A_WEEK),
            ..ShareSeed::default()
        },
        ShareSeed {
            expires_at: Some(JUST_AFTER_A_WEEK),
            ..ShareSeed::default()
        },
        ShareSeed {
            expires_at: Some(IN_A_DAY),
            max_downloads: Some(5),
            downloads: 4,
            ..ShareSeed::default()
        },
        ShareSeed {
            expires_at: Some(SEEDED_AT),
            views: 5,
            ..ShareSeed::default()
        },
        ShareSeed {
            expires_at: Some(YESTERDAY),
            ..ShareSeed::default()
        },
        ShareSeed {
            inactive: true,
            expires_at: Some(IN_A_DAY),
            downloads: 4,
            ..ShareSeed::default()
        },
        ShareSeed {
            max_views: Some(2),
            views: 2,
            ..ShareSeed::default()
        },
        ShareSeed {
            max_downloads: Some(1),
            downloads: 1,
            expires_at: Some(IN_A_DAY),
            ..ShareSeed::default()
        },
        ShareSeed {
            suspended: true,
            expires_at: Some(IN_A_DAY),
            downloads: 1,
            ..ShareSeed::default()
        },
    ];
    for (n, seed) in (1..).zip(shares) {
        stack.seed_share(alice.id, n, seed).await;
    }

    // Receive links in every state, with what they received.
    let open = stack.seed_link(alice.id, 1, LinkSeed::default()).await;
    let dated = stack
        .seed_link(
            alice.id,
            2,
            LinkSeed {
                expires_at: Some(IN_A_DAY),
                ..LinkSeed::default()
            },
        )
        .await;
    let lapsed = stack
        .seed_link(
            alice.id,
            3,
            LinkSeed {
                expires_at: Some(SEEDED_AT),
                ..LinkSeed::default()
            },
        )
        .await;
    stack
        .seed_link(
            alice.id,
            4,
            LinkSeed {
                inactive: true,
                ..LinkSeed::default()
            },
        )
        .await;
    let deleting = stack
        .seed_link(
            alice.id,
            5,
            LinkSeed {
                suspended: Some("deleting"),
                ..LinkSeed::default()
            },
        )
        .await;
    stack
        .seed_received(alice.id, &open, 1, SEEDED_AT, "active")
        .await;
    stack
        .seed_received(alice.id, &dated, 2, WEEK_AGO, "active")
        .await;
    stack
        .seed_received(alice.id, &lapsed, 3, JUST_OUTSIDE_WEEK_AGO, "active")
        .await;
    stack
        .seed_received(alice.id, &open, 4, SEEDED_AT, "tombstoned")
        .await;
    stack
        .seed_received(alice.id, &deleting, 5, SEEDED_AT, "active")
        .await;

    // Bob's data is never counted for Alice.
    let bobs = stack.make(&bob, "Bob", None).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    stack
        .put_file_at(bob.id, Some(&bobs), "bob.txt", 1, SEEDED_AT, SEEDED_AT)
        .await;
    stack
        .seed_share(
            bob.id,
            90,
            ShareSeed {
                views: 100,
                downloads: 100,
                expires_at: Some(IN_A_DAY),
                ..ShareSeed::default()
            },
        )
        .await;
    let bob_link = stack.seed_link(bob.id, 90, LinkSeed::default()).await;
    stack
        .seed_received(bob.id, &bob_link, 90, SEEDED_AT, "active")
        .await;

    let overview = stack.overview(&alice).await;
    assert_eq!(
        overview,
        json!({
            "fileCount": 3,
            "filesAddedLast7Days": 2,
            "folderCount": 2,
            "activeShares": 4,
            "sharesExpiringSoon": 2,
            "shareDownloads": 12,
            "shareViews": 10,
            "activeReceiveLinks": 2,
            "receivedFiles": 3,
            "receivedLast7Days": 2,
        })
    );
    assert_eq!(
        overview["activeShares"],
        stack.active_states(SHARES, &alice).await,
        "the overview and the share list agree on what is active"
    );
    assert_eq!(
        overview["activeReceiveLinks"],
        stack.active_states(RECEIVE_LINKS, &alice).await,
        "the overview and the receive-link list agree on what is active"
    );

    assert_eq!(
        stack.overview(&bob).await,
        json!({
            "fileCount": 1,
            "filesAddedLast7Days": 1,
            "folderCount": 1,
            "activeShares": 1,
            "sharesExpiringSoon": 1,
            "shareDownloads": 100,
            "shareViews": 100,
            "activeReceiveLinks": 1,
            "receivedFiles": 1,
            "receivedLast7Days": 1,
        })
    );
    assert_eq!(stack.overview(&carol).await, zero_overview());

    let anonymous = stack.get(OVERVIEW, None, HOST_A).await;
    assert_code(&anonymous, StatusCode::UNAUTHORIZED, "AUTH_REQUIRED");
    world.stack.stop().await;
}

#[tokio::test]
async fn it_profile_overview_expiry_window_moves_with_the_clock() {
    let root = TempDir::new().unwrap();
    let clock = TestClock::new(START);
    let stack = Stack::start(root.path(), &clock).await;
    let alice = stack.member("alice", HOST_A).await;
    stack
        .seed_share(
            alice.id,
            1,
            ShareSeed {
                expires_at: Some(JUST_AFTER_A_WEEK),
                ..ShareSeed::default()
            },
        )
        .await;
    let before = stack.overview(&alice).await;
    assert_eq!(before["activeShares"], 1);
    assert_eq!(before["sharesExpiringSoon"], 0);

    clock.advance(Duration::from_millis(1));
    let after = stack.overview(&alice).await;
    assert_eq!(after["activeShares"], 1);
    assert_eq!(after["sharesExpiringSoon"], 1, "now exactly 7 days away");
    stack.stop().await;
}

fn names(list: &Value) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|item| item["name"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn it_recent_files_are_newest_first_with_paths_and_bounded() {
    let world = World::start().await;
    let stack = &world.stack;
    let alice = stack.member("alice", HOST_A).await;
    let bob = stack.member("bob", HOST_B).await;

    assert_eq!(stack.read(RECENT, &alice).await.json(), json!([]));

    let docs = stack.make(&alice, "Docs", None).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let sub = stack.make(&alice, "Sub", Some(&docs)).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    for (folder, name, created) in [
        (None, "r1.txt", "2026-09-01T08:00:00.000Z"),
        (Some(&docs), "r2.txt", "2026-09-02T08:00:00.000Z"),
        (Some(&sub), "r3.txt", "2026-09-03T08:00:00.000Z"),
        (None, "r4.txt", "2026-09-04T08:00:00.000Z"),
        (Some(&docs), "r5.txt", "2026-09-05T08:00:00.000Z"),
        (Some(&sub), "r6.txt", "2026-09-06T08:00:00.000Z"),
    ] {
        stack
            .put_file_at(
                alice.id,
                folder.map(String::as_str),
                name,
                1,
                created,
                created,
            )
            .await;
    }
    let tie_a = stack
        .put_file_at(
            alice.id,
            None,
            "tie-a.txt",
            1,
            "2026-09-07T08:00:00.000Z",
            "2026-09-07T08:00:00.000Z",
        )
        .await;
    let tie_b = stack
        .put_file_at(
            alice.id,
            None,
            "tie-b.txt",
            1,
            "2026-09-07T08:00:00.000Z",
            "2026-09-07T08:00:00.000Z",
        )
        .await;
    let (first_tie, second_tie) = if tie_a > tie_b {
        ("tie-a.txt", "tie-b.txt")
    } else {
        ("tie-b.txt", "tie-a.txt")
    };

    // Newer than everything, but hidden: inside a folder being deleted, or
    // another user's.
    let doomed = world.folder(&alice, "Doomed", None).await;
    world
        .blob(alice.id, Some(&doomed), "doomed.txt", b"x")
        .await;
    stack
        .execute(&format!(
            "UPDATE files SET created_at = '2026-09-24T00:00:00.000Z' WHERE folder_id = '{doomed}'"
        ))
        .await;
    let claimed = world.delete(&alice, &format!("{FOLDERS}/{doomed}")).await;
    assert!(claimed.status.is_success(), "{}", claimed.text());
    stack
        .put_file_at(
            bob.id,
            None,
            "bob.txt",
            1,
            "2026-09-24T00:00:00.000Z",
            "2026-09-24T00:00:00.000Z",
        )
        .await;

    let default = stack.read(RECENT, &alice).await;
    assert_eq!(default.status, StatusCode::OK, "{}", default.text());
    let default = default.json();
    assert_eq!(
        names(&default),
        [first_tie, second_tie, "r6.txt", "r5.txt", "r4.txt"]
    );

    let everything = stack
        .read(&format!("{RECENT}?limit=20"), &alice)
        .await
        .json();
    assert_eq!(
        names(&everything),
        [first_tie, second_tie, "r6.txt", "r5.txt", "r4.txt", "r3.txt", "r2.txt", "r1.txt"]
    );
    let one = stack
        .read(&format!("{RECENT}?limit=1"), &alice)
        .await
        .json();
    assert_eq!(names(&one), [first_tie]);

    let by_name = |name: &str| {
        everything
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["name"] == name)
            .unwrap()
            .clone()
    };
    let deep = by_name("r6.txt");
    assert_eq!(
        deep["path"],
        json!([{ "id": docs, "name": "Docs" }, { "id": sub, "name": "Sub" }])
    );
    assert_eq!(deep["folderId"], sub.as_str());
    assert_eq!(deep["kind"], "file");
    assert_eq!(deep["createdAt"], "2026-09-06T08:00:00.000Z");
    let mut keys: Vec<&str> = deep
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "contentType",
            "createdAt",
            "description",
            "folderId",
            "id",
            "kind",
            "name",
            "path",
            "sizeBytes",
            "updatedAt"
        ]
    );
    assert_eq!(
        by_name("r5.txt")["path"],
        json!([{ "id": docs, "name": "Docs" }])
    );
    assert_eq!(by_name("r4.txt")["path"], json!([]));
    assert_eq!(by_name("r4.txt")["folderId"], Value::Null);

    let bobs = stack.read(RECENT, &bob).await.json();
    assert_eq!(names(&bobs), ["bob.txt"]);

    for limit in [
        "0",
        "21",
        "",
        "abc",
        "-1",
        "+5",
        "5.0",
        "256",
        "99999999999",
    ] {
        let rejected = stack.read(&format!("{RECENT}?limit={limit}"), &alice).await;
        assert_code(
            &rejected,
            StatusCode::UNPROCESSABLE_ENTITY,
            "VALIDATION_ERROR",
        );
        assert_eq!(
            rejected.json()["error"]["details"]["fields"],
            json!(["limit"]),
            "{limit}"
        );
    }
    let repeated = stack
        .read(&format!("{RECENT}?limit=1&limit=2"), &alice)
        .await;
    assert_code(
        &repeated,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    );

    let anonymous = stack.get(RECENT, None, HOST_A).await;
    assert_code(&anonymous, StatusCode::UNAUTHORIZED, "AUTH_REQUIRED");
    world.stack.stop().await;
}

#[tokio::test]
async fn it_recent_route_is_not_swallowed_by_the_file_id_route() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let alice = stack.member("alice", HOST_A).await;
    let id = stack
        .put_file_at(alice.id, None, "recent", 1, SEEDED_AT, SEEDED_AT)
        .await;

    let recent = stack.read(RECENT, &alice).await;
    assert_eq!(recent.status, StatusCode::OK, "{}", recent.text());
    assert!(recent.json().is_array());
    assert_eq!(names(&recent.json()), ["recent"]);

    let detail = stack.read(&format!("{FILES}/{id}"), &alice).await;
    assert_eq!(detail.status, StatusCode::OK, "{}", detail.text());
    assert_eq!(detail.json()["name"], "recent");

    for method in [Method::PATCH, Method::DELETE] {
        let other = stack
            .api(
                method.clone(),
                RECENT,
                &alice,
                Some(&json!({ "name": "x" })),
            )
            .await;
        assert_eq!(
            other.status,
            StatusCode::METHOD_NOT_ALLOWED,
            "{method}: {}",
            other.text()
        );
    }
    stack.stop().await;
}

#[test]
fn unit_dashboard_routes_are_declared_with_their_classes() {
    let assembled = application_routes().build().unwrap();
    for path in [OVERVIEW, RECENT] {
        let entries: Vec<_> = assembled
            .inventory
            .entries()
            .iter()
            .filter(|entry| entry.path() == path)
            .collect();
        assert_eq!(entries.len(), 1, "{path}");
        assert_eq!(entries[0].method(), Method::GET, "{path}");
        assert_eq!(
            entries[0].policy().auth(),
            AuthClass::Authenticated,
            "{path}"
        );
        assert_eq!(
            entries[0].policy().rate_limit(),
            RateLimitClass::Read,
            "{path}"
        );
    }
}

#[tokio::test]
async fn it_dashboard_statements_are_driven_by_owner_indexes() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    for (label, sql, binds) in [
        ("overview", crate::features::users::overview::OVERVIEW, 4),
        ("recent", crate::features::files::RECENT, 2),
    ] {
        let mut query = sqlx::query(sqlx::AssertSqlSafe(format!("EXPLAIN QUERY PLAN {sql}")));
        for _ in 0..binds {
            query = query.bind(SEEDED_AT);
        }
        let rows = query
            .fetch_all(stack.pools.reader().executor())
            .await
            .unwrap();
        let details: Vec<String> = rows
            .iter()
            .map(|row| sqlx::Row::get::<String, _>(row, "detail"))
            .collect();
        for detail in &details {
            let table = detail
                .strip_prefix("SCAN ")
                .map(|rest| rest.split(' ').next().unwrap_or_default());
            assert!(
                !matches!(table, Some("f" | "d" | "s" | "rs" | "r" | "o")),
                "{label} scans a table: {details:#?}"
            );
        }
        assert!(
            details
                .iter()
                .any(|detail| detail.starts_with("SEARCH f USING INDEX ix_files_owner_")),
            "{label}: {details:#?}"
        );
    }
    stack.stop().await;
}
