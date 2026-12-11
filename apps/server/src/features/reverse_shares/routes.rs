use axum::body::Body;
use axum::extract::{Extension, Path, RawQuery, Request};
use axum::response::{IntoResponse, Response};
use http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS,
};
use http::{HeaderValue, StatusCode};
use utoipa_axum::routes;

use crate::app::auth_class::AuthClass;
use crate::app::openapi::with_query_parameters;
use crate::app::router::{
    BytePath, Deadline, IdempotencyMode, RateLimitClass, RequestBody, ResponseEncoding,
    RoutePolicy, Routes, Transport,
};
use crate::app::state::AppState;
use crate::domain::content_disposition::ContentDisposition;
use crate::features::auth::sessions::routes::client_metadata;
use crate::features::downloads::parse_disposition;
use crate::features::downloads::routes::{disposition_parameters, respond, FileBytes};
use crate::features::folders::FolderId;
use crate::features::users::model::UserId;
use crate::infra::http::error::{ApiError, ApiErrorBody, JSON_CONTENT_TYPE};
use crate::infra::http::extractors::Authenticated;
use crate::infra::http::idempotency::{Admission, Claim, IdempotencyRequest};
use crate::infra::http::json;
use crate::infra::http::pagination::Page;
use crate::infra::http::request_id::{tag_error, RequestId};

use super::error::ReverseShareError;
use super::model::{
    CopiedFileView, CopyReceivedFileRequest, CreateReverseShareRequest,
    InviteToReverseShareRequest, NewReverseShare, ReceivedFileId, ReceivedFileView,
    ReverseShareChange, ReverseShareId, ReverseShareInviteId, ReverseShareInviteView,
    ReverseShareView, SetReverseSharePasswordRequest, UpdateReverseShareRequest,
};
use super::service::{ReceivedArchive, ReverseShareCaller, ReverseShareService};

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

const CONTENT_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::Authenticated,
    RateLimitClass::TransferData,
    Transport::BytePath(BytePath::new(
        RequestBody::GlobalLimit,
        ResponseEncoding::Identity,
        Deadline::IdleOnly,
    )),
);

const NO_STORE: HeaderValue = HeaderValue::from_static("no-store");
const NOSNIFF: HeaderValue = HeaderValue::from_static("nosniff");
const ZIP: HeaderValue = HeaderValue::from_static("application/zip");

pub fn routes() -> Routes<AppState> {
    Routes::new()
        .route(
            READ_ROUTE,
            with_query_parameters(
                routes!(list_reverse_shares),
                &ReverseShareService::list_parameters(),
            ),
        )
        .route(CREATE_ROUTE, routes!(create_reverse_share))
        .route(READ_ROUTE, routes!(get_reverse_share))
        .route(WRITE_ROUTE, routes!(update_reverse_share))
        .route(WRITE_ROUTE, routes!(delete_reverse_share))
        .route(WRITE_ROUTE, routes!(set_reverse_share_password))
        .route(WRITE_ROUTE, routes!(remove_reverse_share_password))
        .route(READ_ROUTE, routes!(list_received_files))
        .route(CONTENT_ROUTE, routes!(received_archive))
        .route(
            CONTENT_ROUTE,
            with_query_parameters(routes!(received_content), &disposition_parameters()),
        )
        .route(CONTENT_ROUTE, routes!(received_preview))
        .route(WRITE_ROUTE, routes!(delete_received_file))
        .route(CREATE_ROUTE, routes!(copy_received_file))
        .route(READ_ROUTE, routes!(list_reverse_share_invites))
        .route(WRITE_ROUTE, routes!(invite_to_reverse_share))
        .route(WRITE_ROUTE, routes!(resend_reverse_share_invite))
        .route(WRITE_ROUTE, routes!(delete_reverse_share_invite))
}

