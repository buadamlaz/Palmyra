use axum::extract::{Extension, Request, State};
use axum::response::{IntoResponse, Response};
use http::header::{CACHE_CONTROL, CONTENT_TYPE};
use http::{HeaderValue, StatusCode};
use serde::Serialize;
use utoipa::ToSchema;
use utoipa_axum::routes;

use super::admin::{AdminSettings, AdminSettingsError, AdminSettingsService};
use super::groups::captcha::{CaptchaPatch, CaptchaSettings};
use super::groups::general::{GeneralPatch, GeneralSettings};
use super::groups::network::{NetworkPatch, NetworkSettings};
use super::groups::public_links::{PublicLinkPatch, PublicLinkSettings};
use super::groups::quotas::{QuotaPatch, QuotaSettings};
use super::groups::security::{SecurityPatch, SecuritySettings};
use super::groups::seo::{SeoPatch, SeoSettings};
use super::groups::smtp::{SmtpPatch, SmtpSettings};
use super::groups::SettingsGroup;
use super::smtp_test::{self, SmtpTestError, SmtpTestRequest, SmtpTestResult, SmtpTestService};
use crate::app::auth_class::AuthClass;
use crate::app::router::{RateLimitClass, RoutePolicy, Routes, Transport};
use crate::app::state::AppState;
use crate::domain::error_code::ErrorCode;
use crate::features::auth::sessions::routes::client_metadata;
use crate::features::auth::sessions::AuthenticatedPrincipal;
use crate::features::captcha::{CaptchaCheck, CaptchaService, CheckFailure};
use crate::infra::http::error::{ApiError, ApiErrorBody, JSON_CONTENT_TYPE};
use crate::infra::http::extractors::Admin;
use crate::infra::http::json;
use crate::infra::http::request_id::{tag_error, RequestId};
use crate::storage::provider::CapacityReport;

pub const READ_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::Admin,
    RateLimitClass::Read,
    Transport::ControlPlane,
);

pub const WRITE_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::Admin,
    RateLimitClass::AdminWrite,
    Transport::ControlPlane,
);

pub const SECURITY_WRITE_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::AdminRecentAuth,
    RateLimitClass::AdminWrite,
    Transport::ControlPlane,
);

pub const SMTP_TEST_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::Admin,
    RateLimitClass::EmailTest,
    Transport::ControlPlane,
);

const NO_STORE: HeaderValue = HeaderValue::from_static("no-store");

pub fn routes() -> Routes<AppState> {
    Routes::new()
        .route(READ_ROUTE, routes!(get_all_settings))
        .route(READ_ROUTE, routes!(get_general))
        .route(WRITE_ROUTE, routes!(patch_general))
        .route(READ_ROUTE, routes!(get_security))
        .route(SECURITY_WRITE_ROUTE, routes!(patch_security))
        .route(READ_ROUTE, routes!(get_quotas))
        .route(WRITE_ROUTE, routes!(patch_quotas))
        .route(READ_ROUTE, routes!(get_public_links))
        .route(WRITE_ROUTE, routes!(patch_public_links))
        .route(READ_ROUTE, routes!(get_smtp))
        .route(SECURITY_WRITE_ROUTE, routes!(patch_smtp))
        .route(READ_ROUTE, routes!(get_network))
        .route(SECURITY_WRITE_ROUTE, routes!(patch_network))
        .route(READ_ROUTE, routes!(get_seo))
        .route(WRITE_ROUTE, routes!(patch_seo))
        .route(READ_ROUTE, routes!(get_captcha))
        .route(SECURITY_WRITE_ROUTE, routes!(patch_captcha))
        .route(SECURITY_WRITE_ROUTE, routes!(check_captcha))
        .route(SMTP_TEST_ROUTE, routes!(post_smtp_test))
        .route(READ_ROUTE, routes!(get_storage))
}

