"""Run the local SQL contracts against disposable in-memory databases."""
from pathlib import Path
import sqlite3
import unittest


MIGRATIONS = Path(__file__).resolve().parents[2] / "desktop" / "migrations"


class LocalSchema(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(":memory:", isolation_level=None)
        self.addCleanup(self.db.close)
        self.execute = self.db.execute
        self.execute("PRAGMA foreign_keys = ON")
        for migration in sorted(MIGRATIONS.glob("*.sql")):
            self.db.executescript(migration.read_text(encoding="utf-8"))
        self.create("a" * 32)
        self.create("b" * 32)

    def create(self, profile, mode="direct", node=None):
        self.execute(
            """INSERT INTO browser_profiles
               (profile_id, display_name, proxy_mode, node_ref, revision, phase)
               VALUES (?, '本机', ?, ?, 1, 'stopped')""", (profile, mode, node)
        )

    def reject(self, sql, *args):
        with self.assertRaises(sqlite3.IntegrityError):
            self.execute(sql, args)


class ProfileSchema(LocalSchema):
    def test_invalid_proxy_and_directory_keys(self):
        for profile, mode, node in [
            ("../" + "a" * 29, "direct", None),
            ("c" * 32, "direct", "node1"),
            ("c" * 32, "clash", None),
            ("c" * 32, "clash", "http://invalid"),
        ]:
            with self.subTest(profile=profile, mode=mode, node=node):
                with self.assertRaises(sqlite3.IntegrityError):
                    self.create(profile, mode, node)
        self.create("c" * 32, "clash", "node_1")

    def test_only_one_owner_and_only_current_session_can_release(self):
        profile, first, second = "a" * 32, "1" * 32, "2" * 32
        start = """UPDATE browser_profiles SET phase='starting', session_id=?, revision=revision+1
                   WHERE profile_id=? AND phase='stopped' AND revision=?"""
        release = """UPDATE browser_profiles SET phase='stopped', session_id=NULL, revision=revision+1
                     WHERE profile_id=? AND session_id=? AND revision=?"""
        self.assertEqual(self.execute(start, (first, profile, 1)).rowcount, 1)
        self.assertEqual(self.execute(start, (second, profile, 1)).rowcount, 0)
        self.reject(start, first, "b" * 32, 1)
        self.reject("UPDATE browser_profiles SET phase='running', session_id=?, revision=3 WHERE profile_id=?",
                    second, profile)
        self.execute("UPDATE browser_profiles SET phase='uncertain', revision=3 WHERE profile_id=?", (profile,))
        self.assertEqual(self.execute(start, (second, profile, 3)).rowcount, 0)
        self.reject("""UPDATE browser_profiles SET phase='stopped', session_id=NULL,
                       proxy_mode='clash', node_ref='node2', revision=4 WHERE profile_id=?""", profile)
        self.assertEqual(self.execute(release, (profile, first, 3)).rowcount, 1)
        self.assertEqual(self.execute(start, (second, profile, 4)).rowcount, 1)
        self.assertEqual(self.execute(release, (profile, first, 5)).rowcount, 0)

    def test_extensions_are_booleans_and_can_only_change_between_stopped_snapshots(self):
        profile, session = "a" * 32, "1" * 32
        for column in ("side_panel", "cookie_bridge"):
            for invalid in (None, -1, 2, 0.5, "true"):
                with self.subTest(column=column, invalid=invalid):
                    self.reject(f"UPDATE browser_profiles SET {column}=?, revision=2 WHERE profile_id=?",
                                invalid, profile)
        self.reject("UPDATE browser_profiles SET side_panel=1 WHERE profile_id=?", profile)
        self.reject("""UPDATE browser_profiles SET phase='retired', cookie_bridge=1, revision=2
                       WHERE profile_id=?""", profile)
        self.reject("""UPDATE browser_profiles SET phase='starting', session_id=?, side_panel=1,
                       revision=2 WHERE profile_id=?""", session, profile)
        self.execute("""UPDATE browser_profiles SET phase='starting', session_id=?,
                        revision=2 WHERE profile_id=?""", (session, profile))
        self.reject("""UPDATE browser_profiles SET phase='running', cookie_bridge=1,
                       revision=3 WHERE profile_id=?""", profile)
        self.reject("""UPDATE browser_profiles SET phase='stopped', session_id=NULL,
                       side_panel=1, revision=3 WHERE profile_id=?""", profile)
        self.execute("""UPDATE browser_profiles SET phase='stopped', session_id=NULL,
                        revision=3 WHERE profile_id=?""", (profile,))
        self.execute("""UPDATE browser_profiles SET side_panel=1, cookie_bridge=1,
                        revision=4 WHERE profile_id=?""", (profile,))
        self.assertEqual(self.execute("""SELECT side_panel, cookie_bridge FROM browser_profiles
                                         ORDER BY profile_id""").fetchall(), [(1, 1), (0, 0)])

    def test_retirement_is_terminal(self):
        profile = "a" * 32
        self.reject("UPDATE browser_profiles SET display_name='x' WHERE profile_id=?", profile)
        self.execute("UPDATE browser_profiles SET phase='retired', revision=2 WHERE profile_id=?", (profile,))
        self.reject("UPDATE browser_profiles SET phase='stopped', revision=3 WHERE profile_id=?", profile)
        self.reject("DELETE FROM browser_profiles WHERE profile_id=?", profile)
        self.reject("""INSERT OR REPLACE INTO browser_profiles
                       (profile_id,display_name,proxy_mode,revision,phase)
                       VALUES (?, 'reused', 'direct', 1, 'stopped')""", profile)
        with self.assertRaises(sqlite3.IntegrityError):
            self.create(profile)
