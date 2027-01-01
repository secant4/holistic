-- DeckCtrl became DeskCtrl.
ALTER TABLE deck_profiles RENAME TO desk_profiles;

-- Where a clip comes from, so a game never looks like a desktop recording.
ALTER TABLE clips RENAME COLUMN game TO game_name;
ALTER TABLE clips ADD COLUMN source_kind TEXT NOT NULL DEFAULT 'unknown'
    CHECK (source_kind IN ('game', 'desktop', 'browser', 'unknown'));
UPDATE clips SET source_kind = 'game' WHERE game_name <> '';