/// How full the storage behind the instance is, for administrators only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StorageCapacity {
    /// `local` or `s3`.
    pub provider: String,
    /// The size of the filesystem holding the local storage root; `null` for S3,
    /// whose buckets have no fixed size, or when the filesystem did not answer.
    #[schema(required = true, minimum = 0, maximum = 9_007_199_254_740_991_u64)]
    pub total_bytes: Option<u64>,
    /// Bytes in use on that filesystem, by Palmyra and everything else on it.
    #[schema(required = true, minimum = 0, maximum = 9_007_199_254_740_991_u64)]
    pub used_bytes: Option<u64>,
    /// Bytes still free to an unprivileged process.
    #[schema(required = true, minimum = 0, maximum = 9_007_199_254_740_991_u64)]
    pub available_bytes: Option<u64>,
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/storage",
    tag = "admin-settings",
    responses(
        (status = 200, description = "The capacity of the storage behind the instance, read from the filesystem on every request. Regular users never see it: their own usage and quota are on `/api/v1/profile/usage`.", body = StorageCapacity),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn get_storage(
    State(state): State<AppState>,
    Admin(_admin): Admin,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let storage = state.storage().clone();
    let Ok(descriptor) = tokio::task::spawn_blocking(move || storage.describe()).await else {
        return tag_error(ApiError::internal(), request_id.as_ref()).into_response();
    };
    let capacity = match descriptor.local.map(|local| local.capacity) {
        Some(CapacityReport::Available(capacity)) => Some(capacity),
        _ => None,
    };
    let body = StorageCapacity {
        provider: descriptor.provider.as_str().to_owned(),
        total_bytes: capacity.map(|c| c.total_bytes),
        used_bytes: capacity.map(|c| c.total_bytes.saturating_sub(c.available_bytes)),
        available_bytes: capacity.map(|c| c.available_bytes),
    };
    json_ok(&body, request_id.as_ref())
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/settings",
    tag = "admin-settings",
    responses(
        (status = 200, description = "Every settings group available at this release, keyed by group name. Secrets are never returned.", body = AdminSettings),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn get_all_settings(
    Extension(service): Extension<AdminSettingsService>,
    Admin(_admin): Admin,
    request: Request,
) -> Response {
    json_ok(&service.all(), RequestId::of(&request).as_ref())
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/settings/general",
    tag = "admin-settings",
    responses(
        (status = 200, description = "The current `general` group. `hideVersion` is the inverse of the stored version-visibility flag.", body = GeneralSettings),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn get_general(
    Extension(service): Extension<AdminSettingsService>,
    Admin(_admin): Admin,
    request: Request,
) -> Response {
    json_ok(&service.general(), RequestId::of(&request).as_ref())
}

#[utoipa::path(
    patch,
    path = "/api/v1/admin/settings/general",
    tag = "admin-settings",
    request_body(
        content = GeneralPatch,
        content_type = "application/json",
        description = "Any subset of the `general` members. An absent member is left unchanged and no member of this group is nullable, so an explicit `null` is rejected. Every member is validated before anything is written; the changed members are then written and audited in one transaction and take effect on the next request. A member equal to its current value is not written and not audited."
    ),
    responses(
        (status = 200, description = "The group after the change.", body = GeneralSettings),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required, or the CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`SETTING_UNKNOWN` for a member the group does not define, `SETTING_VALUE_INVALID` (`details.key`) for a wrong type, `null` or an invalid value, or `VALIDATION_ERROR` when the body is not an object. Nothing is written.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn patch_general(
    Extension(service): Extension<AdminSettingsService>,
    Admin(admin): Admin,
    request: Request,
) -> Response {
    patch_group(
        &service,
        SettingsGroup::General,
        &admin,
        request,
        |service| json_value(&service.general()),
    )
    .await
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/settings/security",
    tag = "admin-settings",
    responses(
        (status = 200, description = "The current `security` group.", body = SecuritySettings),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn get_security(
    Extension(service): Extension<AdminSettingsService>,
    Admin(_admin): Admin,
    request: Request,
) -> Response {
    json_ok(&service.security(), RequestId::of(&request).as_ref())
}

#[utoipa::path(
    patch,
    path = "/api/v1/admin/settings/security",
    tag = "admin-settings",
    request_body(
        content = SecurityPatch,
        content_type = "application/json",
        description = "Any subset of the `security` members. An absent member is left unchanged and no member of this group is nullable, so an explicit `null` is rejected. Every member is validated before anything is written; the changed members are then written in one transaction, each audited as `SECURITY_POLICY_CHANGED` (`twoFactorRequired` as `MANDATORY_2FA_POLICY_CHANGED`), and take effect on the next request. A member equal to its current value is not written and not audited. `passwordLoginEnabled` is not a member of this group: it is written only by `PUT /api/v1/admin/auth/password-login`, and naming it here is `SETTING_UNKNOWN`. While password login is disabled, setting `authProvidersEnabled` to `false` is refused."
    ),
    responses(
        (status = 200, description = "The group after the change.", body = SecuritySettings),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role or recent authentication (`AUTH_RECENT_AUTH_REQUIRED`) required, or the CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 409, description = "`PASSWORD_LOGIN_DISABLE_UNSAFE` (`details.blockers[]`) when `authProvidersEnabled: false` is requested while password login is disabled. Nothing is written.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`SETTING_UNKNOWN` for a member the group does not define, `SETTING_BELOW_FLOOR` (`details.key`, `details.floor`) below the platform floor, `SETTING_VALUE_INVALID` (`details.key`, and `details.max` above a documented range or the 32-bit integer limit) for a wrong type, `null` or an out-of-range value, or `VALIDATION_ERROR` when the body is not an object. Nothing is written.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn patch_security(
    Extension(service): Extension<AdminSettingsService>,
    Admin(admin): Admin,
    request: Request,
) -> Response {
    patch_group(
        &service,
        SettingsGroup::Security,
        &admin,
        request,
        |service| json_value(&service.security()),
    )
    .await
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/settings/quotas",
    tag = "admin-settings",
    responses(
        (status = 200, description = "The current `quotas` group; `null` is Unlimited.", body = QuotaSettings),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn get_quotas(
    Extension(service): Extension<AdminSettingsService>,
    Admin(_admin): Admin,
    request: Request,
) -> Response {
    json_ok(&service.quotas(), RequestId::of(&request).as_ref())
}

#[utoipa::path(
    patch,
    path = "/api/v1/admin/settings/quotas",
    tag = "admin-settings",
    request_body(
        content = QuotaPatch,
        content_type = "application/json",
        description = "Any subset of the `quotas` members. An absent member is left unchanged; an explicit `null` stores Unlimited. Administrators have no quota bypass. Every member is validated before anything is written; the changed members are then written and audited in one transaction and take effect on the next request. A member equal to its current value is not written and not audited."
    ),
    responses(
        (status = 200, description = "The group after the change.", body = QuotaSettings),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required, or the CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`SETTING_UNKNOWN` for a member the group does not define, `SETTING_BELOW_FLOOR` (`details.key`, `details.floor`) for a negative count, `SETTING_VALUE_INVALID` (`details.key`, and `details.max` above the safe JSON integer limit) for a wrong type or value, or `VALIDATION_ERROR` when the body is not an object. Nothing is written.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn patch_quotas(
    Extension(service): Extension<AdminSettingsService>,
    Admin(admin): Admin,
    request: Request,
) -> Response {
    patch_group(
        &service,
        SettingsGroup::Quotas,
        &admin,
        request,
        |service| json_value(&service.quotas()),
    )
    .await
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/settings/public-links",
    tag = "admin-settings",
    responses(
        (status = 200, description = "The current `public-links` group; `null` means no maximum.", body = PublicLinkSettings),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn get_public_links(
    Extension(service): Extension<AdminSettingsService>,
    Admin(_admin): Admin,
    request: Request,
) -> Response {
    json_ok(&service.public_links(), RequestId::of(&request).as_ref())
}

#[utoipa::path(
    patch,
    path = "/api/v1/admin/settings/public-links",
    tag = "admin-settings",
    request_body(
        content = PublicLinkPatch,
        content_type = "application/json",
        description = "The `public-links` members. An absent member is left unchanged; an explicit `null` removes the maximum of a nullable member (`linkMailEnabled` and `linkMailInstanceHourlyLimit` are not nullable). `linkMailEnabled: false` makes share-recipient mails and receive-link invites answer `LINK_MAIL_DISABLED`. Validated before anything is written; a changed member is written and audited in one transaction and takes effect on the next request. A member equal to its current value is not written and not audited."
    ),
    responses(
        (status = 200, description = "The group after the change.", body = PublicLinkSettings),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required, or the CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`SETTING_UNKNOWN` for a member the group does not define, `SETTING_BELOW_FLOOR` (`details.key`, `details.floor`) below one day, `SETTING_VALUE_INVALID` (`details.key`, and `details.max` above the 32-bit integer limit) for a wrong type or value, or `VALIDATION_ERROR` when the body is not an object. Nothing is written.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn patch_public_links(
    Extension(service): Extension<AdminSettingsService>,
    Admin(admin): Admin,
    request: Request,
) -> Response {
    patch_group(
        &service,
        SettingsGroup::PublicLinks,
        &admin,
        request,
        |service| json_value(&service.public_links()),
    )
    .await
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/settings/smtp",
    tag = "admin-settings",
    responses(
        (status = 200, description = "The current `smtp` group. The password is write-only: only `passwordConfigured` is returned.", body = SmtpSettings),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn get_smtp(
    Extension(service): Extension<AdminSettingsService>,
    Admin(_admin): Admin,
    request: Request,
) -> Response {
    json_ok(&service.smtp(), RequestId::of(&request).as_ref())
}

#[utoipa::path(
    patch,
    path = "/api/v1/admin/settings/smtp",
    tag = "admin-settings",
    request_body(
        content = SmtpPatch,
        content_type = "application/json",
        description = "Any subset of the `smtp` members. An absent member is left unchanged; an explicit `null` clears `host`, `username`, `fromName`, `fromEmail` and the write-only `password`. A `password` string replaces the stored secret, which is sealed at rest and never returned. A configuration may be saved incomplete while `enabled` is false; the result of a patch that leaves `enabled` true must have a host, a valid `fromEmail` and, unless `noAuth` is true, a username and a password. Every member is validated before anything is written; the changed members are then written and audited as `SMTP_SETTINGS_CHANGED` (the password and username as presence transitions only) in one transaction and take effect on the next request. A member equal to its current value is not written and not audited."
    ),
    responses(
        (status = 200, description = "The group after the change.", body = SmtpSettings),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role or recent authentication (`AUTH_RECENT_AUTH_REQUIRED`) required, or the CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`SETTING_UNKNOWN` for a member the group does not define, `SETTING_VALUE_INVALID` (`details.key`) for a wrong type, an invalid value, or a member that the enabled configuration requires (`details.requiredWhenEnabled`), or `VALIDATION_ERROR` when the body is not an object. Nothing is written.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn patch_smtp(
    Extension(service): Extension<AdminSettingsService>,
    Admin(admin): Admin,
    request: Request,
) -> Response {
    patch_group(&service, SettingsGroup::Smtp, &admin, request, |service| {
        json_value(&service.smtp())
    })
    .await
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/settings/smtp/test",
    tag = "admin-settings",
    request_body(
        content = SmtpTestRequest,
        content_type = "application/json",
        description = "Sends one test message inline, with a hard 20-second total deadline, and reports each transport stage that ran. It is the single synchronous e-mail send in Palmyra: it never uses the outbox. Without `useUnsavedSettings` the saved configuration is tested, whether or not it is enabled. With it, only the supplied values are used: they are not persisted, not audited and never combined with the saved password."
    ),
    responses(
        (status = 200, description = "The message was accepted by the SMTP server.", body = SmtpTestResult),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required, or the CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR` for an invalid recipient or unsaved value, or for a saved configuration that lacks the host, sender or credentials a send needs.", body = ApiErrorBody),
        (status = 429, description = "Rate limited (`rl.email.test`, instance-wide).", body = ApiErrorBody),
        (status = 502, description = "`SMTP_TEST_FAILED`: `details.stage` is one of `connect`, `starttls`, `auth` or `send`, and the message is a fixed sanitized description that never echoes credentials or server text.", body = ApiErrorBody),
    )
)]
async fn post_smtp_test(
    Extension(service): Extension<SmtpTestService>,
    Admin(_admin): Admin,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let body = match json::read_value(request.into_body()).await {
        Ok(body) => body,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    let input = match smtp_test::parse_request(&body) {
        Ok(input) => input,
        Err(fields) => {
            return tag_error(ApiError::validation(fields), request_id.as_ref()).into_response()
        }
    };
    match service.run(input).await {
        Ok(report) => json_ok(&SmtpTestResult::from(report), request_id.as_ref()),
        Err(SmtpTestError::Invalid { field }) => {
            tag_error(ApiError::validation([field]), request_id.as_ref()).into_response()
        }
        Err(SmtpTestError::Failed(failure)) => tag_error(
            ApiError::new(ErrorCode::SmtpTestFailed)
                .with_message(failure.reason.message())
                .with_detail("stage", failure.stage.as_str()),
            request_id.as_ref(),
        )
        .into_response(),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/settings/network",
    tag = "admin-settings",
    responses(
        (status = 200, description = "The current `network` group: the stored `publicUrl`, local access, and the read-only `publicUrlLocked`, `effectivePublicUrl` and `trustProxyConfigured`.", body = NetworkSettings),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn get_network(
    Extension(service): Extension<AdminSettingsService>,
    Admin(_admin): Admin,
    request: Request,
) -> Response {
    json_ok(&service.network(), RequestId::of(&request).as_ref())
}

#[utoipa::path(
    patch,
    path = "/api/v1/admin/settings/network",
    tag = "admin-settings",
    request_body(
        content = NetworkPatch,
        content_type = "application/json",
        description = "Any subset of `publicUrl`, `allowedIps` and `lanHostnames`. An absent member is left unchanged; `publicUrl: null` (or `\"\"`) clears the public address. Every member is validated before anything is written; the changed members are then written in one transaction, `publicUrl` audited as `PUBLIC_URL_CHANGED` (old and new origin) and the local-access members as `SECURITY_POLICY_CHANGED`, and take effect on the next request without a restart: links, the accepted `Host` names, the CSRF origin, cookie flags and HSTS all follow. A member equal to its current value is not written and not audited."
    ),
    responses(
        (status = 200, description = "The group after the change.", body = NetworkSettings),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role or recent authentication (`AUTH_RECENT_AUTH_REQUIRED`) required, or the CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 409, description = "`PUBLIC_URL_LOCKED`: `publicUrl` was given while `PALMYRA_BASE_URL` decides the public address. Nothing is written.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`SETTING_UNKNOWN` for a member the group does not define, `SETTING_VALUE_INVALID` (`details.key`, and `details.max` for more than 10 host names) for a wrong type, a `publicUrl` that is not an origin (a path, query, fragment, user information, or `http` for a host other than `localhost` or loopback), a host name that is not a DNS name or is the public host, or `VALIDATION_ERROR` when the body is not an object. Nothing is written.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn patch_network(
    Extension(service): Extension<AdminSettingsService>,
    Admin(admin): Admin,
    request: Request,
) -> Response {
    patch_group(
        &service,
        SettingsGroup::Network,
        &admin,
        request,
        |service| json_value(&service.network()),
    )
    .await
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/settings/seo",
    tag = "admin-settings",
    responses(
        (status = 200, description = "The current `seo` group: the title and description of the public pages and what search engines may do with them. The link-card cover is part of `branding`.", body = SeoSettings),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn get_seo(
    Extension(service): Extension<AdminSettingsService>,
    Admin(_admin): Admin,
    request: Request,
) -> Response {
    json_ok(&service.seo(), RequestId::of(&request).as_ref())
}

#[utoipa::path(
    patch,
    path = "/api/v1/admin/settings/seo",
    tag = "admin-settings",
    request_body(
        content = SeoPatch,
        content_type = "application/json",
        description = "Any subset of the `seo` members. An absent member is left unchanged; `null` or `\"\"` clears `title`, `verificationCode` and `analyticsId`. Every member is validated before anything is written; the changed members are then written and audited in one transaction and take effect on the next request. A member equal to its current value is not written and not audited."
    ),
    responses(
        (status = 200, description = "The group after the change.", body = SeoSettings),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required, or the CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`SETTING_UNKNOWN` for a member the group does not define, `SETTING_VALUE_INVALID` (`details.key`) for a wrong type or an invalid value, or `VALIDATION_ERROR` when the body is not an object. Nothing is written.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn patch_seo(
    Extension(service): Extension<AdminSettingsService>,
    Admin(admin): Admin,
    request: Request,
) -> Response {
    patch_group(&service, SettingsGroup::Seo, &admin, request, |service| {
        json_value(&service.seo())
    })
    .await
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/settings/captcha",
    tag = "admin-settings",
    responses(
        (status = 200, description = "The current `captcha` group. The secret key is never returned; `active` says whether the forms ask for the check.", body = CaptchaSettings),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn get_captcha(
    Extension(service): Extension<AdminSettingsService>,
    Admin(_admin): Admin,
    request: Request,
) -> Response {
    json_ok(&service.captcha(), RequestId::of(&request).as_ref())
}

#[utoipa::path(
    patch,
    path = "/api/v1/admin/settings/captcha",
    tag = "admin-settings",
    request_body(
        content = CaptchaPatch,
        content_type = "application/json",
        description = "Any subset of the `captcha` members. An absent member is left unchanged. A provider can be chosen only while the public address names a public domain, and needs the site key and the secret key. A change of the provider or of a key switches the check off until the new keys pass `POST /api/v1/admin/settings/captcha/check`."
    ),
    responses(
        (status = 200, description = "The group after the change.", body = CaptchaSettings),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required, recent authentication required, or the CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`SETTING_UNKNOWN` for a member the group does not define, `SETTING_VALUE_INVALID` (`details.key`) for a wrong type, an invalid value, or a key the chosen provider requires (`details.requiredWhenEnabled`), or `VALIDATION_ERROR` when the body is not an object. Nothing is written.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn patch_captcha(
    Extension(service): Extension<AdminSettingsService>,
    Admin(admin): Admin,
    request: Request,
) -> Response {
    patch_group(
        &service,
        SettingsGroup::Captcha,
        &admin,
        request,
        |service| json_value(&service.captcha()),
    )
    .await
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/settings/captcha/check",
    tag = "admin-settings",
    params(
        ("X-Captcha-Token" = String, Header, description = "The answer the widget gave with the saved site key.")
    ),
    responses(
        (status = 200, description = "The saved keys work; the forms now ask for the check.", body = CaptchaSettings),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "`CAPTCHA_FAILED` when the provider refused the answer. Otherwise: administrator role required, recent authentication required, or the CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 422, description = "`SETTING_VALUE_INVALID` with `details.key = secretKey`: no keys are saved, the provider refused the secret key, or the keys changed while the check ran.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
        (status = 503, description = "`CAPTCHA_UNAVAILABLE`: the provider could not be reached.", body = ApiErrorBody),
    )
)]
async fn check_captcha(
    Extension(service): Extension<AdminSettingsService>,
    Extension(captcha): Extension<CaptchaService>,
    Admin(admin): Admin,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let client = client_metadata(&request);
    let check = CaptchaCheck::of(&request);
    let checked = match captcha.test_saved_keys(&check).await {
        Ok(checked) => checked,
        Err(CheckFailure::SecretRefused) => {
            return tag_error(
                ApiError::new(ErrorCode::SettingValueInvalid).with_detail("key", "secretKey"),
                request_id.as_ref(),
            )
            .into_response()
        }
        Err(failure) => return tag_error(failure.api_error(), request_id.as_ref()).into_response(),
    };
    match service.activate_captcha(&checked, &admin, &client).await {
        Ok(()) => json_ok(&service.captcha(), request_id.as_ref()),
        Err(error) => settings_error(&error, request_id.as_ref()),
    }
}

async fn patch_group(
    service: &AdminSettingsService,
    group: SettingsGroup,
    admin: &AuthenticatedPrincipal,
    request: Request,
    current: impl FnOnce(&AdminSettingsService) -> Option<serde_json::Value>,
) -> Response {
    let request_id = RequestId::of(&request);
    let client = client_metadata(&request);
    let body = match json::read_value(request.into_body()).await {
        Ok(body) => body,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    match service.patch(group, &body, admin, &client).await {
        Ok(()) => match current(service) {
            Some(view) => json_ok(&view, request_id.as_ref()),
            None => tag_error(ApiError::internal(), request_id.as_ref()).into_response(),
        },
        Err(error) => settings_error(&error, request_id.as_ref()),
    }
}

fn json_value<T: Serialize>(view: &T) -> Option<serde_json::Value> {
    serde_json::to_value(view).ok()
}

fn settings_error(error: &AdminSettingsError, request_id: Option<&RequestId>) -> Response {
    let api_error = error.api_error();
    if api_error.status().is_server_error() {
        tracing::error!(kind = error.kind(), "admin settings request failed");
    }
    tag_error(api_error, request_id).into_response()
}

fn json_ok<T: Serialize>(body: &T, request_id: Option<&RequestId>) -> Response {
    match serde_json::to_vec(body) {
        Ok(body) => (
            StatusCode::OK,
            [
                (CONTENT_TYPE, HeaderValue::from_static(JSON_CONTENT_TYPE)),
                (CACHE_CONTROL, NO_STORE),
            ],
            body,
        )
            .into_response(),
        Err(_) => tag_error(ApiError::internal(), request_id).into_response(),
    }
}
