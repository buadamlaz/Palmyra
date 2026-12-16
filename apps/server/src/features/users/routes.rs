use axum::body::Body;
use axum::extract::{Extension, Request, State};
use axum::response::{IntoResponse, Response};
use http::header::{CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE, ETAG};
use http::{HeaderValue, StatusCode};
use utoipa_axum::routes;

use crate::app::auth_class::AuthClass;
use crate::app::router::{RateLimitClass, RoutePolicy, Routes, Transport};
use crate::app::state::AppState;
use crate::domain::error_code::ErrorCode;
use crate::features::auth::model::MeUser;
use crate::features::auth::sessions::routes::client_metadata;
use crate::infra::http::error::{ApiError, ApiErrorBody, JSON_CONTENT_TYPE};
use crate::infra::http::extractors::{
    Authenticated, AuthenticatedRecentAuth, PasswordChangeCaller,
};
use crate::infra::http::json;
use crate::infra::http::request_id::{tag_error, RequestId};

use super::avatar::{AvatarBody, AvatarImage, AvatarService};
use super::overview::OverviewResponse;
use super::preferences::{Preferences, PreferencesRequest};
use super::profile::{
    AccountChange, AccountRequest, PasswordChangeRequest, ProfileChange, ProfileError,
    ProfileRequest, ProfileService, UsageResponse,
};

pub const PROFILE_READ_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::Authenticated,
    RateLimitClass::Read,
    Transport::ControlPlane,
);

pub const PROFILE_WRITE_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::Authenticated,
    RateLimitClass::Write,
    Transport::ControlPlane,
);

pub const ACCOUNT_CHANGE_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::AuthenticatedRecentAuth,
    RateLimitClass::Write,
    Transport::ControlPlane,
);

pub const PASSWORD_CHANGE_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::AuthenticatedRecentAuth,
    RateLimitClass::Write,
    Transport::ControlPlane,
)
.with_forced_password_change_waiver();

const NO_STORE: HeaderValue = HeaderValue::from_static("no-store");
const PRIVATE_REVALIDATE: HeaderValue = HeaderValue::from_static("private, no-cache");

pub fn routes() -> Routes<AppState> {
    Routes::new()
        .route(PROFILE_READ_ROUTE, routes!(get_profile))
        .route(PROFILE_WRITE_ROUTE, routes!(update_profile))
        .route(ACCOUNT_CHANGE_ROUTE, routes!(update_account))
        .route(PROFILE_READ_ROUTE, routes!(get_preferences))
        .route(PROFILE_WRITE_ROUTE, routes!(update_preferences))
        .route(PASSWORD_CHANGE_ROUTE, routes!(change_password))
        .route(PROFILE_READ_ROUTE, routes!(get_usage))
        .route(PROFILE_READ_ROUTE, routes!(get_overview))
        .route(PROFILE_READ_ROUTE, routes!(get_avatar))
}

