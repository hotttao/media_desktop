-- Local SQLite contract. The migrator enables foreign keys per connection.
BEGIN IMMEDIATE;
CREATE TABLE browser_profiles (
    profile_id TEXT PRIMARY KEY NOT NULL
        CHECK (length(profile_id) = 32 AND profile_id NOT GLOB '*[^0-9a-f]*'
               AND instr(profile_id, char(0)) = 0),
    display_name TEXT NOT NULL
        CHECK (length(trim(display_name)) BETWEEN 1 AND 80 AND instr(display_name, char(0)) = 0),
    proxy_mode TEXT NOT NULL CHECK (proxy_mode IN ('direct', 'clash')),
    node_ref TEXT,
    revision INTEGER NOT NULL CHECK (revision > 0),
    phase TEXT NOT NULL CHECK (phase IN
        ('stopped', 'starting', 'running', 'stopping', 'uncertain', 'retired')),
    session_id TEXT UNIQUE,
    CHECK ((proxy_mode = 'direct' AND node_ref IS NULL) OR
           (proxy_mode = 'clash' AND node_ref IS NOT NULL
            AND length(node_ref) BETWEEN 1 AND 128
            AND node_ref NOT GLOB '*[^a-zA-Z0-9_-]*' AND instr(node_ref, char(0)) = 0)),
    CHECK ((phase IN ('stopped', 'retired') AND session_id IS NULL) OR
           (phase IN ('starting', 'running', 'stopping', 'uncertain') AND session_id IS NOT NULL
            AND length(session_id) = 32 AND session_id NOT GLOB '*[^0-9a-f]*'
            AND instr(session_id, char(0)) = 0))
) STRICT;

CREATE TRIGGER browser_profile_initial
BEFORE INSERT ON browser_profiles
WHEN NEW.phase <> 'stopped' OR NEW.revision <> 1
  OR EXISTS (SELECT 1 FROM browser_profiles WHERE profile_id = NEW.profile_id)
BEGIN
    SELECT RAISE(ABORT, 'invalid initial browser profile');
END;

CREATE TRIGGER browser_profile_transition
BEFORE UPDATE ON browser_profiles
WHEN NEW.profile_id <> OLD.profile_id OR NEW.revision <> OLD.revision + 1
  OR NOT (
    (OLD.phase = 'stopped' AND NEW.phase IN ('stopped', 'starting', 'retired')) OR
    (OLD.phase = 'starting' AND NEW.phase IN ('running', 'stopping', 'uncertain', 'stopped')) OR
    (OLD.phase = 'running' AND NEW.phase IN ('stopping', 'uncertain', 'stopped')) OR
    (OLD.phase = 'stopping' AND NEW.phase IN ('uncertain', 'stopped')) OR
    (OLD.phase = 'uncertain' AND NEW.phase IN ('stopping', 'stopped'))
  )
  OR (OLD.session_id IS NOT NULL AND NEW.session_id IS NOT NULL AND NEW.session_id <> OLD.session_id)
  OR ((OLD.phase <> 'stopped' OR NEW.phase <> 'stopped') AND
      (NEW.proxy_mode <> OLD.proxy_mode OR NEW.node_ref IS NOT OLD.node_ref
       OR NEW.display_name <> OLD.display_name))
BEGIN
    SELECT RAISE(ABORT, 'invalid browser profile change');
END;

CREATE TRIGGER browser_profile_keep_identity
BEFORE DELETE ON browser_profiles
BEGIN
    SELECT RAISE(ABORT, 'retire browser profiles instead of deleting them');
END;
PRAGMA user_version = 1;
COMMIT;
