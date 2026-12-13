//! The folder walks an archive reads, shared by every archive that holds a
//! folder: the public share archive and the owner's own archive of My Files.
//! Both are scoped to one owner at every level and skip folders that are
//! being deleted, with everything below them.

// Every folder below `?2` that is not being deleted, parents before their
// children, bounded by the nesting depth `?3` and by `?4` rows.
pub(crate) const SUBTREE_FOLDERS: &str =
    "WITH RECURSIVE walk(id, parent_id, name, name_normalized, level) AS ( \
    SELECT id, parent_id, name, name_normalized, 0 FROM folders \
     WHERE owner_id = ?1 AND id = ?2 AND deleting = 0 \
    UNION ALL \
    SELECT c.id, c.parent_id, c.name, c.name_normalized, w.level + 1 FROM folders c \
      JOIN walk w ON c.parent_id = w.id WHERE c.owner_id = ?1 AND c.deleting = 0 AND w.level < ?3) \
    SELECT id, parent_id, name FROM walk WHERE level > 0 \
    ORDER BY level, name_normalized, id LIMIT ?4";

// The stored files in `?2` and every folder below it that is not being
// deleted, bounded by `?4` rows.
pub(crate) const SUBTREE_FILES: &str = "WITH RECURSIVE walk(id, level) AS ( \
    SELECT id, 0 FROM folders WHERE owner_id = ?1 AND id = ?2 AND deleting = 0 \
    UNION ALL \
    SELECT c.id, w.level + 1 FROM folders c JOIN walk w ON c.parent_id = w.id \
     WHERE c.owner_id = ?1 AND c.deleting = 0 AND w.level < ?3) \
    SELECT f.id AS id, f.folder_id AS folder_id, f.name AS name, \
     o.size_bytes AS size_bytes, o.object_key AS object_key, o.provider AS provider \
    FROM walk w JOIN files f ON f.folder_id = w.id AND f.owner_id = ?1 \
    JOIN storage_objects o ON o.id = f.storage_object_id \
    WHERE o.state = 'active' ORDER BY w.level, f.folder_id, f.name_normalized, f.id LIMIT ?4";
