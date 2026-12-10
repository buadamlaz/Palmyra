//! The single entry point for SQL text that is not a `&'static str` literal.

use sqlx::AssertSqlSafe;

/// Marks SQL text assembled at run time as reviewed for injection.
///
/// sqlx 0.9 accepts only `&'static str` or an explicit `AssertSqlSafe` as query
/// text. Every non-literal query in this crate goes through this function so the
/// audited set is one search away.
///
/// The rule a caller must uphold: the text is built **only** from compile-time
/// constants (column lists, `FROM` clauses, statement templates) and fragments
/// chosen from a closed set by an enum or other internal value (such as an
/// `ON CONFLICT` clause or an allow-listed sort column). Request data, stored
/// user data and configuration values are never part of the text; they are
/// always bound as parameters (`?1`, `push_bind`).
pub fn composed_sql(sql: impl Into<String>) -> AssertSqlSafe<String> {
    AssertSqlSafe(sql.into())
}
