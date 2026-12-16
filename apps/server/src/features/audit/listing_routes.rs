use axum::extract::{Extension, RawQuery, Request};
use axum::response::{IntoResponse, Response};
use http::header::{CACHE_CONTROL, CONTENT_TYPE};
use http::{HeaderValue, StatusCode};
use utoipa::openapi::path::{Parameter, ParameterBuilder, ParameterIn};
use utoipa::openapi::schema::{ObjectBuilder, Schema, Type};
use utoipa::openapi::{RefOr, Required};
use utoipa_axum::routes;

use crate::app::auth_class::AuthClass;
use crate::app::openapi::with_query_parameters;
use crate::app::router::{RateLimitClass, RoutePolicy, Routes, Transport};
use crate::app::state::AppState;
use crate::infra::http::error::{ApiError, ApiErrorBody, JSON_CONTENT_TYPE};
use crate::infra::http::extractors::Admin;
use crate::infra::http::pagination::{
    cursor_parameter, enum_parameter, limit_parameter, search_parameter, Page,
};
use crate::infra::http::request_id::{tag_error, RequestId};

use super::listing::{
    AuditEventItem, AuditGroup, AuditLogError, AuditLogService, AuditResult, FROM_PARAM,
    GROUP_PARAM, RESULT_PARAM, TO_PARAM,
};

pub const READ_ROUTE: RoutePolicy = RoutePolicy::new(
    AuthClass::Admin,
    RateLimitClass::Read,
    Transport::ControlPlane,
);

const NO_STORE: HeaderValue = HeaderValue::from_static("no-store");

pub fn routes() -> Routes<AppState> {
    Routes::new().route(
        READ_ROUTE,
        with_query_parameters(routes!(list_audit_events), &audit_list_parameters()),
    )
}

fn instant_parameter(name: &'static str) -> Parameter {
    let schema: RefOr<Schema> = ObjectBuilder::new().schema_type(Type::String).into();
    ParameterBuilder::new()
        .name(name)
        .parameter_in(ParameterIn::Query)
        .required(Required::False)
        .schema(Some(schema))
        .build()
}

fn audit_list_parameters() -> Vec<Parameter> {
    let groups = AuditGroup::ALL.map(AuditGroup::as_str);
    let results = AuditResult::ALL.map(AuditResult::as_str);
    vec![
        search_parameter(),
        enum_parameter(GROUP_PARAM, &groups),
        enum_parameter(RESULT_PARAM, &results),
        instant_parameter(FROM_PARAM),
        instant_parameter(TO_PARAM),
        cursor_parameter(),
        limit_parameter(),
    ]
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/audit",
    tag = "admin-audit",
    responses(
        (status = 200, description = "Audit events, newest first, with a stable id tie-break. `q` matches the actor's username or label, the target label or the client IP anywhere in the text; `group` and `result` narrow the events; `from` and `to` are inclusive RFC 3339 instants. `actorUsername` is the acting account's current username. `totalCount` is always `null`. Secrets are never recorded, so none can appear here.", body = Page<AuditEventItem>),
        (status = 400, description = "`CURSOR_INVALID`.", body = ApiErrorBody),
        (status = 401, description = "Authentication required.", body = ApiErrorBody),
        (status = 403, description = "Administrator role required.", body = ApiErrorBody),
        (status = 422, description = "Invalid query.", body = ApiErrorBody),
        (status = 429, description = "Rate limited.", body = ApiErrorBody),
    )
)]
async fn list_audit_events(
    Extension(service): Extension<AuditLogService>,
    Admin(_admin): Admin,
    RawQuery(raw_query): RawQuery,
    request: Request,
) -> Response {
    let request_id = RequestId::of(&request);
    let query = match service.query(raw_query.as_deref()) {
        Ok(query) => query,
        Err(error) => return tag_error(error, request_id.as_ref()).into_response(),
    };
    match service.list(query).await {
        Ok(page) => json_ok(&page, request_id.as_ref()),
        Err(error) => audit_log_error(&error, request_id.as_ref()),
    }
}

fn audit_log_error(error: &AuditLogError, request_id: Option<&RequestId>) -> Response {
    let api_error = error.api_error();
    if api_error.status().is_server_error() {
        tracing::error!(kind = error.kind(), "audit log request failed");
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
