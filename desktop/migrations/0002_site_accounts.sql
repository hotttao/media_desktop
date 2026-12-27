-- Only local references. No login data or platform credentials.
BEGIN IMMEDIATE;
CREATE TABLE site_accounts (
    account_id TEXT PRIMARY KEY NOT NULL
        CHECK (length(account_id) = 32 AND account_id NOT GLOB '*[^0-9a-f]*'
               AND instr(account_id, char(0)) = 0),
    profile_id TEXT NOT NULL REFERENCES browser_profiles(profile_id),
    site_key TEXT NOT NULL CHECK (length(site_key) BETWEEN 1 AND 64
        AND site_key NOT GLOB '*[^a-z0-9_-]*' AND instr(site_key, char(0)) = 0),
    subject_ref TEXT NOT NULL CHECK (length(trim(subject_ref)) > 0 AND instr(subject_ref, char(0)) = 0),
    revision INTEGER NOT NULL CHECK (revision > 0),
    revoked INTEGER NOT NULL CHECK (revoked IN (0, 1)),
    observed_session_id TEXT NOT NULL,
    last_observation TEXT NOT NULL CHECK (last_observation IN ('matched', 'signed_out', 'mismatch', 'unknown')),
    observed_at_ms INTEGER NOT NULL CHECK (observed_at_ms > 0)
) STRICT;

CREATE UNIQUE INDEX active_site_per_profile ON site_accounts(profile_id, site_key) WHERE revoked = 0;
CREATE UNIQUE INDEX active_subject_per_site ON site_accounts(site_key, subject_ref) WHERE revoked = 0;

CREATE TRIGGER site_account_initial
BEFORE INSERT ON site_accounts
WHEN NEW.revision <> 1 OR NEW.revoked <> 0 OR NEW.last_observation <> 'matched'
  OR EXISTS (SELECT 1 FROM site_accounts WHERE account_id = NEW.account_id
      OR (revoked = 0 AND site_key = NEW.site_key
          AND (profile_id = NEW.profile_id OR subject_ref = NEW.subject_ref)))
  OR NOT EXISTS (SELECT 1 FROM browser_profiles WHERE profile_id = NEW.profile_id
      AND phase = 'running' AND session_id = NEW.observed_session_id)
BEGIN
    SELECT RAISE(ABORT, 'invalid account binding');
END;

CREATE TRIGGER site_account_transition
BEFORE UPDATE ON site_accounts
WHEN OLD.revoked = 1 OR NEW.account_id <> OLD.account_id OR NEW.revision <> OLD.revision + 1
  OR NEW.profile_id <> OLD.profile_id OR NEW.site_key <> OLD.site_key OR NEW.subject_ref <> OLD.subject_ref
  OR (NEW.revoked = 0 AND NOT EXISTS (
      SELECT 1 FROM browser_profiles WHERE profile_id = OLD.profile_id
      AND phase = 'running' AND session_id = NEW.observed_session_id))
  OR (NEW.revoked = 1 AND (
      NEW.last_observation <> OLD.last_observation OR NEW.observed_at_ms <> OLD.observed_at_ms
      OR NEW.observed_session_id <> OLD.observed_session_id OR NOT EXISTS (
          SELECT 1 FROM browser_profiles WHERE profile_id = OLD.profile_id AND phase = 'stopped')))
BEGIN
    SELECT RAISE(ABORT, 'invalid account change');
END;

CREATE TRIGGER site_account_keep_identity
BEFORE DELETE ON site_accounts
BEGIN
    SELECT RAISE(ABORT, 'revoke site accounts instead of deleting them');
END;

CREATE TRIGGER browser_profile_require_unbound
BEFORE UPDATE OF phase ON browser_profiles
WHEN NEW.phase = 'retired' AND EXISTS (
    SELECT 1 FROM site_accounts WHERE profile_id = OLD.profile_id AND revoked = 0)
BEGIN
    SELECT RAISE(ABORT, 'profile still has site accounts');
END;
PRAGMA user_version = 2;
COMMIT;
