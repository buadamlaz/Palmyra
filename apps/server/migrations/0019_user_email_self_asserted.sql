-- An account that changed its own e-mail address on its profile has not proved it
-- owns that address. Such an address never links a single sign-on identity by
-- e-mail; a verified change (the e-mail change link) clears the mark.
ALTER TABLE users ADD COLUMN email_self_asserted INTEGER NOT NULL DEFAULT 0
    CHECK (email_self_asserted IN (0, 1));
