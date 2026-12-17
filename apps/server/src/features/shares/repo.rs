use std::str::FromStr;

use sqlx::sqlite::SqliteRow;
use sqlx::{QueryBuilder, Row, Sqlite, SqliteConnection};

use crate::domain::time::Timestamp;
use crate::features::files::FileId;
use crate::features::folders::visibility::folder_hidden_sql;
use crate::features::folders::FolderId;
use crate::features::users::model::UserId;
use crate::infra::http::pagination::{Conjunction, PageRequest};

use super::error::ShareError;
use super::model::{ShareId, ShareItemId, ShareItemKind, ShareItemRecord, ShareRecord};

macro_rules! share_columns {
    () => {
        "s.id, s.alias, s.name, s.description, \
    s.password_hash IS NOT NULL AS password_protected, s.expires_at, s.max_views, \
    s.max_downloads, s.view_count, s.download_count, s.is_active, \
    s.suspended_at IS NOT NULL AS suspended, s.show_owner, s.notify_downloads, \
    s.delete_on_expiry, \
    (SELECT COUNT(*) FROM share_items i WHERE i.share_id = s.id) AS item_count, \
    s.created_at, s.updated_at, s.last_accessed_at"
    };
}

const FIND_OWNED: &str = concat!(
    "SELECT ",
    share_columns!(),
    " FROM shares s WHERE s.id = ?1 AND s.owner_id = ?2"
);

const LIST_PREFIX: &str = concat!(
    "SELECT ",
    share_columns!(),
    " FROM shares s WHERE s.owner_id = "
);

/// The ids of a shared folder `d` and of every live folder below it.
macro_rules! folder_tree_sql {
    () => {
        "WITH RECURSIVE walk(id, level) AS ( \
           SELECT d.id, 0 \
           UNION ALL \
           SELECT c.id, walk.level + 1 FROM folders c JOIN walk ON c.parent_id = walk.id \
            WHERE c.owner_id = ?2 AND c.deleting = 0 AND walk.level < 64) \
         SELECT id FROM walk"
    };
}

const ITEMS: &str = concat!(
    "SELECT i.id AS id, 'file' AS kind, f.id AS target_id, f.name AS name, \
     f.size_bytes AS size_bytes, NULL AS file_count, f.mime_type AS content_type, i.added_at AS added_at \
     FROM share_items i JOIN files f ON f.id = i.file_id \
     WHERE i.share_id = ?1 AND f.owner_id = ?2 AND NOT ",
    folder_hidden_sql!("f.folder_id", "f.owner_id"),
    " UNION ALL \
     SELECT i.id AS id, 'folder' AS kind, d.id AS target_id, d.name AS name, \
     (SELECT COALESCE(SUM(x.size_bytes), 0) FROM files x \
       WHERE x.owner_id = ?2 AND x.folder_id IN (",
    folder_tree_sql!(),
    ")) AS size_bytes, \
     (SELECT COUNT(*) FROM files x \
       WHERE x.owner_id = ?2 AND x.folder_id IN (",
    folder_tree_sql!(),
    ")) AS file_count, NULL AS content_type, i.added_at AS added_at \
     FROM share_items i JOIN folders d ON d.id = i.folder_id \
     WHERE i.share_id = ?1 AND d.owner_id = ?2 AND NOT ",
    folder_hidden_sql!("d.id", "d.owner_id"),
    " ORDER BY added_at, id"
);

const FILE_VISIBILITY: &str = concat!(
    "SELECT ",
    folder_hidden_sql!("f.folder_id", "f.owner_id"),
    " AS hidden FROM files f WHERE f.id = ?1 AND f.owner_id = ?2"
);

const ALIAS_TAKEN: &str = "SELECT EXISTS (SELECT 1 FROM shares WHERE alias = ?1)";

const INSERT_SHARE: &str = "INSERT INTO shares \
    (id, owner_id, public_id, alias, name, description, password_hash, expires_at, \
     max_views, max_downloads, show_owner, notify_downloads, delete_on_expiry, \
     created_at, updated_at) \
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?13, ?14, ?12, ?12)";

