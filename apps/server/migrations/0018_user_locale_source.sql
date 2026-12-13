-- Whether a user's language is their own choice ('user') or follows the
-- instance default language ('default'). Rows that follow the default have
-- their locale rewritten whenever the default changes, so every reader keeps
-- reading user_preferences.locale. Existing rows keep their language as chosen.
ALTER TABLE user_preferences
    ADD COLUMN locale_source TEXT NOT NULL DEFAULT 'user'
        CHECK (locale_source IN ('user', 'default'));
