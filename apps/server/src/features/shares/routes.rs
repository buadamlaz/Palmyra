use axum::extract::{Extension, Path, RawQuery, Request};
use axum::response::{IntoResponse, Response};
use http::header::{CACHE_CONTROL, CONTENT_TYPE, RETRY_AFTER};
use http::{HeaderValue, StatusCode};
use utoipa_axum::routes;

use crate::app::auth_class::AuthClass;
use crate::app::openapi::with_query_parameters;
use crate::app::router::{IdempotencyMode, RateLimitClass, RoutePolicy, Routes, Transport};
use crate::app::state::AppState;
use crate::features::auth::sessions::routes::client_metadata;
use crate::infra::http::error::{ApiError, ApiErrorBody, JSON_CONTENT_TYPE};
use crate::infra::http::extractors::Authenticated;
use crate::infra::http::idempotency::{Admission, Claim, IdempotencyRequest};
use crate::infra::http::json;
use crate::infra::http::pagination::Page;
use crate::infra::http::request_id::{tag_error, RequestId};

use super::error::ShareError;
use super::model::{
    parse_recipients, AddShareItemsRequest, AddShareRecipientsRequest, CreateShareRequest,
    ItemSelection, NewShare, SetSharePasswordRequest, ShareChange, ShareDetail, ShareId,
    ShareItemId, ShareRecipientId, ShareRecipientView, ShareSummary, UpdateShareRequest,
};
use super::service::{ShareCaller, ShareService};

const READ_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::Authenticated,
    RateLimitClass::Read,
    Transport::ControlPlane,
);

const WRITE_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::Authenticated,
    RateLimitClass::Write,
    Transport::ControlPlane,
);

const CREATE_ROUTE: RoutePolicy = WRITE_ROUTE.with_idempotency(IdempotencyMode::Plaintext);

const NO_STORE: HeaderValue = HeaderValue::from_static("no-store");

pub fn routes() -> Routes<AppState> {
    Routes::new()
        .route(
            READ_ROUTE,
            with_query_parameters(routes!(list_shares), &ShareService::list_parameters()),
        )
        .route(CREATE_ROUTE, routes!(create_share))
        .route(READ_ROUTE, routes!(get_share))
        .route(WRITE_ROUTE, routes!(update_share))
        .route(WRITE_ROUTE, routes!(delete_share))
        .route(WRITE_ROUTE, routes!(set_share_password))
        .route(WRITE_ROUTE, routes!(remove_share_password))
        .route(WRITE_ROUTE, routes!(add_share_items))
        .route(WRITE_ROUTE, routes!(remove_share_item))
        .route(WRITE_ROUTE, routes!(add_share_recipients))
        .route(WRITE_ROUTE, routes!(remove_share_recipient))
        .route(WRITE_ROUTE, routes!(notify_share_recipient))
}

