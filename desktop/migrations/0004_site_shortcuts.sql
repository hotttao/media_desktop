-- Stable bit order defined by profile_domain::Shortcuts. Keep the four existing entries.
BEGIN IMMEDIATE;
ALTER TABLE browser_profiles ADD COLUMN site_shortcuts INTEGER NOT NULL DEFAULT 15
    CHECK (typeof(site_shortcuts) = 'integer' AND site_shortcuts BETWEEN 0 AND 511);
CREATE TRIGGER browser_profile_shortcuts_stopped
BEFORE UPDATE OF site_shortcuts ON browser_profiles
WHEN (OLD.phase <> 'stopped' OR NEW.phase <> 'stopped')
  AND NEW.site_shortcuts <> OLD.site_shortcuts
BEGIN
    SELECT RAISE(ABORT, 'site shortcuts can only change while stopped');
END;
PRAGMA user_version = 4;
COMMIT;
