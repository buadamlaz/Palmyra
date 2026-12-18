use axum::extract::{Extension, Request};
use axum::response::{IntoResponse, Response};
use http::header::{CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE};
use http::{HeaderMap, HeaderValue, StatusCode};
use http_body_util::{BodyExt, LengthLimitError, Limited};
use utoipa_axum::routes;

use super::admin::{AdminBranding, BrandingAdminError, BrandingAdminService, ImageUpload, Picture};
use super::image::{
    inspect, ImageRejection, ImageType, COVER_HEIGHT, COVER_WIDTH, MAX_DIMENSION, MAX_IMAGE_BYTES,
    MIN_DIMENSION,
};
use crate::app::auth_class::AuthClass;
use crate::app::router::{RateLimitClass, RoutePolicy, Routes, Transport};
use crate::app::state::AppState;
use crate::domain::error_code::ErrorCode;
use crate::features::auth::sessions::routes::client_metadata;
use crate::features::auth::sessions::AuthenticatedPrincipal;
use crate::infra::http::csrf::RequestContent;
use crate::infra::http::error::{ApiError, ApiErrorBody, JSON_CONTENT_TYPE};
use crate::infra::http::extractors::Admin;
use crate::infra::http::request_id::{tag_error, RequestId};

pub const ADMIN_IMAGE_UPLOAD_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::Admin,
    RateLimitClass::AdminWrite,
    Transport::ControlPlane,
)
.with_request_content(RequestContent::Image);

pub const ADMIN_IMAGE_RESET_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::Admin,
    RateLimitClass::AdminWrite,
    Transport::ControlPlane,
);

const NO_STORE: HeaderValue = HeaderValue::from_static("no-store");

pub fn routes() -> Routes<AppState> {
    Routes::new()
        .route(ADMIN_IMAGE_UPLOAD_ROUTE, routes!(put_logo))
        .route(ADMIN_IMAGE_RESET_ROUTE, routes!(delete_logo))
        .route(ADMIN_IMAGE_UPLOAD_ROUTE, routes!(put_cover))
        .route(ADMIN_IMAGE_RESET_ROUTE, routes!(delete_cover))
}

#[utoipa::path(
    put,
    path = "/api/v1/admin/branding/logo",
    tag = "admin-settings",
    request_body(
        description = "The raw image bytes, at most 1 MiB, with `Content-Type` `image/png`, `image/jpeg` or `image/webp`. SVG and every other type are refused. The bytes must start with the magic bytes of the declared type, and the canvas read from the image header must be between 16×16 and 2048×2048 pixels. The same image becomes both the logo and the favicon.",
        content(
            (Vec<u8> = "image/png"),
            (Vec<u8> = "image/jpeg"),
            (Vec<u8> = "image/webp")
        )
    ),
    responses(
        (status = 200, description = "The logo was replaced. It is stored once as the logo and once as the favicon; in one transaction both become current, `logoMode` and `faviconMode` become `custom`, the previous logo and favicon objects are tombstoned and `BRANDING_LOGO_CHANGED` is recorded. `logoUrl` and `faviconUrl` carry a new `?v=` and the public routes answer with a new `ETag`.", body = AdminBranding),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required, or the CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 413, description = "`BRANDING_IMAGE_TOO_LARGE` (`details.maxBytes`) for an image over 1 MiB; a body over the 2 MiB request limit is `REQUEST_BODY_TOO_LARGE`. Nothing is stored.", body = ApiErrorBody),
        (status = 415, description = "`UNSUPPORTED_MEDIA_TYPE`: the `Content-Type` is not `image/png`, `image/jpeg` or `image/webp` (SVG included).", body = ApiErrorBody),
        (status = 422, description = "`BRANDING_IMAGE_INVALID` (`details.reason` is `unreadable` or `type_mismatch`, the latter with `details.detected`) when the bytes are not a readable image of the declared type, or `BRANDING_IMAGE_DIMENSIONS_INVALID` (`details.width`, `details.height`, `details.minPixels`, `details.maxPixels`) when the canvas is smaller than 16×16 or larger than 2048×2048. Nothing is stored.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn put_logo(
    Extension(service): Extension<BrandingAdminService>,
    Admin(admin): Admin,
    request: Request,
) -> Response {
    replace(&service, Picture::Logo, &admin, request).await
}