fn caller(
    principal_id: crate::features::users::model::UserId,
    username: &str,
    request: &Request,
) -> ShareCaller {
    ShareCaller {
        owner: principal_id,
        username: username.to_owned(),
        client: client_metadata(request),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/shares",
    tag = "shares",
    responses(
        (status = 200, description = "The caller's shares, newest first by default. `state` is computed at read time from activity, suspension, expiry and limits.", body = Page<ShareSummary>),
        (status = 400, description = "`CURSOR_INVALID`.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The session is restricted.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR` for an invalid `sort` or `limit`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn list_shares(
    Extension(service): Extension<ShareService>,
    Authenticated(principal): Authenticated,
    RawQuery(raw_query): RawQuery,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let query = match service.list_query(raw_query.as_deref()) {
        Ok(query) => query,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    match service.list(principal.user_id, query).await {
        Ok(page) => json_response(StatusCode::OK, &page, request_id.as_ref()),
        Err(error) => share_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/shares",
    tag = "shares",
    request_body(
        content = CreateShareRequest,
        content_type = "application/json",
        description = "At least one of `fileIds` and `folderIds` must name an item. Every item must belong to the caller and must not be inside a folder that is being deleted. A folder is shared with everything below it. At most 1 000 root items."
    ),
    responses(
        (status = 201, description = "The created share with its items. The password is never returned; `passwordProtected` says whether one is set.", body = ShareDetail),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`FILE_NOT_FOUND` or `FOLDER_NOT_FOUND`: a selected item is unknown or belongs to another user.", body = ApiErrorBody),
        (status = 409, description = "`SHARE_ALIAS_TAKEN`, `FOLDER_DELETING`, `IDEMPOTENCY_KEY_CONFLICT` or `IDEMPOTENCY_REQUEST_IN_PROGRESS`.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR` (for example a past `expiresAt`, an expiry beyond the configured maximum public link lifetime, a password shorter than the configured minimum (at least 8 characters) or without both a letter and a digit, no items, or `recipients` with an invalid address or more than 20 addresses) or `BATCH_TOO_LARGE`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited. `RATE_LIMITED` with `details.scope` `link_mail.user_hourly` and a `Retry-After` header when mailing the recipients would exceed 50 link mails in an hour; nothing is created.", body = ApiErrorBody),
    )
)]
async fn create_share(
    Extension(service): Extension<ShareService>,
    Authenticated(principal): Authenticated,
    idempotency: IdempotencyRequest,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let body = match json::read_value(request.into_body()).await {
        Ok(body) => body,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    let claim = match service.idempotency().claim(idempotency, &body).await {
        Ok(Admission::Execute(claim)) => claim,
        Ok(Admission::Replay(mut response)) => {
            response.headers_mut().insert(CACHE_CONTROL, NO_STORE);
            return response;
        }
        Err(rejection) => return rejection.into_response(),
    };
    let parsed = match json::parse::<CreateShareRequest>(body) {
        Ok(parsed) => parsed,
        Err(error) => {
            release(&service, claim).await;
            return tag_error(error, request_id.as_ref()).into_response();
        }
    };
    let created = match NewShare::parse(parsed) {
        Ok(new) => service.create(&caller, new, &claim).await,
        Err(error) => Err(error),
    };
    match created {
        Ok(share) => json_response(StatusCode::CREATED, &share, request_id.as_ref()),
        Err(error) => {
            release(&service, claim).await;
            share_error(&error, request_id.as_ref())
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/shares/{id}",
    tag = "shares",
    params(("id" = String, Path, description = "Share UUIDv7")),
    responses(
        (status = 200, description = "The share with its root items. Items inside a folder that is being deleted are left out.", body = ShareDetail),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`SHARE_NOT_FOUND`, including another user's share.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn get_share(
    Extension(service): Extension<ShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let Ok(id) = id.parse::<ShareId>() else {
        return share_error(&ShareError::NotFound, request_id.as_ref());
    };
    match service.detail(principal.user_id, id).await {
        Ok(share) => json_response(StatusCode::OK, &share, request_id.as_ref()),
        Err(error) => share_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    patch,
    path = "/api/v1/shares/{id}",
    tag = "shares",
    params(("id" = String, Path, description = "Share UUIDv7")),
    request_body(
        content = UpdateShareRequest,
        content_type = "application/json",
        description = "Only the members present are changed. Changing `alias` or setting `isActive` to `false` revokes every visitor grant at once."
    ),
    responses(
        (status = 200, description = "The updated share.", body = ShareDetail),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`SHARE_NOT_FOUND`.", body = ApiErrorBody),
        (status = 409, description = "`SHARE_ALIAS_TAKEN`.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn update_share(
    Extension(service): Extension<ShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let Ok(id) = id.parse::<ShareId>() else {
        return share_error(&ShareError::NotFound, request_id.as_ref());
    };
    let change = match json::read::<UpdateShareRequest>(request.into_body()).await {
        Ok(body) => match ShareChange::parse(body) {
            Ok(change) => change,
            Err(error) => return share_error(&error, request_id.as_ref()),
        },
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    match service.update(&caller, id, change).await {
        Ok(share) => json_response(StatusCode::OK, &share, request_id.as_ref()),
        Err(error) => share_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    delete,
    path = "/api/v1/shares/{id}",
    tag = "shares",
    params(("id" = String, Path, description = "Share UUIDv7")),
    responses(
        (status = 204, description = "The share, its items, visitor grants and access history are removed. The shared files and folders are not touched."),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`SHARE_NOT_FOUND`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn delete_share(
    Extension(service): Extension<ShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let Ok(id) = id.parse::<ShareId>() else {
        return share_error(&ShareError::NotFound, request_id.as_ref());
    };
    match service.delete(&caller, id).await {
        Ok(()) => no_content(),
        Err(error) => share_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    put,
    path = "/api/v1/shares/{id}/password",
    tag = "shares",
    params(("id" = String, Path, description = "Share UUIDv7")),
    request_body(content = SetSharePasswordRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "The password is set or replaced and every visitor grant is revoked.", body = ShareDetail),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`SHARE_NOT_FOUND`.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR`: the password is shorter than the configured minimum (at least 8 characters), lacks a letter or a digit, is longer than 256 bytes or holds a control character.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn set_share_password(
    Extension(service): Extension<ShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let Ok(id) = id.parse::<ShareId>() else {
        return share_error(&ShareError::NotFound, request_id.as_ref());
    };
    let body = match json::read::<SetSharePasswordRequest>(request.into_body()).await {
        Ok(body) => body,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    match service.set_password(&caller, id, Some(body.password)).await {
        Ok(share) => json_response(StatusCode::OK, &share, request_id.as_ref()),
        Err(error) => share_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    delete,
    path = "/api/v1/shares/{id}/password",
    tag = "shares",
    params(("id" = String, Path, description = "Share UUIDv7")),
    responses(
        (status = 200, description = "The password is removed and every visitor grant is revoked.", body = ShareDetail),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`SHARE_NOT_FOUND`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn remove_share_password(
    Extension(service): Extension<ShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let Ok(id) = id.parse::<ShareId>() else {
        return share_error(&ShareError::NotFound, request_id.as_ref());
    };
    match service.set_password(&caller, id, None).await {
        Ok(share) => json_response(StatusCode::OK, &share, request_id.as_ref()),
        Err(error) => share_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/shares/{id}/items",
    tag = "shares",
    params(("id" = String, Path, description = "Share UUIDv7")),
    request_body(
        content = AddShareItemsRequest,
        content_type = "application/json",
        description = "Items already in the share are ignored. The whole request fails when one item is unknown, foreign or being deleted."
    ),
    responses(
        (status = 200, description = "The share with its items.", body = ShareDetail),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`SHARE_NOT_FOUND`, `FILE_NOT_FOUND` or `FOLDER_NOT_FOUND`.", body = ApiErrorBody),
        (status = 409, description = "`FOLDER_DELETING`.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR` or `BATCH_TOO_LARGE` when the share would hold more than 1 000 root items.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn add_share_items(
    Extension(service): Extension<ShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let Ok(id) = id.parse::<ShareId>() else {
        return share_error(&ShareError::NotFound, request_id.as_ref());
    };
    let items = match json::read::<AddShareItemsRequest>(request.into_body()).await {
        Ok(body) => match ItemSelection::parse(body.file_ids, body.folder_ids) {
            Ok(items) => items,
            Err(error) => return share_error(&error, request_id.as_ref()),
        },
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    match service.add_items(&caller, id, items).await {
        Ok(share) => json_response(StatusCode::OK, &share, request_id.as_ref()),
        Err(error) => share_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    delete,
    path = "/api/v1/shares/{id}/items/{itemId}",
    tag = "shares",
    params(
        ("id" = String, Path, description = "Share UUIDv7"),
        ("itemId" = String, Path, description = "Share item id, from the share detail")
    ),
    responses(
        (status = 204, description = "The item is no longer shared. The file or folder itself is not touched."),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`SHARE_NOT_FOUND`, or `NOT_FOUND` when the item is not part of this share.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn remove_share_item(
    Extension(service): Extension<ShareService>,
    Authenticated(principal): Authenticated,
    Path((id, item)): Path<(String, String)>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let Ok(id) = id.parse::<ShareId>() else {
        return share_error(&ShareError::NotFound, request_id.as_ref());
    };
    let Ok(item) = item.parse::<ShareItemId>() else {
        return share_error(&ShareError::ItemNotFound, request_id.as_ref());
    };
    match service.remove_item(&caller, id, item).await {
        Ok(()) => no_content(),
        Err(error) => share_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/shares/{id}/recipients",
    tag = "shares",
    params(("id" = String, Path, description = "Share UUIDv7")),
    request_body(
        content = AddShareRecipientsRequest,
        content_type = "application/json",
        description = "Addresses already on the share are not added twice. With `notify` (the default) only the newly added addresses are mailed, and only while the share is active. Without a configured mail server the addresses are stored as `skipped_no_smtp`. The mail names the share, its files and whether a password is needed; it never holds the password or a message from the sender."
    ),
    responses(
        (status = 200, description = "The share with its recipients.", body = ShareDetail),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`SHARE_NOT_FOUND`, or `SHARE_NOT_AVAILABLE` with `details.state` when mail was asked for and the share is inactive, expired, exhausted or suspended.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR` on `emails`: empty, an invalid address, or more than 20 recipients on the share.", body = ApiErrorBody),
        (status = 429, description = "Rate limited. `RATE_LIMITED` with `details.scope` `link_mail.user_hourly` and a `Retry-After` header when the mails would exceed 50 link mails in an hour.", body = ApiErrorBody),
    )
)]
async fn add_share_recipients(
    Extension(service): Extension<ShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let Ok(id) = id.parse::<ShareId>() else {
        return share_error(&ShareError::NotFound, request_id.as_ref());
    };
    let body = match json::read::<AddShareRecipientsRequest>(request.into_body()).await {
        Ok(body) => body,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    let emails = match parse_recipients(body.emails, "emails", false) {
        Ok(emails) => emails,
        Err(error) => return share_error(&error, request_id.as_ref()),
    };
    match service
        .add_recipients(&caller, id, emails, body.notify.unwrap_or(true))
        .await
    {
        Ok(share) => json_response(StatusCode::OK, &share, request_id.as_ref()),
        Err(error) => share_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    delete,
    path = "/api/v1/shares/{id}/recipients/{recipientId}",
    tag = "shares",
    params(
        ("id" = String, Path, description = "Share UUIDv7"),
        ("recipientId" = String, Path, description = "Recipient id, from the share detail")
    ),
    responses(
        (status = 204, description = "The address is removed from the share; a mail to it that is still queued is not sent. The link itself keeps working."),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`SHARE_NOT_FOUND`, or `NOT_FOUND` when the address is not a recipient of this share.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn remove_share_recipient(
    Extension(service): Extension<ShareService>,
    Authenticated(principal): Authenticated,
    Path((id, recipient)): Path<(String, String)>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let Ok(id) = id.parse::<ShareId>() else {
        return share_error(&ShareError::NotFound, request_id.as_ref());
    };
    let Ok(recipient) = recipient.parse::<ShareRecipientId>() else {
        return share_error(&ShareError::RecipientNotFound, request_id.as_ref());
    };
    match service.remove_recipient(&caller, id, recipient).await {
        Ok(()) => no_content(),
        Err(error) => share_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/shares/{id}/recipients/{recipientId}/notify",
    tag = "shares",
    params(
        ("id" = String, Path, description = "Share UUIDv7"),
        ("recipientId" = String, Path, description = "Recipient id, from the share detail")
    ),
    responses(
        (status = 200, description = "The mail is queued again (`lastNotifyState` `pending`), or recorded as `skipped_no_smtp` when no mail server is configured.", body = ShareRecipientView),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`SHARE_NOT_FOUND`; `NOT_FOUND` when the address is not a recipient of this share; `SHARE_NOT_AVAILABLE` with `details.state` when the share is inactive, expired, exhausted or suspended.", body = ApiErrorBody),
        (status = 429, description = "`RATE_LIMITED` with a `Retry-After` header: `details.scope` is `link_mail.recipient_cooldown` when this address was mailed less than 15 minutes ago, `link_mail.user_hourly` when the caller already queued 50 link mails in the last hour. Also the general rate limit.", body = ApiErrorBody),
    )
)]
async fn notify_share_recipient(
    Extension(service): Extension<ShareService>,
    Authenticated(principal): Authenticated,
    Path((id, recipient)): Path<(String, String)>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let Ok(id) = id.parse::<ShareId>() else {
        return share_error(&ShareError::NotFound, request_id.as_ref());
    };
    let Ok(recipient) = recipient.parse::<ShareRecipientId>() else {
        return share_error(&ShareError::RecipientNotFound, request_id.as_ref());
    };
    match service.notify_recipient(&caller, id, recipient).await {
        Ok(view) => json_response(StatusCode::OK, &view, request_id.as_ref()),
        Err(error) => share_error(&error, request_id.as_ref()),
    }
}

fn no_content() -> Response {
    (StatusCode::NO_CONTENT, [(CACHE_CONTROL, NO_STORE)]).into_response()
}

async fn release(service: &ShareService, claim: Claim) {
    if let Err(error) = service.idempotency().release(claim).await {
        tracing::error!(
            kind = error.kind(),
            "share idempotency claim could not be released"
        );
    }
}

fn share_error(error: &ShareError, request_id: Option<&RequestId>) -> Response {
    let api_error = error.api_error();
    if api_error.status().is_server_error() {
        tracing::error!(kind = error.kind(), "share request failed");
    }
    let mut response = tag_error(api_error, request_id).into_response();
    if let Some(seconds) = error.retry_after() {
        response
            .headers_mut()
            .insert(RETRY_AFTER, HeaderValue::from(seconds));
    }
    response
}

fn json_response<T: serde::Serialize>(
    status: StatusCode,
    body: &T,
    request_id: Option<&RequestId>,
) -> Response {
    match serde_json::to_vec(body) {
        Ok(body) => (
            status,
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
