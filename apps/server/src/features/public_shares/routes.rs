use axum::body::Body;
use axum::extract::{Extension, Path, RawQuery, Request};
use axum::response::{IntoResponse, Response};
use http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE, RETRY_AFTER,
    X_CONTENT_TYPE_OPTIONS,
};
use http::{HeaderValue, StatusCode};
use http_body_util::BodyExt;
use utoipa::openapi::path::{Parameter, ParameterBuilder, ParameterIn};
use utoipa::openapi::schema::{ObjectBuilder, Type};
use utoipa::openapi::Required;
use utoipa_axum::routes;

use crate::app::auth_class::AuthClass;
use crate::app::openapi::with_query_parameters;
use crate::app::router::{
    BytePath, Deadline, RateLimitClass, RequestBody, ResponseEncoding, RoutePolicy, Routes,
    Transport,
};
use crate::app::state::AppState;
use crate::domain::content_disposition::ContentDisposition;
use crate::features::auth::sessions::routes::client_metadata;
use crate::features::downloads::routes::{disposition_parameters, respond, FileBytes};
use crate::features::downloads::{parse_disposition, DownloadError};
use crate::infra::http::error::{ApiError, ApiErrorBody, JSON_CONTENT_TYPE};
use crate::infra::http::json;
use crate::infra::http::request_id::{tag_error, RequestId};

use super::error::PublicShareError;
use super::model::{
    ArchiveSelection, AuthorizeShareRequest, PublicShare, PublicShareListing, MAX_ARCHIVE_IDS,
    MAX_PASSWORD_BYTES,
};
use super::service::{ContentMode, PublicArchive, PublicShareService};

const META_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::Public,
    RateLimitClass::PublicRead,
    Transport::ControlPlane,
);

const AUTHORIZE_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::Public,
    RateLimitClass::PublicPassword,
    Transport::ControlPlane,
);

const LISTING_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::PublicGrant,
    RateLimitClass::PublicRead,
    Transport::ControlPlane,
);

const CONTENT_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::PublicGrant,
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
const FOLDER_PARAM: &str = "folder";
const FILES_PARAM: &str = "files";
const FOLDERS_PARAM: &str = "folders";

pub fn routes() -> Routes<AppState> {
    Routes::new()
        .route(META_ROUTE, routes!(public_share))
        .route(AUTHORIZE_ROUTE, routes!(authorize_share))
        .route(
            LISTING_ROUTE,
            with_query_parameters(routes!(public_share_items), &folder_parameters()),
        )
        .route(
            CONTENT_ROUTE,
            with_query_parameters(routes!(public_share_content), &disposition_parameters()),
        )
        .route(CONTENT_ROUTE, routes!(public_share_preview))
        .route(
            CONTENT_ROUTE,
            with_query_parameters(routes!(public_share_archive), &archive_parameters()),
        )
}

fn archive_parameters() -> Vec<Parameter> {
    let list = |name: &str, description: &str| {
        ParameterBuilder::new()
            .name(name)
            .parameter_in(ParameterIn::Query)
            .required(Required::False)
            .description(Some(description))
            .schema(Some(ObjectBuilder::new().schema_type(Type::String)))
            .build()
    };
    vec![
        list(
            FILES_PARAM,
            "Comma-separated ids of files of the share, from listings. With `folders` absent too, the archive holds the whole share.",
        ),
        list(
            FOLDERS_PARAM,
            "Comma-separated ids of folders of the share, from listings; each is archived with everything below it. At most 1000 ids in `files` and `folders` together.",
        ),
    ]
}

fn folder_parameters() -> Vec<Parameter> {
    vec![ParameterBuilder::new()
        .name(FOLDER_PARAM)
        .parameter_in(ParameterIn::Query)
        .required(Required::False)
        .description(Some(
            "A folder of the share, from an earlier listing. Absent lists the share's root items.",
        ))
        .schema(Some(ObjectBuilder::new().schema_type(Type::String)))
        .build()]
}

