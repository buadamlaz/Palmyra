use axum::body::Body;
use axum::extract::{Extension, Path, Request};
use axum::response::{IntoResponse, Response};
use http::header::CACHE_CONTROL;
use http::StatusCode;
use http_body_util::BodyExt;
use utoipa_axum::routes;

use crate::app::auth_class::AuthClass;
use crate::app::router::{
    BytePath, Deadline, RateLimitClass, RequestBody, ResponseEncoding, RoutePolicy, Routes,
    Transport,
};
use crate::app::state::AppState;
use crate::features::audit::model::ClientMetadata;
use crate::features::auth::sessions::routes::client_metadata;
use crate::features::captcha::{CaptchaCheck, CaptchaForm, CaptchaService};
use crate::features::transfers::cancel::TransferCaller;
use crate::features::transfers::model::{TransferSessionId, TransferSessionView};
use crate::features::transfers::tus::routes as tus;
use crate::features::transfers::tus::TusService;
use crate::infra::http::csrf::RequestContent;
use crate::infra::http::error::{ApiError, ApiErrorBody};
use crate::infra::http::json::{self, JsonRequest};
use crate::infra::http::request_id::{tag_error, RequestId};

use super::error::ReverseShareError;
use super::model::{
    cookie_name, CreateReverseShareTransferRequest, PublicReverseShare, StartUploadSessionRequest,
    UploadSessionView,
};
use super::public::{Opened, PublicReverseShareService};
use super::routes::{failure, json_response};

const META_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::Public,
    RateLimitClass::PublicRead,
    Transport::ControlPlane,
)
.with_anonymous_csrf();

const SESSION_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::Public,
    RateLimitClass::PublicPassword,
    Transport::ControlPlane,
)
.with_anonymous_csrf();

const CONTROL_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::PublicGrant,
    RateLimitClass::TransferControl,
    Transport::ControlPlane,
);

const TUS_CONTROL_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::PublicGrant,
    RateLimitClass::TransferControl,
    Transport::ControlPlane,
)
.with_request_content(RequestContent::OffsetOctetStream)
.with_tus_protocol();

const TUS_CREATE_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::PublicGrant,
    RateLimitClass::TransferControl,
    Transport::BytePath(BytePath::new(
        RequestBody::Streamed,
        ResponseEncoding::Identity,
        Deadline::IdleOnly,
    )),
)
.with_request_content(RequestContent::OffsetOctetStream)
.with_tus_protocol();

const TUS_PATCH_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::PublicGrant,
    RateLimitClass::TransferData,
    Transport::BytePath(BytePath::new(
        RequestBody::Streamed,
        ResponseEncoding::Identity,
        Deadline::IdleOnly,
    )),
)
.with_request_content(RequestContent::OffsetOctetStream)
.with_tus_protocol();

pub fn routes() -> Routes<AppState> {
    Routes::new()
        .route(META_ROUTE, routes!(public_reverse_share))
        .route(SESSION_ROUTE, routes!(start_upload_session))
        .route(CONTROL_ROUTE, routes!(finish_upload_session))
        .route(CONTROL_ROUTE, routes!(create_reverse_share_transfer))
        .route(CONTROL_ROUTE, routes!(complete_reverse_share_transfer))
        .route(CONTROL_ROUTE, routes!(cancel_reverse_share_transfer))
        .route(TUS_CREATE_ROUTE, routes!(create_reverse_share_upload))
        .route(TUS_CONTROL_ROUTE, routes!(head_reverse_share_upload))
        .route(TUS_PATCH_ROUTE, routes!(patch_reverse_share_upload))
        .route(TUS_CONTROL_ROUTE, routes!(terminate_reverse_share_upload))
        .route(TUS_CREATE_ROUTE, routes!(override_reverse_share_upload))
}

