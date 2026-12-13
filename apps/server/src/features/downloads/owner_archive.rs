//! My Files as one ZIP: the files and folders an owner selected, each folder
//! with everything below it that is not being deleted. Every id is resolved
//! for its owner only, so another user's id answers exactly like a missing
//! one, and an item that lies inside another selected folder is written once.

use std::collections::{HashMap, HashSet};

use sqlx::sqlite::SqliteRow;
use sqlx::{Row, Sqlite};

use super::archive::{ArchivePlan, ArchiveSource, PlanError, PreparedArchive};
use super::error::DownloadError;
use super::service::DownloadService;
use super::walk::{SUBTREE_FILES, SUBTREE_FOLDERS};
use super::zip::{sanitize_segment, NodeId};
use crate::features::files::FileId;
use crate::features::folders::visibility::folder_hidden_sql;
use crate::features::folders::{FolderId, MAX_FOLDER_DEPTH};
use crate::features::users::model::UserId;

/// Ids one owner archive request may name, files and folders together.
pub const MAX_ARCHIVE_IDS: usize = 1000;

const SELECTED_FILE: &str = concat!(
    "SELECT f.folder_id AS folder_id, f.name AS name, o.size_bytes AS size_bytes, \
     o.object_key AS object_key, o.provider AS provider \
       FROM files f JOIN storage_objects o ON o.id = f.storage_object_id \
      WHERE f.id = ?1 AND f.owner_id = ?2 AND o.state = 'active' AND NOT ",
    folder_hidden_sql!("f.folder_id", "f.owner_id")
);

const SELECTED_FOLDER: &str = concat!(
    "SELECT d.name FROM folders d WHERE d.id = ?1 AND d.owner_id = ?2 AND NOT ",
    folder_hidden_sql!("d.id", "d.owner_id")
);

/// What an owner archive request names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArchiveSelection {
    pub files: Vec<String>,
    pub folders: Vec<String>,
}

impl ArchiveSelection {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.folders.is_empty()
    }
}

/// An owner archive ready to stream.
pub struct OwnerArchive {
    /// The name of the selected folder when the selection is that one folder.
    pub folder_name: Option<String>,
    pub prepared: PreparedArchive,
}

/// One stored file as the archive reads it.
struct Stored {
    folder: Option<String>,
    name: String,
    source: ArchiveSource,
}

/// One folder below a selected folder.
struct SubFolder {
    id: String,
    parent: String,
    name: String,
}

/// One selected item.
enum Top {
    File(Stored),
    Folder { id: String, name: String },
}

impl From<PlanError> for DownloadError {
    fn from(error: PlanError) -> Self {
        match error {
            PlanError::TooManyEntries { limit } => Self::ArchiveTooLarge { limit },
            PlanError::Unnameable => corrupt("archive_name"),
        }
    }
}

impl DownloadService {
    /// Resolves every selected id for `owner`, lays the archive out and
    /// prepares it under one download permit. Nothing is read from storage
    /// before the response streams.
    pub async fn owner_archive(
        &self,
        owner: UserId,
        selection: &ArchiveSelection,
    ) -> Result<OwnerArchive, DownloadError> {
        let tops = self.selected_tops(owner, selection).await?;
        let folder_name = match tops.as_slice() {
            [Top::Folder { name, .. }] => Some(sanitize_segment(name)),
            _ => None,
        };
        let plan = self.owner_plan(owner, &tops).await?;
        let prepared = self.prepare_archive(plan).await?;
        Ok(OwnerArchive {
            folder_name: folder_name.filter(|name| !name.is_empty()),
            prepared,
        })
    }

    async fn selected_tops(
        &self,
        owner: UserId,
        selection: &ArchiveSelection,
    ) -> Result<Vec<Top>, DownloadError> {
        let reader = self.pools().reader().executor();
        let owner = owner.to_string();
        let mut tops = Vec::new();
        let mut seen = HashSet::new();
        for file in &selection.files {
            let file = file
                .parse::<FileId>()
                .map_err(|_| DownloadError::NotFound)?
                .to_string();
            if !seen.insert(file.clone()) {
                continue;
            }
            let row = sqlx::query(SELECTED_FILE)
                .bind(&file)
                .bind(&owner)
                .fetch_optional(reader)
                .await?
                .ok_or(DownloadError::NotFound)?;
            tops.push(Top::File(stored_from(&row)?));
        }
        for folder in &selection.folders {
            let folder = folder
                .parse::<FolderId>()
                .map_err(|_| DownloadError::FolderNotFound)?
                .to_string();
            if !seen.insert(folder.clone()) {
                continue;
            }
            let name: String = sqlx::query_scalar(SELECTED_FOLDER)
                .bind(&folder)
                .bind(&owner)
                .fetch_optional(reader)
                .await?
                .ok_or(DownloadError::FolderNotFound)?;
            tops.push(Top::Folder { id: folder, name });
        }
        Ok(tops)
    }

