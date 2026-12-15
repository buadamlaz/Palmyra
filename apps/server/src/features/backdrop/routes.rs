use axum::extract::{Extension, Request};
use axum::response::{IntoResponse, Response};
use http::header::{CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE, ETAG, X_CONTENT_TYPE_OPTIONS};
use http::{HeaderValue, StatusCode};
use utoipa_axum::routes;

use super::service::BackdropService;
use crate::app::auth_class::AuthClass;
use crate::app::router::{RateLimitClass, RoutePolicy, Routes, Transport};
use crate::app::state::AppState;
use crate::domain::error_code::ErrorCode;
use crate::infra::http::error::{ApiError, ApiErrorBody};
use crate::infra::http::etag::matches_validator;
use crate::infra::http::request_id::{tag_error, RequestId};

const PUBLIC_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::Public,
    RateLimitClass::PublicRead,
    Transport::ControlPlane,
);

const SHARED_CACHE: HeaderValue = HeaderValue::from_static("public, max-age=3600");
const NOSNIFF: HeaderValue = HeaderValue::from_static("nosniff");
const JPEG: HeaderValue = HeaderValue::from_static("image/jpeg");

pub fn routes() -> Routes<AppState> {
    Routes::new().route(PUBLIC_ROUTE, routes!(get_backdrop_image))
}

#[utoipa::path(
    get,
    path = "/api/v1/public/backdrop/image",
    tag = "branding",
    responses(
        (status = 200, description = "Today's Bing picture for the receive-link pages as JPEG, fetched by the server and served from this instance. Asking starts a background refresh when it is older than six hours; no request waits on Bing.", content((Vec<u8> = "image/jpeg"))),
        (status = 304, description = "The cached picture is still current."),
        (status = 404, description = "No picture has been fetched; the web app shows its default photo.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn get_backdrop_image(
    Extension(service): Extension<BackdropService>,
    request: Request,
) -> Response {
    let Some(backdrop) = service.current() else {
        return tag_error(
            ApiError::new(ErrorCode::BrandingAssetUnknown),
            RequestId::of(&request).as_ref(),
        )
        .into_response();
    };
    let Ok(etag) = HeaderValue::from_str(&format!("\"bing-{}\"", backdrop.date)) else {
        return ApiError::internal().into_response();
    };
    if matches_validator(request.headers(), &etag) {
        return (
            StatusCode::NOT_MODIFIED,
            [(CACHE_CONTROL, SHARED_CACHE), (ETAG, etag)],
        )
            .into_response();
    }
    (
        StatusCode::OK,
        [
            (CONTENT_TYPE, JPEG),
            (CONTENT_LENGTH, HeaderValue::from(backdrop.image.len())),
            (CACHE_CONTROL, SHARED_CACHE),
            (ETAG, etag),
            (X_CONTENT_TYPE_OPTIONS, NOSNIFF),
        ],
        backdrop.image,
    )
        .into_response()
}