#[utoipa::path(
    get,
    path = "/api/v1/public/reverse-shares/{alias}",
    tag = "public-reverse-shares",
    params(("alias" = String, Path, description = "The link segment, matched case-insensitively")),
    responses(
        (status = 200, description = "What the upload page shows. Never includes the owner, internal ids or anything already received. Also issues the anonymous `palmyra_csrf` cookie when the request has none.", body = PublicReverseShare),
        (status = 404, description = "`REVERSE_SHARE_NOT_FOUND`.", body = ApiErrorBody),
        (status = 410, description = "`REVERSE_SHARE_INACTIVE` (turned off, suspended or its owner deactivated) or `REVERSE_SHARE_EXPIRED`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn public_reverse_share(
    Extension(service): Extension<PublicReverseShareService>,
    Path(alias): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    match service.meta(&alias, request.headers()).await {
        Ok(meta) => json_response(StatusCode::OK, &meta, request_id.as_ref()),
        Err(error) => failure(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/public/reverse-shares/{alias}/sessions",
    tag = "public-reverse-shares",
    params(("alias" = String, Path, description = "The link segment, matched case-insensitively"),
        ("X-Captcha-Token" = Option<String>, Header, description = "The answer of the bot check, while receive links ask for it.")),
    request_body(
        content = StartUploadSessionRequest,
        content_type = "application/json",
        description = "The password, when the link has one, is checked here once. `uploaderName`, `uploaderEmail` and `description` must follow the link's field rules: a hidden field must be absent, a required one present. An empty body is an empty object."
    ),
    responses(
        (status = 201, description = "An upload session is open for this link only.", body = UploadSessionView,
            headers(("Set-Cookie" = String, description = "`palmyra_rs_<publicId>`: HttpOnly, SameSite=Strict, Path=/api/v1/public/reverse-shares, Secure on an HTTPS deployment, about 24 hours and extended by use."))),
        (status = 400, description = "The body is not parseable JSON.", body = ApiErrorBody),
        (status = 401, description = "`SHARE_PASSWORD_INVALID`: the password is missing or wrong.", body = ApiErrorBody),
        (status = 403, description = "`CAPTCHA_FAILED` when receive links ask for the bot check and it was not passed, or the origin is not allowed.", body = ApiErrorBody),
        (status = 404, description = "`REVERSE_SHARE_NOT_FOUND`.", body = ApiErrorBody),
        (status = 410, description = "`REVERSE_SHARE_INACTIVE` or `REVERSE_SHARE_EXPIRED`.", body = ApiErrorBody),
        (status = 415, description = "The request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR` naming the field that breaks the link's rules or an invalid email or locale.", body = ApiErrorBody),
        (status = 429, description = "Rate limited, or `RATE_LIMITED` with `details.scope = reverse_share.password.failures`: this client sent 5 wrong passwords for the link in 15 minutes (`Retry-After` until the oldest leaves the window), or the link has had 20 wrong passwords from all clients in the last hour and takes one attempt every 3 seconds until that falls (`Retry-After` of a few seconds). A right password never counts.", body = ApiErrorBody,
            headers(("Retry-After" = i64, description = "Seconds to wait."))),
        (status = 503, description = "`CAPTCHA_UNAVAILABLE`: the bot check service could not be asked.", body = ApiErrorBody),
    )
)]
async fn start_upload_session(
    Extension(service): Extension<PublicReverseShareService>,
    Extension(captcha): Extension<CaptchaService>,
    Path(alias): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let client = client_metadata(&request);
    let check = CaptchaCheck::of(&request);
    let body = match read_optional::<StartUploadSessionRequest>(request.into_body()).await {
        Ok(body) => body,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    if let Err(error) = captcha.admit(CaptchaForm::Receive, &check).await {
        return tag_error(error, request_id.as_ref()).into_response();
    }
    let issued = match service.start_session(&alias, body, &client).await {
        Ok(issued) => issued,
        Err(error) => return failure(&error, request_id.as_ref()),
    };
    let mut response = json_response(StatusCode::CREATED, &issued.view, request_id.as_ref());
    if service
        .cookie_policy()
        .append_reverse_share_session(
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

#[utoipa::path(
    post,
    path = "/api/v1/public/reverse-shares/{alias}/sessions/current/complete",
    tag = "public-reverse-shares",
    params(("alias" = String, Path, description = "The link segment")),
    responses(
        (status = 200, description = "The upload session is finished and its cookie is cleared. Files of the session that never arrived are given up and the room they held on the link and the owner's quota is released in the same transaction. When the link asks for it and at least one file arrived, the owner is emailed, at most once per link every 10 minutes; a later mail lists every file received since the last one.", body = UploadSessionView),
        (status = 401, description = "`REVERSE_SHARE_SESSION_REQUIRED`: no open upload session for this link.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 404, description = "`REVERSE_SHARE_NOT_FOUND`.", body = ApiErrorBody),
        (status = 409, description = "`TRANSFER_SESSION_STATE_INVALID`: a file has been fully sent and is still being stored; retry shortly.", body = ApiErrorBody),
        (status = 410, description = "`REVERSE_SHARE_INACTIVE` or `REVERSE_SHARE_EXPIRED`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn finish_upload_session(
    Extension(service): Extension<PublicReverseShareService>,
    Path(alias): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let client = client_metadata(&request);
    let opened = match service.open(&alias, request.headers()).await {
        Ok(opened) => opened,
        Err(error) => return failure(&error, request_id.as_ref()),
    };
    match service.finish(&opened, &client).await {
        Ok(view) => {
            let mut response = json_response(StatusCode::OK, &view, request_id.as_ref());
            if service
                .cookie_policy()
                .expire_reverse_share_session(
                    response.headers_mut(),
                    &cookie_name(&opened.record.public_id),
                )
                .is_err()
            {
                tracing::error!("the upload session cookie could not be cleared");
            }
            response
        }
        Err(error) => failure(&error, request_id.as_ref()),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/public/reverse-shares/{alias}/transfers",
    tag = "public-reverse-shares",
    params(("alias" = String, Path, description = "The link segment")),
    request_body(
        content = CreateReverseShareTransferRequest,
        content_type = "application/json",
        description = "Plans a batch like `POST /api/v1/transfers/sessions`, for the link instead of My Files. Every file needs a known `sizeBytes`; a file of an uploaded folder carries its `relativePath`, and the received file keeps that folder. The link's file count (counting files still uploading), size and type limits and the owner's quota are checked now and again when each file is stored."
    ),
    responses(
        (status = 201, description = "The planned transfer. Each file's `tus.createUrl` is this link's own TUS endpoint; `fileId` stays `null`.", body = TransferSessionView),
        (status = 401, description = "`REVERSE_SHARE_SESSION_REQUIRED`.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 404, description = "`REVERSE_SHARE_NOT_FOUND`.", body = ApiErrorBody),
        (status = 409, description = "`REVERSE_SHARE_LIMIT_REACHED`: the batch would exceed the link's file limit.", body = ApiErrorBody),
        (status = 410, description = "`REVERSE_SHARE_INACTIVE` or `REVERSE_SHARE_EXPIRED`.", body = ApiErrorBody),
        (status = 413, description = "`FILE_TOO_LARGE`.", body = ApiErrorBody),
        (status = 415, description = "`REVERSE_SHARE_FILE_TYPE_NOT_ALLOWED`, or the request is not JSON.", body = ApiErrorBody),
        (status = 422, description = "`VALIDATION_ERROR` or `BATCH_TOO_LARGE`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
        (status = 503, description = "`STORAGE_UNAVAILABLE`, including a storage provider that does not take anonymous uploads.", body = ApiErrorBody),
        (status = 507, description = "`QUOTA_EXCEEDED`: the owner's quota cannot hold the batch.", body = ApiErrorBody),
    )
)]
async fn create_reverse_share_transfer(
    Extension(service): Extension<PublicReverseShareService>,
    Path(alias): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let opened = match service.open(&alias, request.headers()).await {
        Ok(opened) => opened,
        Err(error) => return failure(&error, request_id.as_ref()),
    };
    let body = match json::read::<CreateReverseShareTransferRequest>(request.into_body()).await {
        Ok(body) => body,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    let response = match service.create_transfer(&opened, body).await {
        Ok(view) => json_response(StatusCode::CREATED, &view, request_id.as_ref()),
        Err(error) => failure(&error, request_id.as_ref()),
    };
    renewed(&service, &opened, response)
}

#[utoipa::path(
    post,
    path = "/api/v1/public/reverse-shares/{alias}/transfers/{id}/complete",
    tag = "public-reverse-shares",
    params(
        ("alias" = String, Path, description = "The link segment"),
        ("id" = String, Path, description = "Transfer session UUIDv7"),
    ),
    responses(
        (status = 200, description = "The transfer is closed once every file is stored, as for `POST /api/v1/transfers/sessions/{id}/complete`.", body = TransferSessionView),
        (status = 401, description = "`REVERSE_SHARE_SESSION_REQUIRED`.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 404, description = "`REVERSE_SHARE_NOT_FOUND` or `TRANSFER_SESSION_NOT_FOUND`.", body = ApiErrorBody),
        (status = 409, description = "`TRANSFER_SESSION_STATE_INVALID`.", body = ApiErrorBody),
        (status = 410, description = "`REVERSE_SHARE_INACTIVE`, `REVERSE_SHARE_EXPIRED` or `TRANSFER_SESSION_EXPIRED`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn complete_reverse_share_transfer(
    Extension(service): Extension<PublicReverseShareService>,
    Path((alias, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let opened = match service.open(&alias, request.headers()).await {
        Ok(opened) => opened,
        Err(error) => return failure(&error, request_id.as_ref()),
    };
    let Ok(id) = id.parse::<TransferSessionId>() else {
        return failure(
            &ReverseShareError::Transfer(
                crate::features::transfers::error::TransferError::SessionNotFound,
            ),
            request_id.as_ref(),
        );
    };
    let response = match service.complete_transfer(&opened, id).await {
        Ok(view) => json_response(StatusCode::OK, &view, request_id.as_ref()),
        Err(error) => failure(&error, request_id.as_ref()),
    };
    renewed(&service, &opened, response)
}

#[utoipa::path(
    delete,
    path = "/api/v1/public/reverse-shares/{alias}/transfers/{id}",
    tag = "public-reverse-shares",
    params(
        ("alias" = String, Path, description = "The link segment"),
        ("id" = String, Path, description = "Transfer session UUIDv7"),
    ),
    responses(
        (status = 204, description = "One of this upload session's own transfers is canceled, as for `DELETE /api/v1/transfers/sessions/{id}`: unfinished files end and the room they held on the link and the owner's quota is released at once. Files that already arrived stay. Canceling an already canceled transfer is also `204`."),
        (status = 401, description = "`REVERSE_SHARE_SESSION_REQUIRED`.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 404, description = "`REVERSE_SHARE_NOT_FOUND` or `TRANSFER_SESSION_NOT_FOUND`, including a transfer of another upload session.", body = ApiErrorBody),
        (status = 409, description = "`TRANSFER_SESSION_STATE_INVALID`: the transfer is `completed` or `expired`.", body = ApiErrorBody),
        (status = 410, description = "`REVERSE_SHARE_INACTIVE` or `REVERSE_SHARE_EXPIRED`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn cancel_reverse_share_transfer(
    Extension(service): Extension<PublicReverseShareService>,
    Path((alias, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let opened = match service.open(&alias, request.headers()).await {
        Ok(opened) => opened,
        Err(error) => return failure(&error, request_id.as_ref()),
    };
    let Ok(id) = id.parse::<TransferSessionId>() else {
        return failure(
            &ReverseShareError::Transfer(
                crate::features::transfers::error::TransferError::SessionNotFound,
            ),
            request_id.as_ref(),
        );
    };
    let client = client_metadata(&request);
    let response = match service.cancel_transfer(&opened, id, client).await {
        Ok(()) => (StatusCode::NO_CONTENT, [(CACHE_CONTROL, "no-store")]).into_response(),
        Err(error) => failure(&error, request_id.as_ref()),
    };
    renewed(&service, &opened, response)
}

#[utoipa::path(
    post,
    path = "/api/v1/public/reverse-shares/{alias}/uploads/tus",
    tag = "public-reverse-shares",
    params(
        ("alias" = String, Path, description = "The link segment"),
        ("Tus-Resumable" = String, Header, description = "Must be `1.0.0`."),
        ("Upload-Length" = i64, Header, description = "The total size in bytes; it must equal the planned size."),
        ("Upload-Metadata" = String, Header, description = "As for `POST /api/v1/uploads/tus`: `filename`, `transferSessionId` and `itemId` are required. `reverseShareSessionId` is refused; the upload session cookie authorizes the upload."),
    ),
    request_body(content_type = "application/offset+octet-stream", description = "Optional initial bytes."),
    responses(
        (status = 201, description = "The upload exists; `Location` is under this link's TUS endpoint.",
            headers(
                ("Location" = String, description = "Absolute URL of the upload."),
                ("Upload-Offset" = i64, description = "Bytes durably persisted."),
                ("Upload-Expires" = String, description = "RFC 7231 IMF-fixdate."),
            )),
        (status = 400, description = "`UPLOAD_METADATA_INVALID`.", body = ApiErrorBody),
        (status = 401, description = "`REVERSE_SHARE_SESSION_REQUIRED`.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 404, description = "`REVERSE_SHARE_NOT_FOUND` or `TRANSFER_SESSION_NOT_FOUND`.", body = ApiErrorBody),
        (status = 410, description = "`REVERSE_SHARE_INACTIVE`, `REVERSE_SHARE_EXPIRED` or an expired transfer.", body = ApiErrorBody),
        (status = 412, description = "`TUS_VERSION_UNSUPPORTED`.", body = ApiErrorBody),
        (status = 413, description = "`FILE_TOO_LARGE`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
        (status = 507, description = "`QUOTA_EXCEEDED`.", body = ApiErrorBody),
    )
)]
async fn create_reverse_share_upload(
    Extension(service): Extension<PublicReverseShareService>,
    Extension(uploads): Extension<TusService>,
    Path(alias): Path<String>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let opened = match service.open(&alias, request.headers()).await {
        Ok(opened) => opened,
        Err(error) => return failure(&error, request_id.as_ref()),
    };
    let response =
        tus::create_response(&uploads, opened.owner(), Some(opened.mount()), request).await;
    renewed(&service, &opened, response)
}

#[utoipa::path(
    head,
    path = "/api/v1/public/reverse-shares/{alias}/uploads/tus/{id}",
    tag = "public-reverse-shares",
    params(
        ("alias" = String, Path, description = "The link segment"),
        ("id" = String, Path, description = "Opaque upload id"),
        ("Tus-Resumable" = String, Header, description = "Must be `1.0.0`."),
    ),
    responses(
        (status = 200, description = "The authoritative offset, as for `HEAD /api/v1/uploads/tus/{id}`.",
            headers(("Upload-Offset" = i64, description = "Authoritative offset in bytes."))),
        (status = 401, description = "`REVERSE_SHARE_SESSION_REQUIRED`.", body = ApiErrorBody),
        (status = 404, description = "`NOT_FOUND`: unknown, or created by another upload session.", body = ApiErrorBody),
        (status = 410, description = "`UPLOAD_SESSION_EXPIRED`, `REVERSE_SHARE_INACTIVE` or `REVERSE_SHARE_EXPIRED`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn head_reverse_share_upload(
    Extension(service): Extension<PublicReverseShareService>,
    Extension(uploads): Extension<TusService>,
    Path((alias, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let opened = match service.open(&alias, request.headers()).await {
        Ok(opened) => opened,
        Err(error) => return failure(&error, request_id.as_ref()),
    };
    let response = match tus::head(&uploads, opened.owner(), &id, request.headers()).await {
        Ok(response) => response,
        Err(error) => tus::failure(&error, request_id.as_ref()),
    };
    renewed(&service, &opened, response)
}

#[utoipa::path(
    patch,
    path = "/api/v1/public/reverse-shares/{alias}/uploads/tus/{id}",
    tag = "public-reverse-shares",
    params(
        ("alias" = String, Path, description = "The link segment"),
        ("id" = String, Path, description = "Opaque upload id"),
        ("Tus-Resumable" = String, Header, description = "Must be `1.0.0`."),
        ("Upload-Offset" = i64, Header, description = "The offset the body continues from."),
        ("Upload-Checksum" = Option<String>, Header, description = "`sha256 <base64 digest>` of the body."),
    ),
    request_body(content_type = "application/offset+octet-stream", description = "The bytes, streamed."),
    responses(
        (status = 204, description = "The bytes are persisted, as for `PATCH /api/v1/uploads/tus/{id}`. The last byte stores the file in the link: the link is checked again then, and a refusal fails the item with its code.",
            headers(("Upload-Offset" = i64, description = "Durable offset in bytes."))),
        (status = 401, description = "`REVERSE_SHARE_SESSION_REQUIRED`.", body = ApiErrorBody),
        (status = 404, description = "`NOT_FOUND`.", body = ApiErrorBody),
        (status = 409, description = "`UPLOAD_OFFSET_MISMATCH`, `UPLOAD_LOCKED` or `REVERSE_SHARE_LIMIT_REACHED`.", body = ApiErrorBody),
        (status = 410, description = "`UPLOAD_SESSION_EXPIRED`, `REVERSE_SHARE_INACTIVE` or `REVERSE_SHARE_EXPIRED`.", body = ApiErrorBody),
        (status = 415, description = "`REVERSE_SHARE_FILE_TYPE_NOT_ALLOWED`, or the body is not `application/offset+octet-stream`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
        (status = 507, description = "`QUOTA_EXCEEDED` or `STORAGE_WRITE_FAILED`.", body = ApiErrorBody),
    )
)]
async fn patch_reverse_share_upload(
    Extension(service): Extension<PublicReverseShareService>,
    Extension(uploads): Extension<TusService>,
    Path((alias, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let opened = match service.open(&alias, request.headers()).await {
        Ok(opened) => opened,
        Err(error) => return failure(&error, request_id.as_ref()),
    };
    let (parts, body) = request.into_parts();
    let response = match tus::patch(
        &uploads,
        opened.owner(),
        &id,
        &parts.headers,
        body,
        request_id.as_ref(),
    )
    .await
    {
        Ok(response) => response,
        Err(error) => tus::failure(&error, request_id.as_ref()),
    };
    renewed(&service, &opened, response)
}

#[utoipa::path(
    delete,
    path = "/api/v1/public/reverse-shares/{alias}/uploads/tus/{id}",
    tag = "public-reverse-shares",
    params(
        ("alias" = String, Path, description = "The link segment"),
        ("id" = String, Path, description = "Opaque upload id"),
        ("Tus-Resumable" = String, Header, description = "Must be `1.0.0`."),
    ),
    responses(
        (status = 204, description = "The upload is terminated and its item canceled."),
        (status = 401, description = "`REVERSE_SHARE_SESSION_REQUIRED`.", body = ApiErrorBody),
        (status = 403, description = "The CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 404, description = "`NOT_FOUND`.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn terminate_reverse_share_upload(
    Extension(service): Extension<PublicReverseShareService>,
    Extension(uploads): Extension<TusService>,
    Path((alias, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let opened = match service.open(&alias, request.headers()).await {
        Ok(opened) => opened,
        Err(error) => return failure(&error, request_id.as_ref()),
    };
    let caller = uploader(&opened, client_metadata(&request));
    let response = match tus::terminate(&uploads, &caller, &id, request.headers()).await {
        Ok(response) => response,
        Err(error) => tus::failure(&error, request_id.as_ref()),
    };
    renewed(&service, &opened, response)
}

#[utoipa::path(
    post,
    path = "/api/v1/public/reverse-shares/{alias}/uploads/tus/{id}",
    tag = "public-reverse-shares",
    params(
        ("alias" = String, Path, description = "The link segment"),
        ("id" = String, Path, description = "Opaque upload id"),
        ("X-HTTP-Method-Override" = String, Header, description = "`PATCH`, `HEAD` or `DELETE`, for clients that cannot send them."),
    ),
    responses(
        (status = 200, description = "The overridden `HEAD`."),
        (status = 204, description = "The overridden `PATCH` or `DELETE`."),
        (status = 401, description = "`REVERSE_SHARE_SESSION_REQUIRED`.", body = ApiErrorBody),
        (status = 404, description = "`NOT_FOUND`.", body = ApiErrorBody),
        (status = 405, description = "No or an unknown override.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn override_reverse_share_upload(
    Extension(service): Extension<PublicReverseShareService>,
    Extension(uploads): Extension<TusService>,
    Path((alias, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let opened = match service.open(&alias, request.headers()).await {
        Ok(opened) => opened,
        Err(error) => return failure(&error, request_id.as_ref()),
    };
    let owner = opened.owner();
    let response = tus::override_response(&uploads, owner, &id, request, |client| {
        uploader(&opened, client)
    })
    .await;
    renewed(&service, &opened, response)
}

/// Sends the session cookie again when this request moved its expiry, so
/// that the browser keeps it as long as the server does.
fn renewed(
    service: &PublicReverseShareService,
    opened: &Opened,
    mut response: Response,
) -> Response {
    if let Some(cookie) = &opened.refreshed {
        if service
            .cookie_policy()
            .append_reverse_share_session(
                response.headers_mut(),
                &cookie.name,
                &cookie.token,
                cookie.max_age_seconds,
            )
            .is_err()
        {
            tracing::error!("the upload session cookie could not be renewed");
        }
    }
    response
}

fn uploader(opened: &Opened, client: ClientMetadata) -> TransferCaller {
    TransferCaller {
        owner: opened.owner(),
        username: opened
            .session
            .uploader_name
            .clone()
            .unwrap_or_else(|| "reverse_share_uploader".to_owned()),
        client,
    }
}

/// An empty body is the empty object.
async fn read_optional<T: JsonRequest>(body: Body) -> Result<T, ApiError> {
    let bytes = body
        .collect()
        .await
        .map_err(|_| ApiError::invalid_json())?
        .to_bytes();
    let value = if bytes.is_empty() {
        serde_json::Value::Object(serde_json::Map::new())
    } else {
        serde_json::from_slice(&bytes).map_err(|_| ApiError::invalid_json())?
    };
    json::parse::<T>(value)
}
