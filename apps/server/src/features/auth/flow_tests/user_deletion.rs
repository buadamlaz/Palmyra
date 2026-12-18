//! Deleting a user: the account closes at once, what it stored follows, and
//! everybody else's data stays.

use super::folders::HOST_A;
use super::*;
use crate::domain::clock::Clock;
use crate::features::audit::model::ClientMetadata;
use crate::features::auth::sessions::{AuthMethod, AuthenticatedPrincipal, SessionRestriction};
use crate::features::quota::service::QuotaService;
use crate::features::shares::expiry;
use crate::features::users::admin_service::AdminUserError;
use crate::features::users::deletion::{self, UserDeletionBlocker, UserDeletionReport};

const HOST_B: u8 = 61;

impl Stack {
    async fn deleting_admin(&self) -> AuthenticatedPrincipal {
        let hash = password_hash();
        let id = self
            .user(UserSpec::local("root", "root@example.test", &hash))
            .await;
        self.execute(&format!(
            "UPDATE users SET role = 'admin' WHERE id = '{id}'"
        ))
        .await;
        AuthenticatedPrincipal {
            user_id: id,
            username: "root".to_owned(),
            session_id: crate::domain::id::Id::generate(&self.clock),
            role: Role::Admin,
            restriction: SessionRestriction::None,
            last_auth_at: Timestamp::try_from(self.clock.now()).unwrap(),
            recent_auth: true,
            auth_method: AuthMethod::Password,
        }
    }

    async fn user_deletion_pass(&self) -> UserDeletionReport {
        let quota = QuotaService::new(self.settings.handle(), Arc::new(self.clock.clone()));
        deletion::run_pass(&self.pools, &self.clock, &quota)
            .await
            .unwrap()
    }

    async fn owned_rows(&self, table: &str, owner: UserId) -> i64 {
        self.scalar_i64(&format!(
            "SELECT COUNT(*) FROM {table} WHERE owner_id = '{owner}'"
        ))
        .await
    }
}

#[tokio::test]
async fn it_deleting_a_user_removes_everything_of_theirs_and_nothing_else() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let admin = stack.deleting_admin().await;
    let alice = stack.member("alice", HOST_A).await;
    let bob = stack.member("bob", HOST_B).await;

    let outer = stack.seed_folder(alice.id, None, "Outer", 0).await;
    let inner = stack.seed_folder(alice.id, Some(&outer), "Inner", 1).await;
    let top = stack.stored_file(alice.id, None, "top.txt", 1).await;
    stack
        .stored_file(alice.id, Some(&inner), "deep.txt", 2)
        .await;
    stack.make_share(&alice, &json!({ "fileIds": [top] })).await;
    let kept = stack.stored_file(bob.id, None, "bob.txt", 3).await;
    stack.make_share(&bob, &json!({ "fileIds": [kept] })).await;
    let now = Timestamp::try_from(stack.clock.now()).unwrap();
    // The account came from an invitation, which names it.
    stack
        .execute(&format!(
            "INSERT INTO invites (id, token_hash, email, email_normalized, role, state, created_by,
                 created_at, expires_at, accepted_at, accepted_user_id)
             VALUES ('01900000-0000-7000-8000-00000000000a', '{}', 'alice@example.test',
                 'alice@example.test', 'user', 'accepted', '{}', '{now}', '{now}', '{now}', '{}')",
            "a".repeat(64),
            admin.user_id,
            alice.id
        ))
        .await;

    let impact = stack
        .admin_users
        .deletion_impact(&admin, alice.id)
        .await
        .unwrap();
    assert_eq!(impact.blocker, None);
    assert_eq!((impact.files, impact.folders), (2, 2));
    assert_eq!((impact.shares, impact.active_shares), (1, 1));

    stack
        .admin_users
        .delete(&admin, alice.id, &ClientMetadata::default())
        .await
        .unwrap();

    // Closed at once: no share, no session, the name and address are free.
    assert_eq!(stack.owned_rows("shares", alice.id).await, 0);
    let live = format!(
        "SELECT COUNT(*) FROM sessions WHERE user_id = '{}' AND state = 'active'",
        alice.id
    );
    assert_eq!(stack.scalar_i64(&live).await, 0);
    let named = "SELECT COUNT(*) FROM users
        WHERE username_normalized = 'alice' OR email_normalized = 'alice@example.test'";
    assert_eq!(stack.scalar_i64(named).await, 0);
    assert!(matches!(
        stack.admin_users.deletion_impact(&admin, alice.id).await,
        Err(AdminUserError::NotFound)
    ));
    assert!(matches!(
        stack
            .admin_users
            .activate(&admin, alice.id, &ClientMetadata::default())
            .await,
        Err(AdminUserError::NotFound)
    ));
    let queued = format!(
        "SELECT COUNT(*) FROM jobs WHERE dedup_key = 'user-del:{}'",
        alice.id
    );
    assert_eq!(stack.scalar_i64(&queued).await, 1);

    let report = stack.user_deletion_pass().await;
    assert_eq!((report.files, report.folders), (2, 2));
    assert_eq!((report.users_removed, report.errors), (1, 0));
    let row = format!("SELECT COUNT(*) FROM users WHERE id = '{}'", alice.id);
    assert_eq!(stack.scalar_i64(&row).await, 0);
    assert_eq!(
        stack
            .scalar_i64("SELECT COUNT(*) FROM file_deletion_queue WHERE reason = 'user_deleted'")
            .await,
        2
    );

    assert_eq!(stack.owned_rows("files", bob.id).await, 1);
    assert_eq!(stack.owned_rows("shares", bob.id).await, 1);
    assert_eq!(
        stack
            .scalar_i64(
                "SELECT COUNT(*) FROM audit_events
                  WHERE action = 'USER_DELETED' AND target_label = 'alice' AND actor_label = 'root'"
            )
            .await,
        1
    );
    assert_eq!(stack.user_deletion_pass().await.users_removed, 0);
}