const INSERT_ITEM: &str = "INSERT INTO share_items \
    (id, share_id, item_type, file_id, folder_id, added_at) \
    VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT DO NOTHING";

const COUNT_ITEMS: &str = "SELECT COUNT(*) FROM share_items WHERE share_id = ?1";

// A new expiry starts the delete-on-expiry pass over.
const UPDATE_SHARE: &str = "UPDATE shares SET name = ?1, description = ?2, \
    expiry_cleaned_at = CASE WHEN expires_at IS ?3 THEN expiry_cleaned_at ELSE NULL END, \
    expires_at = ?3, max_views = ?4, max_downloads = ?5, is_active = ?6, show_owner = ?7, \
    alias = ?8, notify_downloads = ?12, delete_on_expiry = ?13, \
    updated_at = ?9 WHERE id = ?10 AND owner_id = ?11";

const SET_PASSWORD: &str = "UPDATE shares SET password_hash = ?1, updated_at = ?2 \
    WHERE id = ?3 AND owner_id = ?4";

const TOUCH: &str = "UPDATE shares SET updated_at = ?1 WHERE id = ?2 AND owner_id = ?3";

const REVOKE_GRANTS: &str = "UPDATE share_grants SET revoked_at = ?2 \
    WHERE share_id = ?1 AND revoked_at IS NULL";

const DELETE_ITEM: &str = "DELETE FROM share_items WHERE id = ?1 AND share_id = ?2";

const DELETE_SHARE: &str = "DELETE FROM shares WHERE id = ?1 AND owner_id = ?2";

pub struct InsertShare<'a> {
    pub id: ShareId,
    pub owner: UserId,
    pub public_id: &'a str,
    pub alias: &'a str,
    pub name: Option<&'a str>,
    pub description: Option<&'a str>,
    pub password_hash: Option<&'a str>,
    pub expires_at: Option<Timestamp>,
    pub max_views: Option<i64>,
    pub max_downloads: Option<i64>,
    pub show_owner: bool,
    pub notify_downloads: bool,
    pub delete_on_expiry: bool,
    pub at: Timestamp,
}

pub struct StoredShare<'a> {
    pub name: Option<&'a str>,
    pub description: Option<&'a str>,
    pub expires_at: Option<Timestamp>,
    pub max_views: Option<i64>,
    pub max_downloads: Option<i64>,
    pub is_active: bool,
    pub show_owner: bool,
    pub notify_downloads: bool,
    pub delete_on_expiry: bool,
    pub alias: &'a str,
}

pub async fn find_owned<'e, E>(
    executor: E,
    owner: UserId,
    id: ShareId,
) -> Result<Option<ShareRecord>, ShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query(FIND_OWNED)
        .bind(id.to_string())
        .bind(owner.to_string())
        .fetch_optional(executor)
        .await?;
    row.as_ref().map(record_from).transpose()
}

pub async fn list<'e, E>(
    executor: E,
    owner: UserId,
    page: &PageRequest,
) -> Result<Vec<ShareRecord>, ShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let mut query = QueryBuilder::<Sqlite>::new(LIST_PREFIX);
    query.push_bind(owner.to_string());
    page.push_keyset(&mut query, Conjunction::And);
    page.push_order_and_limit(&mut query);
    let rows = query.build().fetch_all(executor).await?;
    rows.iter().map(record_from).collect()
}

pub async fn count<'e, E>(executor: E, owner: UserId) -> Result<u64, ShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM shares WHERE owner_id = ?1")
        .bind(owner.to_string())
        .fetch_one(executor)
        .await?;
    u64::try_from(total).map_err(|_| invariant("count"))
}

pub async fn items<'e, E>(
    executor: E,
    owner: UserId,
    id: ShareId,
) -> Result<Vec<ShareItemRecord>, ShareError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query(ITEMS)
        .bind(id.to_string())
        .bind(owner.to_string())
        .fetch_all(executor)
        .await?;
    rows.iter().map(item_from).collect()
}

/// `None` when the file does not exist for this owner; `Some(true)` when it
/// sits below a folder that is being deleted.
pub async fn file_hidden(
    connection: &mut SqliteConnection,
    owner: UserId,
    id: FileId,
) -> Result<Option<bool>, ShareError> {
    let hidden: Option<i64> = sqlx::query_scalar(FILE_VISIBILITY)
        .bind(id.to_string())
        .bind(owner.to_string())
        .fetch_optional(connection)
        .await?;
    Ok(hidden.map(|hidden| hidden != 0))
}