#[utoipa::path(
    delete,
    path = "/api/v1/admin/branding/logo",
    tag = "admin-settings",
    responses(
        (status = 200, description = "The bundled logo and favicon are in effect: `logoMode` and `faviconMode` are `default`, the uploaded logo and favicon are retired and their objects tombstoned, and `BRANDING_LOGO_RESET` is recorded. Idempotent: when the defaults are already in effect nothing is written or audited.", body = AdminBranding),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required, or the CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn delete_logo(
    Extension(service): Extension<BrandingAdminService>,
    Admin(admin): Admin,
    request: Request,
) -> Response {
    reset(&service, Picture::Logo, &admin, request).await
}

#[utoipa::path(
    put,
    path = "/api/v1/admin/branding/cover",
    tag = "admin-settings",
    request_body(
        description = "The raw bytes of the link-card cover, at most 1 MiB, with `Content-Type` `image/png`, `image/jpeg` or `image/webp`. The canvas must be exactly 1200×630 pixels; the web app crops and converts any picture to that size before it sends it.",
        content(
            (Vec<u8> = "image/png"),
            (Vec<u8> = "image/jpeg"),
            (Vec<u8> = "image/webp")
        )
    ),
    responses(
        (status = 200, description = "The cover was replaced: in one transaction it becomes current, the previous object is tombstoned and `BRANDING_COVER_CHANGED` is recorded. `coverUrl` carries a new `?v=`.", body = AdminBranding),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required, or the CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 413, description = "`BRANDING_IMAGE_TOO_LARGE` (`details.maxBytes`) for an image over 1 MiB; a body over the 2 MiB request limit is `REQUEST_BODY_TOO_LARGE`. Nothing is stored.", body = ApiErrorBody),
        (status = 415, description = "`UNSUPPORTED_MEDIA_TYPE`: the `Content-Type` is not `image/png`, `image/jpeg` or `image/webp` (SVG included).", body = ApiErrorBody),
        (status = 422, description = "`BRANDING_IMAGE_INVALID` (`details.reason`) when the bytes are not a readable image of the declared type, or `BRANDING_IMAGE_DIMENSIONS_INVALID` (`details.width`, `details.height`, `details.requiredWidth`, `details.requiredHeight`) when the canvas is not 1200×630. Nothing is stored.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn put_cover(
    Extension(service): Extension<BrandingAdminService>,
    Admin(admin): Admin,
    request: Request,
) -> Response {
    replace(&service, Picture::Cover, &admin, request).await
}

#[utoipa::path(
    delete,
    path = "/api/v1/admin/branding/cover",
    tag = "admin-settings",
    responses(
        (status = 200, description = "The bundled cover is in effect: the uploaded cover is tombstoned and `BRANDING_COVER_RESET` is recorded. Nothing is written or audited when the bundled cover was already in effect.", body = AdminBranding),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required, or the CSRF proof or origin is missing or not allowed.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn delete_cover(
    Extension(service): Extension<BrandingAdminService>,
    Admin(admin): Admin,
    request: Request,
) -> Response {
    reset(&service, Picture::Cover, &admin, request).await
}

async fn replace(
    service: &BrandingAdminService,
    picture: Picture,
    admin: &AuthenticatedPrincipal,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let client = client_metadata(&request);
    let upload = match read_image(picture, request).await {
        Ok(upload) => upload,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    match service.replace(picture, &upload, admin, &client).await {
        Ok(view) => json_ok(&view, request_id.as_ref()),
        Err(error) => failed(error, request_id.as_ref()),
    }
}

async fn reset(
    service: &BrandingAdminService,
    picture: Picture,
    admin: &AuthenticatedPrincipal,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let client = client_metadata(&request);
    match service.reset(picture, admin, &client).await {
        Ok(view) => json_ok(&view, request_id.as_ref()),
        Err(error) => failed(error, request_id.as_ref()),
    }
}

async fn read_image(picture: Picture, request: Request) -> Result<ImageUpload, ApiError> {
    let declared = declared_type(request.headers())
        .ok_or_else(|| ApiError::new(ErrorCode::UnsupportedMediaType))?;
    if declares_more_than(request.headers(), MAX_IMAGE_BYTES) {
        return Err(too_large());
    }
    let bytes = match Limited::new(request.into_body(), MAX_IMAGE_BYTES)
        .collect()
        .await
    {
        Ok(collected) => collected.to_bytes(),
        Err(error) if error.is::<LengthLimitError>() => return Err(too_large()),
        Err(_) => return Err(rejected(ImageRejection::Unreadable)),
    };
    let info = inspect(declared, &bytes).map_err(rejected)?;
    if picture == Picture::Cover && (info.width, info.height) != (COVER_WIDTH, COVER_HEIGHT) {
        return Err(ApiError::new(ErrorCode::BrandingImageDimensionsInvalid)
            .with_detail("width", i64::from(info.width))
            .with_detail("height", i64::from(info.height))
            .with_detail("requiredWidth", i64::from(COVER_WIDTH))
            .with_detail("requiredHeight", i64::from(COVER_HEIGHT)));
    }
    Ok(ImageUpload { info, bytes })
}

fn declared_type(headers: &HeaderMap) -> Option<ImageType> {
    let mut values = headers.get_all(CONTENT_TYPE).iter();
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    ImageType::from_content_type(value.to_str().ok()?)
}

fn declares_more_than(headers: &HeaderMap, max_bytes: usize) -> bool {
    headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .is_some_and(|declared| u64::try_from(max_bytes).is_ok_and(|max| declared > max))
}

fn too_large() -> ApiError {
    let max_bytes = i64::try_from(MAX_IMAGE_BYTES).unwrap_or(i64::MAX);
    ApiError::new(ErrorCode::BrandingImageTooLarge).with_detail("maxBytes", max_bytes)
}

fn rejected(rejection: ImageRejection) -> ApiError {
    match rejection {
        ImageRejection::Unreadable => {
            ApiError::new(ErrorCode::BrandingImageInvalid).with_detail("reason", rejection.reason())
        }
        ImageRejection::TypeMismatch { detected } => ApiError::new(ErrorCode::BrandingImageInvalid)
            .with_detail("reason", rejection.reason())
            .with_detail("detected", detected.mime()),
        ImageRejection::Dimensions { width, height } => {
            ApiError::new(ErrorCode::BrandingImageDimensionsInvalid)
                .with_detail("width", i64::from(width))
                .with_detail("height", i64::from(height))
                .with_detail("minPixels", i64::from(MIN_DIMENSION))
                .with_detail("maxPixels", i64::from(MAX_DIMENSION))
        }
    }
}

fn failed(error: BrandingAdminError, request_id: Option<&RequestId>) -> Response {
    let kind = error.kind();
    let api_error = error.into_api_error();
    if api_error.status().is_server_error() {
        tracing::error!(kind, "admin branding request failed");
    }
    tag_error(api_error, request_id).into_response()
}

fn json_ok(view: &AdminBranding, request_id: Option<&RequestId>) -> Response {
    match serde_json::to_vec(view) {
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