#[utoipa::path(
    get,
    path = "/api/v1/profile/avatar",
    tag = "profile",
    responses(
        (
            status = 200,
            description = "The caller's profile picture, imported from an identity provider.",
            content(
                (Vec<u8> = "image/png"),
                (Vec<u8> = "image/jpeg"),
                (Vec<u8> = "image/webp")
            )
        ),
        (status = 304, description = "The cached picture is still current."),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The session is restricted.", body = ApiErrorBody),
        (status = 404, description = "The caller has no profile picture.", body = ApiErrorBody),
    )
)]
async fn get_avatar(
    Extension(service): Extension<AvatarService>,
    Authenticated(principal): Authenticated,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    match service
        .open(&principal.user_id.to_string(), request.headers())
        .await
    {
        Ok(Some(AvatarImage {
            etag,
            body: AvatarBody::NotModified,
            ..
        })) => (
            StatusCode::NOT_MODIFIED,
            [(CACHE_CONTROL, PRIVATE_REVALIDATE), (ETAG, etag)],
        )
            .into_response(),
        Ok(Some(AvatarImage {
            etag,
            content_type,
            body: AvatarBody::Bytes(bytes),
        })) => (
            StatusCode::OK,
            [
                (CONTENT_TYPE, content_type),
                (CONTENT_LENGTH, HeaderValue::from(bytes.len())),
                (CACHE_CONTROL, PRIVATE_REVALIDATE),
                (ETAG, etag),
            ],
            bytes,
        )
            .into_response(),
        Ok(None) => {
            tag_error(ApiError::new(ErrorCode::NotFound), request_id.as_ref()).into_response()
        }
        Err(error) => {
            tracing::error!(kind = error.kind(), "the profile picture could not be read");
            tag_error(ApiError::internal(), request_id.as_ref()).into_response()
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/profile",
    tag = "profile",
    responses(
        (status = 200, description = "The caller's profile; the `user` object of `GET /api/v1/auth/me`.", body = MeUser),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The session is restricted.", body = ApiErrorBody),
    )
)]
async fn get_profile(
    Extension(service): Extension<ProfileService>,
    Authenticated(principal): Authenticated,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    match service.profile(&principal).await {
        Ok(profile) => json_ok(&profile, request_id.as_ref()),
        Err(error) => profile_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    patch,
    path = "/api/v1/profile",
    tag = "profile",
    request_body(
        content = ProfileRequest,
        content_type = "application/json",
        description = "Only `firstName` and `lastName` are editable; any other member is rejected."
    ),
    responses(
        (status = 200, description = "The updated profile.", body = MeUser),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "The request failed validation.", body = ApiErrorBody),
    )
)]
async fn update_profile(
    Extension(service): Extension<ProfileService>,
    Authenticated(principal): Authenticated,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let change = match json::read::<ProfileRequest>(request.into_body()).await {
        Ok(body) => match ProfileChange::parse(body) {
            Ok(change) => change,
            Err(error) => return profile_error(&error, request_id.as_ref()),
        },
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    match service.update_profile(&principal, change).await {
        Ok(profile) => json_ok(&profile, request_id.as_ref()),
        Err(error) => profile_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    patch,
    path = "/api/v1/profile/account",
    tag = "profile",
    request_body(
        content = AccountRequest,
        content_type = "application/json",
        description = "The caller's own `username` and `email`; an omitted or unchanged member stays as it is. Needs a recent authentication. A new e-mail address takes effect at once and is not verified, so it never links a single sign-on identity by e-mail."
    ),
    responses(
        (status = 200, description = "The updated profile.", body = MeUser),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "A recent authentication is required (`AUTH_RECENT_AUTH_REQUIRED`), the CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 409, description = "The username or e-mail address belongs to another account.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "The request failed validation.", body = ApiErrorBody),
    )
)]
async fn update_account(
    Extension(service): Extension<ProfileService>,
    AuthenticatedRecentAuth(principal): AuthenticatedRecentAuth,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let client = client_metadata(&request);
    let change = match json::read::<AccountRequest>(request.into_body()).await {
        Ok(body) => match AccountChange::parse(body) {
            Ok(change) => change,
            Err(error) => return profile_error(&error, request_id.as_ref()),
        },
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    match service.update_account(&principal, change, &client).await {
        Ok(profile) => json_ok(&profile, request_id.as_ref()),
        Err(error) => profile_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/profile/preferences",
    tag = "profile",
    responses(
        (status = 200, description = "The caller's presentation preferences.", body = Preferences),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The session is restricted.", body = ApiErrorBody),
    )
)]
async fn get_preferences(
    Extension(service): Extension<ProfileService>,
    Authenticated(principal): Authenticated,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    match service.preferences(&principal).await {
        Ok(preferences) => json_ok(&preferences, request_id.as_ref()),
        Err(error) => profile_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    patch,
    path = "/api/v1/profile/preferences",
    tag = "profile",
    request_body(
        content = PreferencesRequest,
        content_type = "application/json",
        description = "`locale` is one of the 23 supported locales, `theme` is `light`, `dark` or `system`, and `accent` is a curated preset key: `default`, `blue`, `violet`, `emerald`, `amber`, `rose` or `slate`."
    ),
    responses(
        (status = 200, description = "The updated preferences.", body = Preferences),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "Unknown locale, theme or accent key, or an unknown member.", body = ApiErrorBody),
    )
)]
async fn update_preferences(
    Extension(service): Extension<ProfileService>,
    Authenticated(principal): Authenticated,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let body = match json::read::<PreferencesRequest>(request.into_body()).await {
        Ok(body) => body,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    match service.update_preferences(&principal, body).await {
        Ok(preferences) => json_ok(&preferences, request_id.as_ref()),
        Err(error) => profile_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/profile/password",
    tag = "profile",
    request_body(
        content = PasswordChangeRequest,
        content_type = "application/json",
        description = "`currentPassword` is required for self-service changes. It may be omitted only by a `must_change_password` session that was established by signing in with the temporary password; when supplied, it is always verified."
    ),
    responses(
        (
            status = 204,
            description = "The password is changed and `must_change_password` is cleared; every other session and every trusted device is revoked, and the current session is rotated with fresh `palmyra_session` and `palmyra_csrf` cookies. The session's restriction is then re-derived from current account state, so a session may move directly to `mfa_enrollment_required`."
        ),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The current password did not verify, recent authentication is required, password login is disabled, or the CSRF proof or origin is not allowed.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "The request failed validation or the new password violates the password policy.", body = ApiErrorBody),
    )
)]
async fn change_password(
    Extension(service): Extension<ProfileService>,
    PasswordChangeCaller(principal): PasswordChangeCaller,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let client = client_metadata(&request);
    let fields = PasswordChangeRequest::fields_for(&principal);
    let body = match json::read_with::<PasswordChangeRequest>(request.into_body(), fields).await {
        Ok(body) => body,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    let session = match service.change_password(&principal, body, &client).await {
        Ok(session) => session,
        Err(error) => return profile_error(&error, request_id.as_ref()),
    };
    let mut response = Response::new(Body::empty());
    *response.status_mut() = StatusCode::NO_CONTENT;
    response.headers_mut().insert(CACHE_CONTROL, NO_STORE);
    if let Err(error) = service
        .auth()
        .sessions()
        .emit_cookies(response.headers_mut(), &session)
    {
        tracing::error!(
            kind = error.kind(),
            "rotated session cookies could not be emitted after a password change"
        );
        return tag_error(ApiError::internal(), request_id.as_ref()).into_response();
    }
    response
}

#[utoipa::path(
    get,
    path = "/api/v1/profile/usage",
    tag = "profile",
    responses(
        (status = 200, description = "The caller's storage accounting: My Files plus Received, held reservations and effective limits.", body = UsageResponse),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The session is restricted.", body = ApiErrorBody),
    )
)]
async fn get_usage(
    Extension(service): Extension<ProfileService>,
    Authenticated(principal): Authenticated,
    State(state): State<AppState>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    match service.usage(&principal, state.storage().caps()).await {
        Ok(usage) => json_ok(&usage, request_id.as_ref()),
        Err(error) => profile_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/profile/overview",
    tag = "profile",
    responses(
        (status = 200, description = "The caller's dashboard counters, read in one statement from the caller's own data only: My Files (files inside a folder that is being deleted are not counted; received files are counted separately), Shares with their summed view and download counts, and receive links with the files they received. `activeShares` and `activeReceiveLinks` count exactly the items whose `state` is `active` in `GET /api/v1/shares` and `GET /api/v1/reverse-shares`. The recent and expiring windows are 7 days from the request time; `sharesExpiringSoon` counts active shares whose `expiresAt` is at most 7 days away.", body = OverviewResponse),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The session is restricted.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn get_overview(
    Extension(service): Extension<ProfileService>,
    Authenticated(principal): Authenticated,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    match service.overview(&principal).await {
        Ok(overview) => json_ok(&overview, request_id.as_ref()),
        Err(error) => profile_error(&error, request_id.as_ref()),
    }
}

fn profile_error(error: &ProfileError, request_id: Option<&RequestId>) -> Response {
    let api_error = error.api_error();
    if api_error.status().is_server_error() {
        tracing::error!(kind = error.kind(), "profile request failed");
    }
    tag_error(api_error, request_id).into_response()
}

fn json_ok<T: serde::Serialize>(body: &T, request_id: Option<&RequestId>) -> Response {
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
