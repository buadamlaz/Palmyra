-- When the owner was last mailed about files arriving through a link.
-- Notifications are throttled per link; the next mail after a quiet period
-- lists every file received since this moment.
ALTER TABLE reverse_shares ADD COLUMN owner_notified_at TEXT NULL;

-- Links being deleted, for the pass that purges them once nothing refers
-- to them any more.
CREATE INDEX ix_reverse_shares_deleting
    ON reverse_shares(suspended_at) WHERE suspended_reason = 'deleting';

-- Anonymous transfers that may still hold room on their link: the link
-- usage query and the idle-item pass start here.
CREATE INDEX ix_transfer_sessions_rs_live
    ON transfer_sessions(reverse_share_upload_session_id)
    WHERE reverse_share_upload_session_id IS NOT NULL
      AND state IN ('created','uploading','finalizing','failed');

-- Recent upload activity of an anonymous upload session.
CREATE INDEX ix_tus_uploads_rs_session
    ON tus_uploads(reverse_share_upload_session_id, updated_at)
    WHERE reverse_share_upload_session_id IS NOT NULL;

-- Ended upload sessions by age, for the pass that removes old ones.
CREATE INDEX ix_rs_upload_sessions_ended
    ON reverse_share_upload_sessions(expires_at) WHERE state <> 'active';