#[utoipa::path(
    get,
    path = "/api/v1/public/shares/{alias}",
    tag = "public-shares",
    params(("alias" = String, Path, description = "The link segment, matched case-insensitively")),
    responses(
        (status = 200, description = "What the public page shows before and after authorization. `ownerName` is present only when the owner chose to show it. Never carries internal ids or storage details.", body = PublicShare),
        (status = 404, description = "`SHARE_NOT_AVAILABLE`: one answer for an unknown, inactive, suspended or expired share, a share whose limits are reached (unless the request holds a grant for it), and a share whose owner is deactivated.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn public_share(
    Extension(service): Extension<PublicShareService>,
    Path(alias): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    match service.meta(&alias, request.headers()).await {
        Ok(share) => json_response(&share, request_id.as_ref()),
        Err(error) => failure(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/public/shares/{alias}/authorize",
    tag = "public-shares",
    params(("alias" = String, Path, description = "The link segment, matched case-insensitively")),
    request_body(
        content = AuthorizeShareRequest,
        content_type = "application/json",
        description = "Optional: a share without a password is authorized with no body at all."
    ),
    responses(
        (status = 204, description = "A grant for this share only is set as the HttpOnly cookie `palmyra_share_{sharePublicId}`, valid for 12 hours or until the share expires, whichever is first.",
            headers(("Set-Cookie" = String, description = "The grant cookie: HttpOnly, SameSite=Lax, Path=/, Secure on an HTTPS deployment."))),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "`SHARE_PASSWORD_INVALID`: the share has a password and it is missing or wrong.", body = ApiErrorBody),
        (status = 403, description = "The origin is not allowed.", body = ApiErrorBody),
        (status = 404, description = "`SHARE_NOT_AVAILABLE`, also when the view or download limit is reached: no new grant is issued then.", body = ApiErrorBody),
        (status = 415, description = "A body that is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR`: an unknown member, or a password longer than 256 bytes.", body = ApiErrorBody),
        (status = 429, description = "`RATE_LIMITED`: this client had 5 wrong passwords in the last 15 minutes (refused until the window ends), or the share had 20 wrong passwords from all clients in the last hour, after which it takes one attempt every 3 seconds. `Retry-After` says when to try again.", body = ApiErrorBody,
            headers(("Retry-After" = i64, description = "Seconds to wait."))),
    )
)]
async fn authorize_share(
    Extension(service): Extension<PublicShareService>,
    Path(alias): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let client = client_metadata(&request);
    let password = match read_password(request.into_body()).await {
        Ok(password) => password,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    let issued = match service.authorize(&alias, password, &client).await {
        Ok(issued) => issued,
        Err(error) => return failure(&error, request_id.as_ref()),
    };
    let mut response = Response::new(Body::empty());
    *response.status_mut() = StatusCode::NO_CONTENT;
    response.headers_mut().insert(CACHE_CONTROL, NO_STORE);
    if service
        .cookie_policy()
        .append_share_grant(
            response.headers_mut(),
            &issued.cookie_name,
            &issued.token,
            issued.max_age_seconds,
        )
        .is_err()
    {
        return tag_error(ApiError::internal(), request_id.as_ref()).into_response();
    }
    response
}

async fn read_password(body: Body) -> Result<Option<String>, ApiError> {
    let bytes = body
        .collect()
        .await
        .map_err(|_| ApiError::invalid_json())?
        .to_bytes();
    if bytes.is_empty() {
        return Ok(None);
    }
    let value = serde_json::from_slice(&bytes).map_err(|_| ApiError::invalid_json())?;
    let parsed = json::parse::<AuthorizeShareRequest>(value)?;
    match parsed.password {
        Some(password) if password.len() > MAX_PASSWORD_BYTES => {
            Err(ApiError::validation(["password"]))
        }
        password => Ok(password),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/public/shares/{alias}/items",
    tag = "public-shares",
    params(("alias" = String, Path, description = "The link segment, matched case-insensitively")),
    security(("shareGrant" = [])),
    responses(
        (status = 200, description = "The share's root items, or the children of one of its folders. A listing counts as one view of the share at most once per grant every 30 minutes; once the view limit is reached an existing grant is still served.", body = PublicShareListing),
        (status = 401, description = "`SHARE_GRANT_REQUIRED`: no valid grant cookie for this share; call `authorize` first.", body = ApiErrorBody),
        (status = 404, description = "`SHARE_NOT_AVAILABLE`, or `FOLDER_NOT_FOUND` when `folder` is not a folder of this share.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR` for an unknown or repeated query parameter.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn public_share_items(
    Extension(service): Extension<PublicShareService>,
    Path(alias): Path<String>,
    RawQuery(raw_query): RawQuery,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let folder = match folder_query(raw_query.as_deref()) {
        Ok(folder) => folder,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    let client = client_metadata(&request);
    match service
        .listing(&alias, folder.as_deref(), request.headers(), &client)
        .await
    {
        Ok(listing) => json_response(&listing, request_id.as_ref()),
        Err(error) => failure(&error, request_id.as_ref()),
    }
}

fn folder_query(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    let mut folder = None;
    for (name, value) in url::form_urlencoded::parse(raw.unwrap_or_default().as_bytes()) {
        if name != FOLDER_PARAM || folder.is_some() {
            return Err(ApiError::validation([FOLDER_PARAM]));
        }
        folder = Some(value.into_owned());
    }
    Ok(folder)
}

#[utoipa::path(
    get,
    path = "/api/v1/public/shares/{alias}/files/{fileId}/content",
    tag = "public-shares",
    params(
        ("alias" = String, Path, description = "The link segment, matched case-insensitively"),
        ("fileId" = String, Path, description = "A file of the share, from a listing")
    ),
    security(("shareGrant" = [])),
    responses(
        (status = 200, description = "The whole file, with the same headers as `GET /api/v1/files/{id}/content`. The first download of a file under one grant counts one download of the share; later requests for the same file under that grant, such as resumed ranges, are not counted again.",
            content((FileBytes = "application/octet-stream"))),
        (status = 206, description = "A byte range, as for `GET /api/v1/files/{id}/content`.",
            content((FileBytes = "application/octet-stream"))),
        (status = 302, description = "S3 storage only: a presigned `GET` valid for 300 seconds, as for `GET /api/v1/files/{id}/content`.",
            headers(("Location" = String, description = "The short-lived presigned URL."))),
        (status = 304, description = "`If-None-Match` matched; evaluated only after the share, the grant and the file are authorized."),
        (status = 401, description = "`SHARE_GRANT_REQUIRED`.", body = ApiErrorBody),
        (status = 404, description = "`SHARE_NOT_AVAILABLE` (also when the download limit is reached for a file not yet downloaded under this grant), or `FILE_NOT_FOUND` when the file is not part of this share.", body = ApiErrorBody),
        (status = 416, description = "`RANGE_NOT_SATISFIABLE`.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR` for a `disposition` other than `attachment` or `inline`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
        (status = 500, description = "`INTERNAL_ERROR` or a storage consistency error.", body = ApiErrorBody),
        (status = 502, description = "`STORAGE_OBJECT_MISSING` or `STORAGE_UPSTREAM_ERROR`.", body = ApiErrorBody),
        (status = 503, description = "`STORAGE_UNAVAILABLE` or `TRANSFER_BACKPRESSURE` (with `Retry-After`).", body = ApiErrorBody),
    )
)]
async fn public_share_content(
    Extension(service): Extension<PublicShareService>,
    Path((alias, file)): Path<(String, String)>,
    RawQuery(raw_query): RawQuery,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let disposition = match parse_disposition(raw_query.as_deref()) {
        Ok(disposition) => disposition,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    let client = client_metadata(&request);
    let delivery = service
        .content(
            &alias,
            &file,
            ContentMode::Download(disposition),
            request.headers(),
            &client,
        )
        .await;
    deliver(delivery, request_id.as_ref())
}

#[utoipa::path(
    get,
    path = "/api/v1/public/shares/{alias}/files/{fileId}/preview",
    tag = "public-shares",
    params(
        ("alias" = String, Path, description = "The link segment, matched case-insensitively"),
        ("fileId" = String, Path, description = "A file of the share, from a listing")
    ),
    security(("shareGrant" = [])),
    responses(
        (status = 200, description = "The file inline, with the same type allowlist and limits as `GET /api/v1/files/{id}/preview`. A preview and a download of the same file under one grant count one download together.",
            content((FileBytes = "application/octet-stream"))),
        (status = 206, description = "A byte range, as for `GET /api/v1/files/{id}/preview`.",
            content((FileBytes = "application/octet-stream"))),
        (status = 302, description = "S3 storage only, as for `GET /api/v1/files/{id}/preview`.",
            headers(("Location" = String, description = "The short-lived presigned URL."))),
        (status = 304, description = "`If-None-Match` matched; evaluated only after authorization."),
        (status = 401, description = "`SHARE_GRANT_REQUIRED`.", body = ApiErrorBody),
        (status = 404, description = "`SHARE_NOT_AVAILABLE` or `FILE_NOT_FOUND`.", body = ApiErrorBody),
        (status = 413, description = "`PREVIEW_TOO_LARGE`.", body = ApiErrorBody),
        (status = 415, description = "`PREVIEW_UNSUPPORTED`; not counted as a download.", body = ApiErrorBody),
        (status = 416, description = "`RANGE_NOT_SATISFIABLE`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
        (status = 500, description = "`INTERNAL_ERROR` or a storage consistency error.", body = ApiErrorBody),
        (status = 502, description = "`STORAGE_OBJECT_MISSING` or `STORAGE_UPSTREAM_ERROR`.", body = ApiErrorBody),
        (status = 503, description = "`STORAGE_UNAVAILABLE` or `TRANSFER_BACKPRESSURE` (with `Retry-After`).", body = ApiErrorBody),
    )
)]
async fn public_share_preview(
    Extension(service): Extension<PublicShareService>,
    Path((alias, file)): Path<(String, String)>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let client = client_metadata(&request);
    let delivery = service
        .content(
            &alias,
            &file,
            ContentMode::Preview,
            request.headers(),
            &client,
        )
        .await;
    deliver(delivery, request_id.as_ref())
}

#[utoipa::path(
    get,
    path = "/api/v1/public/shares/{alias}/archive",
    tag = "public-shares",
    params(("alias" = String, Path, description = "The link segment, matched case-insensitively")),
    security(("shareGrant" = [])),
    responses(
        (status = 200, description = "A ZIP64 archive, stored without compression, streamed with an exact `Content-Length`. Folders become directories holding everything below them that is not being deleted; names are made safe to extract and collisions within a directory are renamed (`name (1).ext`). An item that lies inside another selected folder is written once, inside it. Every file in the archive that this grant has not downloaded yet counts one download of the share, all at once and only if all of them fit the download limit. The response is never cached.",
            content((FileBytes = "application/zip")),
            headers(
                ("Content-Length" = i64, description = "The exact size of the archive in bytes."),
                ("Content-Disposition" = String, description = "`attachment`, named after the single selected folder, else the share's name, else its alias, with `.zip`; RFC 6266 with an ASCII `filename` fallback and an RFC 5987 `filename*`."),
                ("Cache-Control" = String, description = "`no-store`."),
            )),
        (status = 401, description = "`SHARE_GRANT_REQUIRED`.", body = ApiErrorBody),
        (status = 404, description = "`SHARE_NOT_AVAILABLE` (also when the files not yet downloaded under this grant would pass the download limit), or `FILE_NOT_FOUND` / `FOLDER_NOT_FOUND` when an id is not part of this share.", body = ApiErrorBody),
        (status = 413, description = "`ARCHIVE_TOO_LARGE`: the archive would hold more files and folders than the server allows; `details.maxEntries` is the limit. Nothing is counted.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR` for an unknown or repeated query parameter, or more than 1000 ids.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
        (status = 500, description = "`INTERNAL_ERROR` or a storage consistency error.", body = ApiErrorBody),
        (status = 503, description = "`TRANSFER_BACKPRESSURE` (with `Retry-After`) while every download slot is busy; nothing is counted.", body = ApiErrorBody),
    )
)]
async fn public_share_archive(
    Extension(service): Extension<PublicShareService>,
    Path(alias): Path<String>,
    RawQuery(raw_query): RawQuery,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let selection = match archive_query(raw_query.as_deref()) {
        Ok(selection) => selection,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    let client = client_metadata(&request);
    match service
        .archive(&alias, selection, request.headers(), &client)
        .await
    {
        Ok(Ok(archive)) => archive_response(archive, request_id.as_ref()),
        Ok(Err(error)) => respond(Err(error), request_id.as_ref()),
        Err(error) => failure(&error, request_id.as_ref()),
    }
}

fn archive_query(raw: Option<&str>) -> Result<ArchiveSelection, ApiError> {
    let mut files = None;
    let mut folders = None;
    for (name, value) in url::form_urlencoded::parse(raw.unwrap_or_default().as_bytes()) {
        let slot = match name.as_ref() {
            FILES_PARAM => &mut files,
            FOLDERS_PARAM => &mut folders,
            _ => return Err(ApiError::validation([FILES_PARAM, FOLDERS_PARAM])),
        };
        if slot.is_some() {
            return Err(ApiError::validation([if name == FILES_PARAM {
                FILES_PARAM
            } else {
                FOLDERS_PARAM
            }]));
        }
        *slot = Some(id_list(&value));
    }
    let selection = ArchiveSelection {
        files: files.unwrap_or_default(),
        folders: folders.unwrap_or_default(),
    };
    if selection.files.len() + selection.folders.len() > MAX_ARCHIVE_IDS {
        return Err(ApiError::validation([FILES_PARAM, FOLDERS_PARAM]));
    }
    Ok(selection)
}

fn id_list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .collect()
}

fn archive_response(archive: PublicArchive, request_id: Option<&RequestId>) -> Response {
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

fn deliver(
    delivery: Result<Result<crate::features::downloads::Delivery, DownloadError>, PublicShareError>,
    request_id: Option<&RequestId>,
) -> Response {
    match delivery {
        Ok(delivery) => respond(delivery, request_id),
        Err(error) => failure(&error, request_id),
    }
}

fn failure(error: &PublicShareError, request_id: Option<&RequestId>) -> Response {
    let api_error = error.api_error();
    if api_error.status().is_server_error() {
        tracing::error!(kind = error.kind(), "public share request failed");
    }
    let mut response = tag_error(api_error, request_id).into_response();
    response.headers_mut().insert(CACHE_CONTROL, NO_STORE);
    if let PublicShareError::FailureBudget { retry_after } = error {
        response
            .headers_mut()
            .insert(RETRY_AFTER, HeaderValue::from(*retry_after));
    }
    response
}

fn json_response<T: serde::Serialize>(body: &T, request_id: Option<&RequestId>) -> Response {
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
