use std::sync::Arc;

use profile_domain::{Change, Settings, validate_id};
pub use profile_domain::{
    Error, ErrorKind, Extensions, Phase, Profile, Proxy, Repository, Shortcuts, validate_node_ref,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SubscriptionAction {
    #[default]
    Check,
    Disable,
    Hourly,
    SixHours,
    Daily,
    Now,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NodeReport {
    pub nodes: Vec<(String, String)>,
    pub subscription_available: bool,
    pub interval_minutes: u32,
    pub subscription_failed: bool,
    pub updated_at: u64,
}

/// Local proxy discovery owns the last successful snapshot. Failed refreshes must retain it.
pub trait NodeCatalog: Send + Sync {
    /// Only stable references and display names may leave the catalog.
    fn refresh(&self) -> Result<Vec<(String, String)>, Error>;
    fn keys(&self) -> Result<Vec<String>, Error>;
    fn sync(&self, action: SubscriptionAction) -> Result<NodeReport, Error> {
        if action != SubscriptionAction::Check {
            return Err(ErrorKind::Precondition.into());
        }
        Ok(NodeReport {
            nodes: self.refresh()?,
            ..NodeReport::default()
        })
    }
}

struct FixedNodes(Vec<String>);

impl NodeCatalog for FixedNodes {
    fn refresh(&self) -> Result<Vec<(String, String)>, Error> {
        Ok(self
            .0
            .iter()
            .map(|key| (key.clone(), key.clone()))
            .collect())
    }

    fn keys(&self) -> Result<Vec<String>, Error> {
        Ok(self.0.clone())
    }
}

#[derive(Clone)]
pub struct ProfileService {
    repo: Arc<dyn Repository>,
    catalog: Arc<dyn NodeCatalog>,
}

impl ProfileService {
    pub fn new(repo: Arc<dyn Repository>, nodes: Vec<String>) -> Self {
        Self::with_catalog(repo, Arc::new(FixedNodes(nodes)))
    }

    pub fn with_catalog(repo: Arc<dyn Repository>, catalog: Arc<dyn NodeCatalog>) -> Self {
        Self { repo, catalog }
    }

    pub fn sync_proxy_nodes(&self, action: SubscriptionAction) -> Result<NodeReport, Error> {
        self.catalog.sync(action)
    }

    pub fn refresh_proxy_nodes(&self) -> Result<Vec<(String, String)>, Error> {
        self.catalog.refresh()
    }

    fn settings(&self, name: &str, proxy: Proxy) -> Result<Settings, Error> {
        // A broken catalog must not block direct connections or repairs.
        let keys = match &proxy {
            Proxy::Direct => Vec::new(),
            Proxy::Clash(_) => self.catalog.keys()?,
        };
        Settings::new(name, proxy, &keys)
    }

    pub fn create(&self, id: &str, name: &str, proxy: Proxy) -> Result<Profile, Error> {
        self.create_with_extensions(id, name, proxy, Extensions::default())
    }

    pub fn create_with_extensions(
        &self,
        id: &str,
        name: &str,
        proxy: Proxy,
        extensions: Extensions,
    ) -> Result<Profile, Error> {
        self.create_configured(id, name, proxy, extensions, Shortcuts::default())
    }

    pub fn create_configured(
        &self,
        id: &str,
        name: &str,
        proxy: Proxy,
        extensions: Extensions,
        shortcuts: Shortcuts,
    ) -> Result<Profile, Error> {
        let settings = self
            .settings(name, proxy)?
            .with_extensions(extensions)
            .with_shortcuts(shortcuts);
        let profile = Profile::new(id, settings)?;
        self.repo.insert(&profile)?;
        Ok(profile)
    }

    pub fn get(&self, id: &str) -> Result<Profile, Error> {
        validate_id(id)?;
        self.repo.get(id)
    }

    pub fn list(&self) -> Result<Vec<Profile>, Error> {
        self.repo.list()
    }

    pub fn update(
        &self,
        id: &str,
        expected: i64,
        name: &str,
        proxy: Proxy,
    ) -> Result<Profile, Error> {
        self.update_with_extensions(id, expected, name, proxy, None)
    }

    pub fn update_with_extensions(
        &self,
        id: &str,
        expected: i64,
        name: &str,
        proxy: Proxy,
        extensions: Option<Extensions>,
    ) -> Result<Profile, Error> {
        self.update_configured(id, expected, name, proxy, extensions, None)
    }

    pub fn update_configured(
        &self,
        id: &str,
        expected: i64,
        name: &str,
        proxy: Proxy,
        extensions: Option<Extensions>,
        shortcuts: Option<Shortcuts>,
    ) -> Result<Profile, Error> {
        validate_target(id, expected)?;
        let mut settings = self.settings(name, proxy)?;
        if let Some(sites) = shortcuts {
            settings = settings.with_shortcuts(sites);
        }
        if let Some(selected) = extensions {
            settings = settings.with_extensions(selected);
        }
        self.repo.change(id, expected, Change::Replace(settings))
    }

    pub fn delete(&self, id: &str, expected: i64) -> Result<Profile, Error> {
        validate_target(id, expected)?;
        self.repo.change(id, expected, Change::Retire)
    }
    pub fn begin_start(&self, id: &str, expected: i64, session_id: &str) -> Result<Profile, Error> {
        validate_target(id, expected)?;
        validate_id(session_id)?;
        let current = self.get(id)?;
        current.check_write(expected)?;
        // Changing the proxy also changes the revision checked inside the write transaction.
        if let Proxy::Clash(node) = current.proxy
            && !self.catalog.keys()?.contains(&node)
        {
            return Err(ErrorKind::Precondition.into());
        }
        self.repo
            .change(id, expected, Change::Start(session_id.into()))
    }

    pub fn begin_stop(&self, id: &str, expected: i64, session_id: &str) -> Result<Profile, Error> {
        validate_target(id, expected)?;
        validate_id(session_id)?;
        self.repo
            .change(id, expected, Change::Stop(session_id.into()))
    }

    pub fn report(&self, profile: &Profile, observed: Phase) -> Result<Profile, Error> {
        let session_id = profile.session_id.clone().ok_or(ErrorKind::Precondition)?;
        self.repo.change(
            &profile.profile_id,
            profile.revision,
            Change::Report {
                from: profile.phase,
                session_id,
                observed,
            },
        )
    }
}

fn validate_target(id: &str, expected: i64) -> Result<(), Error> {
    validate_id(id)?;
    if expected <= 0 {
        return Err(ErrorKind::Invalid.into());
    }
    Ok(())
}
