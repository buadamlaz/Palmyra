use std::sync::Arc;

use crate::config::{PublicBaseUrl, PublicBaseUrlSource};
use crate::domain::clock::Clock;
use crate::domain::locale::LocaleCode;
use crate::domain::role::Role;
use crate::domain::secret::Secret;
use crate::domain::time::Timestamp;
use crate::features::audit::actions;
use crate::features::audit::model::{
    Actor, AuditEvent, ClientMetadata, Outcome, Target, TargetType,
};
use crate::features::audit::repo as audit_repo;
use crate::features::auth::sessions::{AuthMethod, MintedSession, SessionClient, SessionService};
use crate::features::settings::address::display;
use crate::features::settings::groups::network::PUBLIC_URL_KEY;
use crate::features::settings::service::SettingValueInput;
use crate::features::settings::SettingsService;
use crate::features::users::model::{NewUser, QuotaOverride, User};
use crate::features::users::repo as users;
use crate::features::users::service::AccountPasswordPolicy;
use crate::infra::crypto::password::hash_password;
use crate::infra::db::{DbPools, WriteTx};

use super::code::SetupCode;
use super::error::SetupError;
use super::model::{SetupInput, DEFAULT_APP_DESCRIPTION};
use super::repo;

pub const SETUP_TRANSACTION: &str = "setup.complete";

#[derive(Clone)]
pub struct SetupService {
    pools: DbPools,
    clock: Arc<dyn Clock>,
    settings: SettingsService,
    sessions: SessionService,
    /// `PALMYRA_BASE_URL`, when set: it fixes the public address, so setup
    /// neither asks for nor stores one.
    locked_public_url: Option<String>,
    /// The code setup asks for while it is open; `None` asks for none.
    setup_code: Option<SetupCode>,
}

pub struct CompletedSetup {
    pub user: User,
    pub session: MintedSession,
}

struct PreparedAdmin {
    user: NewUser,
    app_name: String,
    locale: LocaleCode,
    public_url: Option<String>,
}

impl SetupService {
    pub fn new(
        pools: DbPools,
        clock: Arc<dyn Clock>,
        settings: SettingsService,
        sessions: SessionService,
    ) -> Self {
        Self {
            pools,
            clock,
            settings,
            sessions,
            locked_public_url: None,
            setup_code: None,
        }
    }

    /// Records the operator's base URL when `PALMYRA_BASE_URL` set it.
    #[must_use]
    pub fn with_operator_base_url(mut self, base_url: &PublicBaseUrl) -> Self {
        self.locked_public_url =
            (base_url.source() == PublicBaseUrlSource::Configured).then(|| display(base_url.url()));
        self
    }

    /// Makes setup ask for `code`.
    #[must_use]
    pub fn with_setup_code(mut self, code: Option<SetupCode>) -> Self {
        self.setup_code = code;
        self
    }

    pub const fn setup_code_required(&self) -> bool {
        self.setup_code.is_some()
    }

    pub fn locked_public_url(&self) -> Option<&str> {
        self.locked_public_url.as_deref()
    }

    pub const fn sessions(&self) -> &SessionService {
        &self.sessions
    }