    /// A selected folder becomes a directory holding its whole tree; a
    /// selected file sits at the root. An item that already lies inside
    /// another selected folder is written once, inside that folder.
    async fn owner_plan(&self, owner: UserId, tops: &[Top]) -> Result<ArchivePlan, DownloadError> {
        let reader = self.pools().reader().executor();
        let owner = owner.to_string();
        let limit = i64::from(self.zip_max_entries()).saturating_add(1);
        let mut trees: HashMap<&str, (Vec<SubFolder>, Vec<Stored>)> = HashMap::new();
        for top in tops {
            if let Top::Folder { id, .. } = top {
                let folders = sqlx::query(SUBTREE_FOLDERS)
                    .bind(&owner)
                    .bind(id)
                    .bind(MAX_FOLDER_DEPTH)
                    .bind(limit)
                    .fetch_all(reader)
                    .await?;
                let files = sqlx::query(SUBTREE_FILES)
                    .bind(&owner)
                    .bind(id)
                    .bind(MAX_FOLDER_DEPTH)
                    .bind(limit)
                    .fetch_all(reader)
                    .await?;
                let folders = folders
                    .iter()
                    .map(sub_folder_from)
                    .collect::<Result<Vec<_>, _>>()?;
                let files = files
                    .iter()
                    .map(stored_from)
                    .collect::<Result<Vec<_>, _>>()?;
                trees.insert(id.as_str(), (folders, files));
            }
        }
        let below: HashSet<&str> = trees
            .values()
            .flat_map(|(folders, _)| folders.iter().map(|folder| folder.id.as_str()))
            .collect();
        let mut covered = below.clone();
        covered.extend(trees.keys().copied());

        let mut plan = ArchivePlan::new(self.zip_max_entries());
        for top in tops {
            match top {
                Top::File(stored) => {
                    if stored
                        .folder
                        .as_deref()
                        .is_some_and(|folder| covered.contains(folder))
                    {
                        continue;
                    }
                    plan.file(None, &stored.name, stored.source.clone())?;
                }
                Top::Folder { id, name } => {
                    if below.contains(id.as_str()) {
                        continue;
                    }
                    let Some((subfolders, subfiles)) = trees.get(id.as_str()) else {
                        continue;
                    };
                    let root = plan.directory(None, name)?;
                    let mut nodes: HashMap<&str, NodeId> = HashMap::from([(id.as_str(), root)]);
                    for folder in subfolders {
                        let Some(&parent) = nodes.get(folder.parent.as_str()) else {
                            continue;
                        };
                        let node = plan.directory(Some(parent), &folder.name)?;
                        nodes.insert(folder.id.as_str(), node);
                    }
                    for stored in subfiles {
                        let Some(&parent) = stored
                            .folder
                            .as_deref()
                            .and_then(|folder| nodes.get(folder))
                        else {
                            continue;
                        };
                        plan.file(Some(parent), &stored.name, stored.source.clone())?;
                    }
                }
            }
        }
        Ok(plan)
    }
}

const fn corrupt(column: &'static str) -> DownloadError {
    DownloadError::CorruptRecord { column }
}

fn column<'r, T>(row: &'r SqliteRow, name: &'static str) -> Result<T, DownloadError>
where
    T: sqlx::Decode<'r, Sqlite> + sqlx::Type<Sqlite>,
{
    row.try_get(name).map_err(|_| corrupt(name))
}

fn stored_from(row: &SqliteRow) -> Result<Stored, DownloadError> {
    let size: i64 = column(row, "size_bytes")?;
    let size = u64::try_from(size).map_err(|_| corrupt("size_bytes"))?;
    Ok(Stored {
        folder: column(row, "folder_id")?,
        name: column(row, "name")?,
        source: ArchiveSource {
            object_key: column(row, "object_key")?,
            provider: column(row, "provider")?,
            size,
        },
    })
}

fn sub_folder_from(row: &SqliteRow) -> Result<SubFolder, DownloadError> {
    Ok(SubFolder {
        id: column(row, "id")?,
        parent: column(row, "parent_id")?,
        name: column(row, "name")?,
    })
}
