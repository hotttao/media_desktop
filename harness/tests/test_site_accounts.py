from test_schema import LocalSchema


class SiteAccountSchema(LocalSchema):
    insert = """INSERT INTO site_accounts
                (account_id,profile_id,site_key,subject_ref,revision,revoked,
                 observed_session_id,last_observation,observed_at_ms)
                VALUES (?,?,?,?,1,0,?,'matched',1000)"""

    def start(self, profile, session):
        self.execute("""UPDATE browser_profiles SET phase='starting',
                        session_id=?, revision=revision+1 WHERE profile_id=?""", (session, profile))
        self.execute("""UPDATE browser_profiles SET phase='running',
                        revision=revision+1 WHERE profile_id=?""", (profile,))

    def exit_session(self, profile):
        self.execute("""UPDATE browser_profiles SET phase='stopped', session_id=NULL,
                        revision=revision+1 WHERE profile_id=?""", (profile,))

    def setUp(self):
        super().setUp()
        self.a, self.b = "a" * 32, "b" * 32
        self.first, self.second = "1" * 32, "2" * 32
        self.start(self.a, self.first)
        self.start(self.b, self.second)
        self.account = "c" * 32
        self.execute(self.insert, (self.account, self.a, "doubao", "user-1", self.first))

    def test_cross_site_sharing_and_same_site_isolation(self):
        self.reject(self.insert, "d" * 32, self.a, "doubao", "user-2", self.first)
        self.reject(self.insert, "d" * 32, self.b, "doubao", "user-1", self.second)
        self.execute(self.insert, ("d" * 32, self.a, "muse", "user-1", self.first))
        self.execute(self.insert, ("e" * 32, self.b, "doubao", "user-2", self.second))
        self.assertEqual(self.execute("SELECT count(*) FROM site_accounts").fetchone(), (3,))

    def test_previous_browser_cannot_verify_or_rebind(self):
        self.exit_session(self.a)
        self.start(self.a, "3" * 32)
        self.reject(self.insert, "d" * 32, self.a, "muse", "user-1", self.first)
        self.reject("UPDATE site_accounts SET last_observation='matched', revision=2")
        self.reject("UPDATE site_accounts SET observed_session_id=?, subject_ref='user-2', revision=2",
                    "3" * 32)
        self.execute("""UPDATE site_accounts SET observed_session_id=?, last_observation='mismatch',
                        revision=2, observed_at_ms=2000""", ("3" * 32,))
        self.assertEqual(self.execute("SELECT subject_ref FROM site_accounts").fetchone(), ("user-1",))

    def test_retirement_requires_explicit_unbinding(self):
        retire = "UPDATE browser_profiles SET phase='retired', revision=revision+1 WHERE profile_id=?"
        unbind = "UPDATE site_accounts SET revoked=1, revision=2"
        self.reject(unbind)
        self.exit_session(self.a)
        self.reject(retire, self.a)
        self.execute(unbind)
        self.reject("DELETE FROM site_accounts")
        self.reject("UPDATE site_accounts SET revoked=0, revision=3")
        self.execute(retire, (self.a,))
        self.reject(self.insert, self.account, self.b, "doubao", "user-1", self.second)
        self.execute(self.insert, ("f" * 32, self.b, "doubao", "user-1", self.second))
