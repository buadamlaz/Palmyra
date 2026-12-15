-- A file sent through a receive link keeps the folder it was in on the
-- uploader's computer, so a folder (an InDesign package with its Links, say)
-- arrives with the same tree. `directory` is the display path below the upload
-- root, `/`-separated, empty for a file sent on its own; `directory_normalized`
-- is the same path in the normalized form names are compared in. A name is now
-- unique within its directory instead of within the whole link.
ALTER TABLE received_files ADD COLUMN directory TEXT NOT NULL DEFAULT ''
    CHECK (length(directory) <= 1024);
ALTER TABLE received_files ADD COLUMN directory_normalized TEXT NOT NULL DEFAULT ''
    CHECK (length(directory_normalized) <= 1024);

DROP INDEX ux_received_files_name;
CREATE UNIQUE INDEX ux_received_files_name
    ON received_files(reverse_share_id, directory_normalized, name_normalized);