pub async fn alias_taken(
    connection: &mut SqliteConnection,
    alias: &str,
) -> Result<bool, ShareError> {
    let taken: i64 = sqlx::query_scalar(ALIAS_TAKEN)
        .bind(alias)
        .fetch_one(connection)
        .await?;
    Ok(taken != 0)
}

pub async fn insert(
    connection: &mut SqliteConnection,
    share: &InsertShare<'_>,
) -> Result<(), ShareError> {
    sqlx::query(INSERT_SHARE)
        .bind(share.id.to_string())
        .bind(share.owner.to_string())
        .bind(share.public_id)
        .bind(share.alias)
        .bind(share.name)
        .bind(share.description)
        .bind(share.password_hash)
        .bind(share.expires_at.map(|at| at.to_string()))
        .bind(share.max_views)
        .bind(share.max_downloads)
        .bind(i64::from(share.show_owner))
        .bind(share.at.to_string())
        .bind(i64::from(share.notify_downloads))
        .bind(i64::from(share.delete_on_expiry))
        .execute(connection)
        .await?;
    Ok(())
}

pub enum NewItem {
    File(FileId),
    Folder(FolderId),
}

/// Returns `false` when the item was already part of the share.
pub async fn insert_item(
    connection: &mut SqliteConnection,
    id: ShareItemId,
    share: ShareId,
    item: &NewItem,
    at: Timestamp,
) -> Result<bool, ShareError> {
    let (kind, file, folder) = match item {
        NewItem::File(file) => (ShareItemKind::File, Some(file.to_string()), None),
        NewItem::Folder(folder) => (ShareItemKind::Folder, None, Some(folder.to_string())),
    };
    let result = sqlx::query(INSERT_ITEM)
        .bind(id.to_string())
        .bind(share.to_string())
        .bind(kind.as_str())
        .bind(file)
        .bind(folder)
        .bind(at.to_string())
        .execute(connection)
        .await?;
    Ok(result.rows_affected() == 1)
}

pub async fn count_items(
    connection: &mut SqliteConnection,
    share: ShareId,
) -> Result<u64, ShareError> {
    let total: i64 = sqlx::query_scalar(COUNT_ITEMS)
        .bind(share.to_string())
        .fetch_one(connection)
        .await?;
    u64::try_from(total).map_err(|_| invariant("item_count"))
}

pub async fn update(
    connection: &mut SqliteConnection,
    owner: UserId,
    id: ShareId,
    stored: &StoredShare<'_>,
    at: Timestamp,
) -> Result<(), ShareError> {
    let result = sqlx::query(UPDATE_SHARE)
        .bind(stored.name)
        .bind(stored.description)
        .bind(stored.expires_at.map(|at| at.to_string()))
        .bind(stored.max_views)
        .bind(stored.max_downloads)
        .bind(i64::from(stored.is_active))
        .bind(i64::from(stored.show_owner))
        .bind(stored.alias)
        .bind(at.to_string())
        .bind(id.to_string())
        .bind(owner.to_string())
        .bind(i64::from(stored.notify_downloads))
        .bind(i64::from(stored.delete_on_expiry))
        .execute(connection)
        .await?;
    one_row(result.rows_affected())
}

pub async fn set_password(
    connection: &mut SqliteConnection,
    owner: UserId,
    id: ShareId,
    password_hash: Option<&str>,
    at: Timestamp,
) -> Result<(), ShareError> {
    let result = sqlx::query(SET_PASSWORD)
        .bind(password_hash)
        .bind(at.to_string())
        .bind(id.to_string())
        .bind(owner.to_string())
        .execute(connection)
        .await?;
    one_row(result.rows_affected())
}

pub async fn touch(
    connection: &mut SqliteConnection,
    owner: UserId,
    id: ShareId,
    at: Timestamp,
) -> Result<(), ShareError> {
    let result = sqlx::query(TOUCH)
        .bind(at.to_string())
        .bind(id.to_string())
        .bind(owner.to_string())
        .execute(connection)
        .await?;
    one_row(result.rows_affected())
}