#[tokio::test]
async fn it_the_row_of_a_deleted_user_waits_for_their_transfer_history() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let admin = stack.deleting_admin().await;
    let alice = stack.member("alice", HOST_A).await;
    let now = Timestamp::try_from(stack.clock.now()).unwrap();
    stack
        .execute(&format!(
            "INSERT INTO transfer_sessions (id, context, user_id, provider, state, created_at,
                 updated_at, expires_at)
             VALUES ('01900000-0000-7000-8000-00000000000b', 'my_files', '{}', 'local', 'created',
                 '{now}', '{now}', '2099-01-01T00:00:00.000Z')",
            alice.id
        ))
        .await;
    stack
        .admin_users
        .delete(&admin, alice.id, &ClientMetadata::default())
        .await
        .unwrap();

    let report = stack.user_deletion_pass().await;
    assert_eq!((report.users_removed, report.errors), (0, 0));
    let canceled = "SELECT COUNT(*) FROM transfer_sessions WHERE state = 'canceled'";
    assert_eq!(stack.scalar_i64(canceled).await, 1);

    stack.execute("DELETE FROM transfer_sessions").await;
    assert_eq!(stack.user_deletion_pass().await.users_removed, 1);
}

#[tokio::test]
async fn it_an_admin_cannot_delete_their_own_account() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let admin = stack.deleting_admin().await;
    let impact = stack
        .admin_users
        .deletion_impact(&admin, admin.user_id)
        .await
        .unwrap();
    assert_eq!(impact.blocker, Some(UserDeletionBlocker::OwnAccount));
    assert!(matches!(
        stack
            .admin_users
            .delete(&admin, admin.user_id, &ClientMetadata::default())
            .await,
        Err(AdminUserError::OwnAccount)
    ));
}

#[tokio::test]
async fn it_expired_shares_of_a_deactivated_user_keep_their_files() {
    let root = TempDir::new().unwrap();
    let stack = Stack::start(root.path(), &TestClock::new(START)).await;
    let admin = stack.deleting_admin().await;
    let alice = stack.member("alice", HOST_A).await;
    let file = stack.stored_file(alice.id, None, "a.txt", 1).await;
    let expires = (START + Duration::from_secs(24 * 60 * 60))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    stack
        .make_share(
            &alice,
            &json!({ "fileIds": [file], "expiresAt": expires, "deleteFilesOnExpiry": true }),
        )
        .await;
    let client = ClientMetadata::default();
    stack
        .admin_users
        .deactivate(&admin, alice.id, &client)
        .await
        .unwrap();
    stack.clock.advance(Duration::from_secs(2 * 24 * 60 * 60));
    let pass = || expiry::run_pass(&stack.pools, &stack.clock, &stack.audit);
    assert_eq!(pass().await.unwrap().shares, 0);
    assert_eq!(stack.owned_rows("files", alice.id).await, 1);

    stack
        .admin_users
        .activate(&admin, alice.id, &client)
        .await
        .unwrap();
    assert_eq!(pass().await.unwrap().shares, 1);
    assert_eq!(stack.owned_rows("files", alice.id).await, 0);
}