    pub async fn complete(
        &self,
        input: SetupInput,
        client: SessionClient,
        audit_client: ClientMetadata,
    ) -> Result<CompletedSetup, SetupError> {
        let current = self.settings.current();
        if current.setup_completed() {
            return Err(SetupError::AlreadyCompleted);
        }
        if let Some(code) = &self.setup_code {
            let typed = input.setup_code.as_ref().map(Secret::expose_secret);
            if !typed.is_some_and(|typed| code.matches(typed)) {
                tracing::warn!(
                    "first-run setup refused: the setup code is missing or wrong (it is in the server log)"
                );
                return Err(SetupError::CodeInvalid);
            }
        }
        AccountPasswordPolicy::from_settings(&current).check(input.password.expose_secret())?;
        drop(current);

        let password_hash = hash_off_runtime(input.password).await?;
        let credentials = self.sessions.prepare_credentials()?;
        let prepared = PreparedAdmin {
            user: NewUser {
                email: input.email,
                username: input.username,
                first_name: input.first_name,
                last_name: input.last_name,
                password_hash: Some(password_hash),
                must_change_password: false,
                role: Role::Admin,
                is_active: true,
                quota: QuotaOverride::Inherit,
                created_by: None,
            },
            app_name: input.app_name,
            locale: input.locale,
            // Under PALMYRA_BASE_URL a public URL sent anyway is not stored.
            public_url: input
                .public_url
                .filter(|_| self.locked_public_url.is_none()),
        };

        let completed = self
            .pools
            .write_tx(self.clock.as_ref(), SETUP_TRANSACTION, async |tx| {
                if repo::setup_completed(tx).await? {
                    return Err(SetupError::AlreadyCompleted);
                }
                let user = self.persist(tx, &prepared, &audit_client).await?;
                let session = self
                    .sessions
                    .mint_in_tx(
                        tx,
                        client.session(user.id, AuthMethod::Password),
                        &credentials,
                    )
                    .await?;
                Ok(CompletedSetup { user, session })
            })
            .await?;

        if let Err(error) = self.settings.reload().await {
            tracing::error!(
                kind = error.kind(),
                "settings snapshot could not be refreshed after setup committed"
            );
        }
        Ok(completed)
    }

    async fn persist(
        &self,
        tx: &mut WriteTx<'_>,
        prepared: &PreparedAdmin,
        audit_client: &ClientMetadata,
    ) -> Result<User, SetupError> {
        let clock = self.clock.as_ref();
        let user = users::insert(tx, clock, &prepared.user).await?;
        // The first administrator follows the instance language chosen here.
        users::insert_preferences(tx, clock, user.id, prepared.locale, true).await?;

        let admin_id = user.id.to_string();
        let updated_by = Some(admin_id.as_str());
        for (key, value) in [
            ("app_name", SettingValueInput::String(&prepared.app_name)),
            (
                "app_description",
                SettingValueInput::String(DEFAULT_APP_DESCRIPTION),
            ),
            (
                "default_locale",
                SettingValueInput::String(prepared.locale.as_str()),
            ),
            ("setup_completed", SettingValueInput::Boolean(true)),
        ] {
            self.settings
                .write_setting(tx, key, value, updated_by)
                .await?;
        }

        let event = AuditEvent::new(
            actions::setup_completed(),
            Actor::user(&admin_id, &user.username),
            Outcome::Success,
            Timestamp::try_from(clock.now())?,
        )
        .with_target(
            Target::new(TargetType::User)
                .id(&admin_id)
                .label(&user.username),
        )
        .with_client(audit_client.clone());
        audit_repo::insert(tx, clock, &event).await?;

        if let Some(public_url) = prepared.public_url.as_deref() {
            self.settings
                .write_setting(
                    tx,
                    PUBLIC_URL_KEY,
                    SettingValueInput::String(public_url),
                    updated_by,
                )
                .await?;
            let event = AuditEvent::new(
                actions::public_url_changed(None, Some(public_url)),
                Actor::user(&admin_id, &user.username),
                Outcome::Success,
                Timestamp::try_from(clock.now())?,
            )
            .with_target(
                Target::new(TargetType::Setting)
                    .id(PUBLIC_URL_KEY)
                    .label("publicUrl"),
            )
            .with_client(audit_client.clone());
            audit_repo::insert(tx, clock, &event).await?;
        }
        Ok(user)
    }
}

async fn hash_off_runtime(password: Secret<String>) -> Result<Secret<String>, SetupError> {
    tokio::task::spawn_blocking(move || hash_password(password.expose_secret().as_bytes()))
        .await
        .map_err(|_| SetupError::HashingTask)?
        .map_err(SetupError::from)
}
