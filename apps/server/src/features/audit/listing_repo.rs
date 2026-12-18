use sqlx::sqlite::SqliteRow;
use sqlx::{QueryBuilder, Row, Sqlite};

use crate::infra::db::ReadPool;
use crate::infra::http::pagination::{Conjunction, PageRequest};

use super::listing::{
    AuditActorType, AuditFilter, AuditGroup, AuditLogError, AuditRecord, AuditResult,
};

const LIST_SELECT: &str = "SELECT e.id, e.occurred_at, e.action, e.actor_type,
        u.username AS actor_username, u.role AS actor_role, e.actor_label,
        e.target_type, e.target_id, e.target_label, e.result, e.error_code,
        e.client_ip, e.user_agent, e.request_id, e.metadata_json
     FROM audit_events e
     LEFT JOIN users u ON u.id = e.actor_user_id AND u.deletion_requested_at IS NULL";

fn push_filters(query: &mut QueryBuilder<Sqlite>, filter: &AuditFilter) -> Conjunction {
    let mut first = true;
    let mut next = |query: &mut QueryBuilder<Sqlite>| {
        query.push(if first { " WHERE " } else { " AND " });
        first = false;
    };
    if let Some(group) = filter.group {
        next(query);
        // `system` is "none of the others", so a stored code this build does
        // not know still has a group to be found in.
        let (operator, actions) = match group {
            AuditGroup::System => ("e.action NOT IN (", group.other_actions()),
            AuditGroup::Security
            | AuditGroup::Users
            | AuditGroup::Files
            | AuditGroup::Shares
            | AuditGroup::ReceiveLinks => ("e.action IN (", group.actions()),
        };
        query.push(operator);
        let mut separated = query.separated(", ");
        for action in actions {
            separated.push_bind(action);
        }
        query.push(")");
    }
    if let Some(result) = filter.result {
        next(query);
        query.push("e.result = ").push_bind(result.as_str());
    }
    if let Some(from) = filter.from {
        next(query);
        query.push("e.occurred_at >= ").push_bind(from.to_string());
    }
    if let Some(to) = filter.to {
        next(query);
        query.push("e.occurred_at <= ").push_bind(to.to_string());
    }
    if let Some(search) = &filter.search {
        next(query);
        query
            .push("(u.username LIKE ")
            .push_bind(search.as_str().to_owned())
            .push(" ESCAPE '\\' OR e.actor_label LIKE ")
            .push_bind(search.as_str().to_owned())
            .push(" ESCAPE '\\' OR e.target_label LIKE ")
            .push_bind(search.as_str().to_owned())
            .push(" ESCAPE '\\' OR e.client_ip LIKE ")
            .push_bind(search.as_str().to_owned())
            .push(" ESCAPE '\\')");
    }
    if first {
        Conjunction::Where
    } else {
        Conjunction::And
    }
}

pub(super) fn push_list(
    query: &mut QueryBuilder<Sqlite>,
    filter: &AuditFilter,
    page: &PageRequest,
) {
    query.push(LIST_SELECT);
    let conjunction = push_filters(query, filter);
    page.push_keyset(query, conjunction);
    page.push_order_and_limit(query);
}

pub async fn list(
    reader: &ReadPool,
    filter: &AuditFilter,
    page: &PageRequest,
) -> Result<Vec<AuditRecord>, AuditLogError> {
    let mut query = QueryBuilder::<Sqlite>::new("");
    push_list(&mut query, filter, page);
    let rows = query.build().fetch_all(reader.executor()).await?;
    rows.iter().map(record_from).collect()
}

fn record_from(row: &SqliteRow) -> Result<AuditRecord, AuditLogError> {
    let actor_type: String = column(row, "actor_type")?;
    let result: String = column(row, "result")?;
    Ok(AuditRecord {
        id: parsed(row, "id")?,
        occurred_at: parsed(row, "occurred_at")?,
        action: column(row, "action")?,
        actor_type: AuditActorType::parse(&actor_type).ok_or_else(|| invariant("actor_type"))?,
        actor_username: column(row, "actor_username")?,
        actor_role: column(row, "actor_role")?,
        actor_label: column(row, "actor_label")?,
        target_type: column(row, "target_type")?,
        target_id: column(row, "target_id")?,
        target_label: column(row, "target_label")?,
        result: AuditResult::parse(&result).ok_or_else(|| invariant("result"))?,
        error_code: column(row, "error_code")?,
        client_ip: column(row, "client_ip")?,
        user_agent: column(row, "user_agent")?,
        request_id: column(row, "request_id")?,
        metadata_json: column(row, "metadata_json")?,
    })
}

fn column<'r, T>(row: &'r SqliteRow, name: &'static str) -> Result<T, AuditLogError>
where
    T: sqlx::Decode<'r, Sqlite> + sqlx::Type<Sqlite>,
{
    row.try_get(name).map_err(|_| invariant(name))
}

fn parsed<T: std::str::FromStr>(row: &SqliteRow, name: &'static str) -> Result<T, AuditLogError> {
    column::<String>(row, name)?
        .parse()
        .map_err(|_| invariant(name))
}

const fn invariant(column: &'static str) -> AuditLogError {
    AuditLogError::RepositoryInvariant { column }
}
