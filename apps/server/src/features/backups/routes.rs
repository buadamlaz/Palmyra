use std::fs::File;
use std::io::{self, Read};

use axum::body::Body;
use axum::extract::{Extension, Path, Request};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS,
};
use http::{HeaderValue, StatusCode};
use serde::Serialize;
use utoipa_axum::routes;

use super::model::{BackupOverview, BackupSchedule, BackupView};
use super::service::{BackupError, BackupService, Requester};
use crate::app::auth_class::AuthClass;
use crate::app::router::{
    BytePath, Deadline, RateLimitClass, RequestBody, ResponseEncoding, RoutePolicy, Routes,
    Transport,
};
use crate::app::state::AppState;
use crate::domain::content_disposition::ContentDisposition;
use crate::features::auth::sessions::routes::client_metadata;
use crate::infra::http::error::{ApiError, ApiErrorBody, JSON_CONTENT_TYPE};
use crate::infra::http::extractors::Admin;
use crate::infra::http::json;
use crate::infra::http::request_id::{tag_error, RequestId};

const READ_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::Admin,
    RateLimitClass::Read,
    Transport::ControlPlane,
);

const WRITE_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::Admin,
    RateLimitClass::AdminWrite,
    Transport::ControlPlane,
);

/// A backup carries the instance key: handing one out or deleting one needs
/// a recent sign-in.
const SENSITIVE_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::AdminRecentAuth,
    RateLimitClass::AdminWrite,
    Transport::ControlPlane,
);

const DOWNLOAD_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::AdminRecentAuth,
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
const CHUNK_BYTES: usize = 256 * 1024;

#[derive(utoipa::ToSchema)]
#[schema(value_type = String, format = Binary)]
#[allow(dead_code, reason = "the type only names the binary response schema")]
pub(crate) struct BackupBytes(Vec<u8>);