fn caller(principal_id: UserId, username: &str, request: &Request) -> ReverseShareCaller {
    ReverseShareCaller {
        owner: principal_id,
        username: username.to_owned(),
        client: client_metadata(request),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/reverse-shares",
    tag = "reverse-shares",
    responses(
        (status = 200, description = "The caller's reverse shares, newest first by default. `state` is computed at read time.", body = Page<ReverseShareView>),
        (status = 400, description = "`CURSOR_INVALID`.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The session is restricted.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR` for an invalid `sort` or `limit`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn list_reverse_shares(
    Extension(service): Extension<ReverseShareService>,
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
        Err(error) => failure(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/reverse-shares",
    tag = "reverse-shares",
    request_body(
        content = CreateReverseShareRequest,
        content_type = "application/json",
        description = "Every member is optional. Absent limits, field rules, expiry and notification take the administrator's defaults."
    ),
    responses(
        (status = 201, description = "The created reverse share. The password is never returned.", body = ReverseShareView),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 409, description = "`SHARE_ALIAS_TAKEN`, `IDEMPOTENCY_KEY_CONFLICT` or `IDEMPOTENCY_REQUEST_IN_PROGRESS`.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR`, for example a past `expiresAt`, an expiry beyond the maximum public link lifetime, or a password shorter than the configured minimum (at least 8 characters) or without both a letter and a digit.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn create_reverse_share(
    Extension(service): Extension<ReverseShareService>,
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
    let claim = match claim(&service, idempotency, &body).await {
        Ok(claim) => claim,
        Err(response) => return response,
    };
    let parsed = match json::parse::<CreateReverseShareRequest>(body) {
        Ok(parsed) => parsed,
        Err(error) => {
            release(&service, claim).await;
            return tag_error(error, request_id.as_ref()).into_response();
        }
    };
    let created = match NewReverseShare::parse(parsed) {
        Ok(new) => service.create(&caller, new, &claim).await,
        Err(error) => Err(error),
    };
    match created {
        Ok(view) => json_response(StatusCode::CREATED, &view, request_id.as_ref()),
        Err(error) => {
            release(&service, claim).await;
            failure(&error, request_id.as_ref())
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/reverse-shares/{id}",
    tag = "reverse-shares",
    params(("id" = String, Path, description = "Reverse share UUIDv7")),
    responses(
        (status = 200, description = "The reverse share.", body = ReverseShareView),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`REVERSE_SHARE_NOT_FOUND`, including another user's link.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn get_reverse_share(
    Extension(service): Extension<ReverseShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let Ok(id) = id.parse::<ReverseShareId>() else {
        return failure(&ReverseShareError::NotFound, request_id.as_ref());
    };
    match service.detail(principal.user_id, id).await {
        Ok(view) => json_response(StatusCode::OK, &view, request_id.as_ref()),
        Err(error) => failure(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    patch,
    path = "/api/v1/reverse-shares/{id}",
    tag = "reverse-shares",
    params(("id" = String, Path, description = "Reverse share UUIDv7")),
    request_body(
        content = UpdateReverseShareRequest,
        content_type = "application/json",
        description = "Only the members present are changed. Changing `alias` or setting `isActive` to `false` ends every open upload session at once."
    ),
    responses(
        (status = 200, description = "The updated reverse share.", body = ReverseShareView),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`REVERSE_SHARE_NOT_FOUND`.", body = ApiErrorBody),
        (status = 409, description = "`SHARE_ALIAS_TAKEN`.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn update_reverse_share(
    Extension(service): Extension<ReverseShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let Ok(id) = id.parse::<ReverseShareId>() else {
        return failure(&ReverseShareError::NotFound, request_id.as_ref());
    };
    let change = match json::read::<UpdateReverseShareRequest>(request.into_body()).await {
        Ok(body) => match ReverseShareChange::parse(body) {
            Ok(change) => change,
            Err(error) => return failure(&error, request_id.as_ref()),
        },
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    match service.update(&caller, id, change).await {
        Ok(view) => json_response(StatusCode::OK, &view, request_id.as_ref()),
        Err(error) => failure(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    delete,
    path = "/api/v1/reverse-shares/{id}",
    tag = "reverse-shares",
    params(("id" = String, Path, description = "Reverse share UUIDv7")),
    responses(
        (status = 204, description = "The link stops working at once; its open upload sessions and unfinished uploads end, and every file received through it is deleted and released from the owner's quota."),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`REVERSE_SHARE_NOT_FOUND`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn delete_reverse_share(
    Extension(service): Extension<ReverseShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let Ok(id) = id.parse::<ReverseShareId>() else {
        return failure(&ReverseShareError::NotFound, request_id.as_ref());
    };
    match service.delete(&caller, id).await {
        Ok(()) => no_content(),
        Err(error) => failure(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    put,
    path = "/api/v1/reverse-shares/{id}/password",
    tag = "reverse-shares",
    params(("id" = String, Path, description = "Reverse share UUIDv7")),
    request_body(content = SetReverseSharePasswordRequest, content_type = "application/json"),
    responses(
        (status = 200, description = "The password is set; every open upload session ends.", body = ReverseShareView),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`REVERSE_SHARE_NOT_FOUND`.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn set_reverse_share_password(
    Extension(service): Extension<ReverseShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let Ok(id) = id.parse::<ReverseShareId>() else {
        return failure(&ReverseShareError::NotFound, request_id.as_ref());
    };
    let body = match json::read::<SetReverseSharePasswordRequest>(request.into_body()).await {
        Ok(body) => body,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    match service.set_password(&caller, id, Some(body.password)).await {
        Ok(view) => json_response(StatusCode::OK, &view, request_id.as_ref()),
        Err(error) => failure(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    delete,
    path = "/api/v1/reverse-shares/{id}/password",
    tag = "reverse-shares",
    params(("id" = String, Path, description = "Reverse share UUIDv7")),
    responses(
        (status = 200, description = "The password is removed; every open upload session ends.", body = ReverseShareView),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`REVERSE_SHARE_NOT_FOUND`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn remove_reverse_share_password(
    Extension(service): Extension<ReverseShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let Ok(id) = id.parse::<ReverseShareId>() else {
        return failure(&ReverseShareError::NotFound, request_id.as_ref());
    };
    match service.set_password(&caller, id, None).await {
        Ok(view) => json_response(StatusCode::OK, &view, request_id.as_ref()),
        Err(error) => failure(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/reverse-shares/{id}/files",
    tag = "reverse-shares",
    params(("id" = String, Path, description = "Reverse share UUIDv7")),
    responses(
        (status = 200, description = "Every file received through the link, newest first.", body = Vec<ReceivedFileView>),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`REVERSE_SHARE_NOT_FOUND`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn list_received_files(
    Extension(service): Extension<ReverseShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let Ok(id) = id.parse::<ReverseShareId>() else {
        return failure(&ReverseShareError::NotFound, request_id.as_ref());
    };
    match service.files(principal.user_id, id).await {
        Ok(files) => json_response(StatusCode::OK, &files, request_id.as_ref()),
        Err(error) => failure(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/reverse-shares/{id}/archive",
    tag = "reverse-shares",
    params(("id" = String, Path, description = "Reverse share UUIDv7")),
    responses(
        (status = 200, description = "Every received file as one ZIP archive (stored, not compressed), streamed with an exact `Content-Length`.",
            content((FileBytes = "application/zip")),
            headers(
                ("Content-Length" = i64, description = "The exact archive size."),
                ("Content-Disposition" = String, description = "`attachment` named after the link."),
            )),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`REVERSE_SHARE_NOT_FOUND`, or `FILE_NOT_FOUND` when the link holds no files.", body = ApiErrorBody),
        (status = 413, description = "`ARCHIVE_TOO_LARGE`: more files than the archive entry limit.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
        (status = 503, description = "`STORAGE_UNAVAILABLE` or `TRANSFER_BACKPRESSURE`.", body = ApiErrorBody),
    )
)]
async fn received_archive(
    Extension(service): Extension<ReverseShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let Ok(id) = id.parse::<ReverseShareId>() else {
        return failure(&ReverseShareError::NotFound, request_id.as_ref());
    };
    match service.archive(principal.user_id, id).await {
        Ok(archive) => archive_response(archive, request_id.as_ref()),
        Err(error) => failure(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/received-files/{id}/content",
    tag = "reverse-shares",
    params(("id" = String, Path, description = "Received file UUIDv7")),
    responses(
        (status = 200, description = "The whole file, with the same headers and rules as `GET /api/v1/files/{id}/content`.", content((FileBytes = "application/octet-stream"))),
        (status = 206, description = "The first satisfiable byte range.", content((FileBytes = "application/octet-stream"))),
        (status = 302, description = "S3 storage only: a presigned `GET`, as for My Files."),
        (status = 304, description = "`If-None-Match` matched."),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`FILE_NOT_FOUND`: unknown, deleted, or received through another user's link.", body = ApiErrorBody),
        (status = 416, description = "`RANGE_NOT_SATISFIABLE`.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR` for an unknown `disposition`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
        (status = 503, description = "`STORAGE_UNAVAILABLE` or `TRANSFER_BACKPRESSURE`.", body = ApiErrorBody),
    )
)]
async fn received_content(
    Extension(service): Extension<ReverseShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    RawQuery(raw_query): RawQuery,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let Ok(id) = id.parse::<ReceivedFileId>() else {
        return failure(&ReverseShareError::ReceivedNotFound, request_id.as_ref());
    };
    let disposition = match parse_disposition(raw_query.as_deref()) {
        Ok(disposition) => disposition,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    let delivery = service
        .content(principal.user_id, id, disposition, request.headers())
        .await;
    respond(delivery, request_id.as_ref())
}

#[utoipa::path(
    get,
    path = "/api/v1/received-files/{id}/preview",
    tag = "reverse-shares",
    params(("id" = String, Path, description = "Received file UUIDv7")),
    responses(
        (status = 200, description = "The file inline, with the same rules as `GET /api/v1/files/{id}/preview`.", content((FileBytes = "application/octet-stream"))),
        (status = 206, description = "The first satisfiable byte range.", content((FileBytes = "application/octet-stream"))),
        (status = 302, description = "S3 storage only: a presigned inline `GET` for media and PDF."),
        (status = 304, description = "`If-None-Match` matched."),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`FILE_NOT_FOUND`.", body = ApiErrorBody),
        (status = 415, description = "`PREVIEW_UNSUPPORTED`.", body = ApiErrorBody),
        (status = 416, description = "`RANGE_NOT_SATISFIABLE`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
        (status = 503, description = "`STORAGE_UNAVAILABLE` or `TRANSFER_BACKPRESSURE`.", body = ApiErrorBody),
    )
)]
async fn received_preview(
    Extension(service): Extension<ReverseShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let Ok(id) = id.parse::<ReceivedFileId>() else {
        return failure(&ReverseShareError::ReceivedNotFound, request_id.as_ref());
    };
    let delivery = service
        .preview(principal.user_id, id, request.headers())
        .await;
    respond(delivery, request_id.as_ref())
}

#[utoipa::path(
    delete,
    path = "/api/v1/received-files/{id}",
    tag = "reverse-shares",
    params(("id" = String, Path, description = "Received file UUIDv7")),
    responses(
        (status = 204, description = "The file is deleted and its bytes are released from the owner's quota."),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`FILE_NOT_FOUND`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn delete_received_file(
    Extension(service): Extension<ReverseShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let Ok(id) = id.parse::<ReceivedFileId>() else {
        return failure(&ReverseShareError::ReceivedNotFound, request_id.as_ref());
    };
    match service.delete_received(&caller, id).await {
        Ok(()) => no_content(),
        Err(error) => failure(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/received-files/{id}/copy",
    tag = "reverse-shares",
    params(("id" = String, Path, description = "Received file UUIDv7")),
    request_body(content = CopyReceivedFileRequest, content_type = "application/json"),
    responses(
        (status = 201, description = "An independent copy now exists in My Files; it is charged to the owner's quota. A sibling with the same name gives the copy a numbered name.", body = CopiedFileView),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`FILE_NOT_FOUND` or `FOLDER_NOT_FOUND`.", body = ApiErrorBody),
        (status = 409, description = "`FILE_NAME_CONFLICT`, `IDEMPOTENCY_KEY_CONFLICT` or `IDEMPOTENCY_REQUEST_IN_PROGRESS`.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
        (status = 503, description = "`STORAGE_UNAVAILABLE`.", body = ApiErrorBody),
        (status = 507, description = "`QUOTA_EXCEEDED`.", body = ApiErrorBody),
    )
)]
async fn copy_received_file(
    Extension(service): Extension<ReverseShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    idempotency: IdempotencyRequest,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let body = match json::read_value(request.into_body()).await {
        Ok(body) => body,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    let claim = match claim(&service, idempotency, &body).await {
        Ok(claim) => claim,
        Err(response) => return response,
    };
    let outcome = async {
        let id = id
            .parse::<ReceivedFileId>()
            .map_err(|_| ReverseShareError::ReceivedNotFound)?;
        let parsed =
            json::parse::<CopyReceivedFileRequest>(body).map_err(ReverseShareError::Api)?;
        let folder = parsed
            .folder_id
            .map(|raw| raw.parse::<FolderId>())
            .transpose()
            .map_err(|_| ReverseShareError::FolderNotFound)?;
        service.copy_received(&caller, id, folder, &claim).await
    }
    .await;
    match outcome {
        Ok(view) => json_response(StatusCode::CREATED, &view, request_id.as_ref()),
        Err(error) => {
            release(&service, claim).await;
            failure(&error, request_id.as_ref())
        }
    }
}

async fn claim(
    service: &ReverseShareService,
    idempotency: IdempotencyRequest,
    body: &serde_json::Value,
) -> Result<Claim, Response> {
    match service.idempotency().claim(idempotency, body).await {
        Ok(Admission::Execute(claim)) => Ok(claim),
        Ok(Admission::Replay(mut response)) => {
            response.headers_mut().insert(CACHE_CONTROL, NO_STORE);
            Err(response)
        }
        Err(rejection) => Err(rejection.into_response()),
    }
}

fn archive_response(archive: ReceivedArchive, request_id: Option<&RequestId>) -> Response {
    let disposition = ContentDisposition::attachment(&archive.filename);
    let mut response = Response::new(Body::empty());
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, ZIP);
    headers.insert(CONTENT_DISPOSITION, disposition.to_header_value());
    headers.insert(CONTENT_LENGTH, HeaderValue::from(archive.prepared.length()));
    headers.insert(CACHE_CONTROL, NO_STORE);
    headers.insert(X_CONTENT_TYPE_OPTIONS, NOSNIFF);
    *response.body_mut() = archive
        .prepared
        .into_body(request_id.map(RequestId::as_str));
    response
}

#[utoipa::path(
    get,
    path = "/api/v1/reverse-shares/{id}/invites",
    tag = "reverse-shares",
    params(("id" = String, Path, description = "Reverse share UUIDv7")),
    responses(
        (status = 200, description = "The invited addresses, oldest first, each with its last invitation mail.", body = Vec<ReverseShareInviteView>),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`REVERSE_SHARE_NOT_FOUND`, including another user's link.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn list_reverse_share_invites(
    Extension(service): Extension<ReverseShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let Ok(id) = id.parse::<ReverseShareId>() else {
        return failure(&ReverseShareError::NotFound, request_id.as_ref());
    };
    match service.invites(principal.user_id, id).await {
        Ok(invites) => json_response(StatusCode::OK, &invites, request_id.as_ref()),
        Err(error) => failure(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/reverse-shares/{id}/invites",
    tag = "reverse-shares",
    params(("id" = String, Path, description = "Reverse share UUIDv7")),
    request_body(
        content = InviteToReverseShareRequest,
        content_type = "application/json",
        description = "New addresses are stored and mailed. An address already invited is mailed again only when its last mail is more than 15 minutes old; otherwise it is left as it is, without an error. Without a configured mail server the addresses are stored as `skipped_no_smtp`. The mail names the link and its expiry and says whether a password is needed; it never holds the password or a message from the sender."
    ),
    responses(
        (status = 200, description = "Every invited address of the link after the call.", body = Vec<ReverseShareInviteView>),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`REVERSE_SHARE_NOT_FOUND`.", body = ApiErrorBody),
        (status = 409, description = "`REVERSE_SHARE_LIMIT_REACHED` with `details.limit` when the link takes no more files or bytes.", body = ApiErrorBody),
        (status = 410, description = "`REVERSE_SHARE_INACTIVE` (turned off or suspended) or `REVERSE_SHARE_EXPIRED`: the link takes no uploads, so nobody is mailed.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR` on `emails`: empty, an invalid address, or more than 20 invited addresses on the link.", body = ApiErrorBody),
        (status = 429, description = "Rate limited. `RATE_LIMITED` with `details.scope` `link_mail.user_hourly` and a `Retry-After` header when the mails would exceed 50 link mails in an hour; nothing is stored.", body = ApiErrorBody),
    )
)]
async fn invite_to_reverse_share(
    Extension(service): Extension<ReverseShareService>,
    Authenticated(principal): Authenticated,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let Ok(id) = id.parse::<ReverseShareId>() else {
        return failure(&ReverseShareError::NotFound, request_id.as_ref());
    };
    let emails = match json::read::<InviteToReverseShareRequest>(request.into_body()).await {
        Ok(body) => match body.addresses() {
            Ok(emails) => emails,
            Err(error) => return failure(&error, request_id.as_ref()),
        },
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    match service.invite(&caller, id, emails).await {
        Ok(invites) => json_response(StatusCode::OK, &invites, request_id.as_ref()),
        Err(error) => failure(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/reverse-shares/{id}/invites/{inviteId}/resend",
    tag = "reverse-shares",
    params(
        ("id" = String, Path, description = "Reverse share UUIDv7"),
        ("inviteId" = String, Path, description = "Invite id, from the invite list")
    ),
    responses(
        (status = 200, description = "The invitation is queued again (`lastSendState` `pending`), or recorded as `skipped_no_smtp` when no mail server is configured.", body = ReverseShareInviteView),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`REVERSE_SHARE_NOT_FOUND`, or `NOT_FOUND` when the address is not invited to this link.", body = ApiErrorBody),
        (status = 409, description = "`REVERSE_SHARE_LIMIT_REACHED` with `details.limit`.", body = ApiErrorBody),
        (status = 410, description = "`REVERSE_SHARE_INACTIVE` or `REVERSE_SHARE_EXPIRED`.", body = ApiErrorBody),
        (status = 429, description = "`RATE_LIMITED` with a `Retry-After` header: `details.scope` is `link_mail.recipient_cooldown` when this address was mailed less than 15 minutes ago, `link_mail.user_hourly` when the caller already queued 50 link mails in the last hour. Also the general rate limit.", body = ApiErrorBody),
    )
)]
async fn resend_reverse_share_invite(
    Extension(service): Extension<ReverseShareService>,
    Authenticated(principal): Authenticated,
    Path((id, invite)): Path<(String, String)>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let Ok(id) = id.parse::<ReverseShareId>() else {
        return failure(&ReverseShareError::NotFound, request_id.as_ref());
    };
    let Ok(invite) = invite.parse::<ReverseShareInviteId>() else {
        return failure(&ReverseShareError::InviteNotFound, request_id.as_ref());
    };
    match service.resend_invite(&caller, id, invite).await {
        Ok(view) => json_response(StatusCode::OK, &view, request_id.as_ref()),
        Err(error) => failure(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    delete,
    path = "/api/v1/reverse-shares/{id}/invites/{inviteId}",
    tag = "reverse-shares",
    params(
        ("id" = String, Path, description = "Reverse share UUIDv7"),
        ("inviteId" = String, Path, description = "Invite id, from the invite list")
    ),
    responses(
        (status = 204, description = "The address is removed; a mail to it that is still queued is not sent. The link itself keeps working."),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed, or the session is restricted.", body = ApiErrorBody),
        (status = 404, description = "`REVERSE_SHARE_NOT_FOUND`, or `NOT_FOUND` when the address is not invited to this link.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn delete_reverse_share_invite(
    Extension(service): Extension<ReverseShareService>,
    Authenticated(principal): Authenticated,
    Path((id, invite)): Path<(String, String)>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let caller = caller(principal.user_id, &principal.username, &request);
    let Ok(id) = id.parse::<ReverseShareId>() else {
        return failure(&ReverseShareError::NotFound, request_id.as_ref());
    };
    let Ok(invite) = invite.parse::<ReverseShareInviteId>() else {
        return failure(&ReverseShareError::InviteNotFound, request_id.as_ref());
    };
    match service.delete_invite(&caller, id, invite).await {
        Ok(()) => no_content(),
        Err(error) => failure(&error, request_id.as_ref()),
    }
}

fn no_content() -> Response {
    (StatusCode::NO_CONTENT, [(CACHE_CONTROL, NO_STORE)]).into_response()
}

async fn release(service: &ReverseShareService, claim: Claim) {
    if let Err(error) = service.idempotency().release(claim).await {
        tracing::error!(
            kind = error.kind(),
            "reverse share idempotency claim could not be released"
        );
    }
}

pub(super) fn failure(error: &ReverseShareError, request_id: Option<&RequestId>) -> Response {
    let api_error = error.api_error();
    if api_error.status().is_server_error() {
        tracing::error!(kind = error.kind(), "reverse share request failed");
    }
    let mut response = tag_error(api_error, request_id).into_response();
    response.headers_mut().insert(CACHE_CONTROL, NO_STORE);
    let retry_after = match error {
        ReverseShareError::FailureBudget { retry_after } => Some(*retry_after),
        ReverseShareError::MailLimited(limit) => Some(limit.retry_after),
        _ => None,
    };
    if let Some(retry_after) = retry_after {
        response
            .headers_mut()
            .insert(http::header::RETRY_AFTER, HeaderValue::from(retry_after));
    }
    response
}

pub(super) fn json_response<T: serde::Serialize>(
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
