-- Selection only. Session readiness is never persisted.
BEGIN IMMEDIATE;
ALTER TABLE browser_profiles ADD COLUMN side_panel INTEGER NOT NULL DEFAULT 0
    CHECK (side_panel IN (0, 1));
ALTER TABLE browser_profiles ADD COLUMN cookie_bridge INTEGER NOT NULL DEFAULT 0
    CHECK (cookie_bridge IN (0, 1));

CREATE TRIGGER browser_profile_extensions_stopped
BEFORE UPDATE OF side_panel, cookie_bridge ON browser_profiles
WHEN (OLD.phase <> 'stopped' OR NEW.phase <> 'stopped')
  AND (NEW.side_panel <> OLD.side_panel OR NEW.cookie_bridge <> OLD.cookie_bridge)
BEGIN
    SELECT RAISE(ABORT, 'extensions can only change while stopped');
END;
PRAGMA user_version = 3;
COMMIT;