pub fn routes() -> Routes<AppState> {
    Routes::new()
        .route(READ_ROUTE, routes!(get_backups))
        .route(WRITE_ROUTE, routes!(create_backup))
        .route(WRITE_ROUTE, routes!(put_schedule))
        .route(SENSITIVE_ROUTE, routes!(check_backup))
        .route(SENSITIVE_ROUTE, routes!(delete_backup))
        .route(DOWNLOAD_ROUTE, routes!(download_backup))
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/backups",
    tag = "admin-settings",
    responses(
        (status = 200, description = "The automatic backup schedule and every backup in the data directory's `backups` folder, newest first.", body = BackupOverview),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn get_backups(
    Extension(service): Extension<BackupService>,
    Admin(_admin): Admin,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    match service.overview().await {
        Ok(overview) => json_response(StatusCode::OK, &overview, request_id.as_ref()),
        Err(error) => backup_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/backups",
    tag = "admin-settings",
    responses(
        (status = 201, description = "A backup was taken now: a consistent copy of the database (SQLite `VACUUM INTO`, taken while the server keeps serving) and `instance.key`, in one ZIP. It is never deleted by the schedule's retention. Audited as `BACKUP_CREATED`. A backup already running finishes first.", body = BackupView),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required, or the CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn create_backup(
    Extension(service): Extension<BackupService>,
    Admin(admin): Admin,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let client = client_metadata(&request);
    // The backup finishes even when the request is dropped, so no half-written
    // snapshot is left behind.
    let task = tokio::spawn(async move { service.create(Requester::Admin(&admin, &client)).await });
    match task.await {
        Ok(Ok(view)) => json_response(StatusCode::CREATED, &view, request_id.as_ref()),
        Ok(Err(error)) => backup_error(&error, request_id.as_ref()),
        Err(_) => tag_error(ApiError::internal(), request_id.as_ref()).into_response(),
    }
}

#[utoipa::path(
    put,
    path = "/api/v1/admin/backups/schedule",
    tag = "admin-settings",
    request_body(
        content = BackupSchedule,
        content_type = "application/json",
        description = "`frequency` is `off`, `daily`, `weekly` or `monthly` (30 days); `keepCount` (1–100) is how many automatic backups are kept. A changed schedule is audited as `BACKUP_SCHEDULE_CHANGED`, and automatic backups beyond a smaller count are deleted at once."
    ),
    responses(
        (status = 200, description = "The schedule after the change.", body = BackupSchedule),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required, or the CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR` (`details.fields`) for an unknown frequency, a count outside 1–100, or an unknown member.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn put_schedule(
    Extension(service): Extension<BackupService>,
    Admin(admin): Admin,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let client = client_metadata(&request);
    let body = match json::read_value(request.into_body()).await {
        Ok(body) => body,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    let Ok(next) = serde_json::from_value::<BackupSchedule>(body) else {
        return tag_error(
            ApiError::validation(["frequency", "keepCount"]),
            request_id.as_ref(),
        )
        .into_response();
    };
    match service.set_schedule(&admin, &client, next).await {
        Ok(schedule) => json_response(StatusCode::OK, &schedule, request_id.as_ref()),
        Err(error) => backup_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/backups/{name}/check",
    tag = "admin-settings",
    params(("name" = String, Path, description = "The backup's file name")),
    responses(
        (status = 204, description = "The backup exists and the session's recent sign-in is current, so the download that follows is not refused. Nothing is changed."),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role or recent authentication (`AUTH_RECENT_AUTH_REQUIRED`) required, or the CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 404, description = "`NOT_FOUND`: no backup has this name.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn check_backup(
    Extension(service): Extension<BackupService>,
    Admin(_admin): Admin,
    Path(name): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    match service.find(&name).await {
        Ok(_) => (StatusCode::NO_CONTENT, [(CACHE_CONTROL, NO_STORE)]).into_response(),
        Err(error) => backup_error(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/backups/{name}",
    tag = "admin-settings",
    params(("name" = String, Path, description = "The backup's file name")),
    responses(
        (status = 200, description = "The backup ZIP as an attachment: `palmyra.db` and `instance.key`. Audited as `BACKUP_DOWNLOADED`.", body = BackupBytes, content_type = "application/zip"),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role or recent authentication (`AUTH_RECENT_AUTH_REQUIRED`) required.", body = ApiErrorBody),
        (status = 404, description = "`NOT_FOUND`: no backup has this name.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn download_backup(
    Extension(service): Extension<BackupService>,
    Admin(admin): Admin,
    Path(name): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let client = client_metadata(&request);
    let (file, size, name) = match service.open(&admin, &client, &name).await {
        Ok(opened) => opened,
        Err(error) => return backup_error(&error, request_id.as_ref()),
    };
    let mut response = Response::new(file_body(file));
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, ZIP);
    headers.insert(CONTENT_LENGTH, HeaderValue::from(size));
    headers.insert(
        CONTENT_DISPOSITION,
        ContentDisposition::attachment(name.as_str()).to_header_value(),
    );
    headers.insert(CACHE_CONTROL, NO_STORE);
    headers.insert(X_CONTENT_TYPE_OPTIONS, NOSNIFF);
    response
}

#[utoipa::path(
    delete,
    path = "/api/v1/admin/backups/{name}",
    tag = "admin-settings",
    params(("name" = String, Path, description = "The backup's file name")),
    responses(
        (status = 204, description = "The backup was deleted and `BACKUP_DELETED` was audited."),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role or recent authentication (`AUTH_RECENT_AUTH_REQUIRED`) required, or the CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 404, description = "`NOT_FOUND`: no backup has this name.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn delete_backup(
    Extension(service): Extension<BackupService>,
    Admin(admin): Admin,
    Path(name): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let client = client_metadata(&request);
    match service.delete(&admin, &client, &name).await {
        Ok(()) => (StatusCode::NO_CONTENT, [(CACHE_CONTROL, NO_STORE)]).into_response(),
        Err(error) => backup_error(&error, request_id.as_ref()),
    }
}

/// Streams a file through a bounded buffer, each read off the runtime.
fn file_body(file: File) -> Body {
    Body::from_stream(futures_util::stream::unfold(
        Some(file),
        |state| async move {
            let mut file = state?;
            let read = tokio::task::spawn_blocking(move || {
                let mut chunk = vec![0_u8; CHUNK_BYTES];
                let read = file.read(&mut chunk)?;
                chunk.truncate(read);
                Ok::<_, io::Error>((file, chunk))
            })
            .await;
            match read {
                Ok(Ok((_, chunk))) if chunk.is_empty() => None,
                Ok(Ok((file, chunk))) => Some((Ok(Bytes::from(chunk)), Some(file))),
                Ok(Err(error)) => Some((Err(error), None)),
                Err(_) => Some((Err(io::Error::other("the backup read task stopped")), None)),
            }
        },
    ))
}

fn backup_error(error: &BackupError, request_id: Option<&RequestId>) -> Response {
    let api_error = error.api_error();
    if api_error.status().is_server_error() {
        tracing::error!(kind = error.kind(), %error, "backup request failed");
    }
    tag_error(api_error, request_id).into_response()
}

fn json_response<T: Serialize>(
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