pub async fn revoke_grants(
    connection: &mut SqliteConnection,
    share: ShareId,
    at: Timestamp,
) -> Result<u64, ShareError> {
    let result = sqlx::query(REVOKE_GRANTS)
        .bind(share.to_string())
        .bind(at.to_string())
        .execute(connection)
        .await?;
    Ok(result.rows_affected())
}

pub async fn delete_item(
    connection: &mut SqliteConnection,
    share: ShareId,
    item: ShareItemId,
) -> Result<bool, ShareError> {
    let result = sqlx::query(DELETE_ITEM)
        .bind(item.to_string())
        .bind(share.to_string())
        .execute(connection)
        .await?;
    Ok(result.rows_affected() == 1)
}

pub async fn delete(
    connection: &mut SqliteConnection,
    owner: UserId,
    id: ShareId,
) -> Result<bool, ShareError> {
    let result = sqlx::query(DELETE_SHARE)
        .bind(id.to_string())
        .bind(owner.to_string())
        .execute(connection)
        .await?;
    Ok(result.rows_affected() == 1)
}

fn one_row(affected: u64) -> Result<(), ShareError> {
    if affected == 1 {
        Ok(())
    } else {
        Err(ShareError::NotFound)
    }
}

fn record_from(row: &SqliteRow) -> Result<ShareRecord, ShareError> {
    Ok(ShareRecord {
        id: parsed(row, "id")?,
        alias: column(row, "alias")?,
        name: column(row, "name")?,
        description: column(row, "description")?,
        password_protected: flag(row, "password_protected")?,
        expires_at: optional_parsed(row, "expires_at")?,
        max_views: column(row, "max_views")?,
        max_downloads: column(row, "max_downloads")?,
        view_count: column(row, "view_count")?,
        download_count: column(row, "download_count")?,
        is_active: flag(row, "is_active")?,
        suspended: flag(row, "suspended")?,
        show_owner: flag(row, "show_owner")?,
        notify_downloads: flag(row, "notify_downloads")?,
        delete_on_expiry: flag(row, "delete_on_expiry")?,
        item_count: column(row, "item_count")?,
        created_at: parsed(row, "created_at")?,
        updated_at: parsed(row, "updated_at")?,
        last_accessed_at: optional_parsed(row, "last_accessed_at")?,
    })
}

fn item_from(row: &SqliteRow) -> Result<ShareItemRecord, ShareError> {
    let kind: String = column(row, "kind")?;
    let kind = match kind.as_str() {
        "file" => ShareItemKind::File,
        "folder" => ShareItemKind::Folder,
        _ => return Err(invariant("item_type")),
    };
    Ok(ShareItemRecord {
        id: parsed(row, "id")?,
        kind,
        target_id: column(row, "target_id")?,
        name: column(row, "name")?,
        size_bytes: column(row, "size_bytes")?,
        file_count: column(row, "file_count")?,
        content_type: column(row, "content_type")?,
        added_at: parsed(row, "added_at")?,
    })
}

fn column<'r, T>(row: &'r SqliteRow, name: &'static str) -> Result<T, ShareError>
where
    T: sqlx::Decode<'r, Sqlite> + sqlx::Type<Sqlite>,
{
    row.try_get(name).map_err(|_| invariant(name))
}

fn parsed<T: FromStr>(row: &SqliteRow, name: &'static str) -> Result<T, ShareError> {
    let text: String = column(row, name)?;
    text.parse().map_err(|_| invariant(name))
}

fn optional_parsed<T: FromStr>(
    row: &SqliteRow,
    name: &'static str,
) -> Result<Option<T>, ShareError> {
    let text: Option<String> = column(row, name)?;
    text.map(|text| text.parse().map_err(|_| invariant(name)))
        .transpose()
}

fn flag(row: &SqliteRow, name: &'static str) -> Result<bool, ShareError> {
    let value: i64 = column(row, name)?;
    Ok(value != 0)
}

const fn invariant(column: &'static str) -> ShareError {
    ShareError::RepositoryInvariant { column }
}
