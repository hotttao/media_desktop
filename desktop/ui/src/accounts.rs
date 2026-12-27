//! Account snapshots are scoped to a profile. An observation is never a login credential.
use account_client::{Candidate, Client, ClientError, Observation, SiteAccount};
use profile_client::{Phase, Profile, new_id};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Site {
    Doubao,
    Muse,
}

impl Site {
    pub fn key(self) -> &'static str {
        match self {
            Self::Doubao => "doubao",
            Self::Muse => "muse",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Doubao => "豆包",
            Self::Muse => "Muse",
        }
    }
}

#[derive(Debug, Clone)]
pub(super) enum Action {
    Show(String),
    Close,
    Reload,
    Inspect(Site),
    Verify(Site),
    Remove(Site),
    Confirm,
    Cancel,
    Received(String, u64, Reply),
}

#[derive(Debug, Clone)]
pub(super) enum Reply {
    Listed(Result<Vec<SiteAccount>, ClientError>),
    Inspected(Site, String, Result<Candidate, ClientError>),
    Changed(Target, Result<SiteAccount, ClientError>),
}

#[derive(Debug, Clone)]
pub(super) struct Target {
    pub site: Site,
    pub id: String,
    pub revision: i64,
    pub unbind: bool,
}

enum Call {
    List,
    Inspect(Site, String),
    Bind(Target, String),
    Verify(Target, String),
    Unbind(Target),
    Get(Target),
}

pub(super) struct Request {
    serial: u64,
    profile: String,
    call: Call,
}

impl Request {
    pub async fn send(self, client: Client) -> Action {
        let profile = self.profile;
        let reply = match self.call {
            Call::List => Reply::Listed(client.list(&profile).await),
            Call::Inspect(site, session) => {
                let result = client.inspect(&profile, &session, site.key()).await;
                Reply::Inspected(site, session, result)
            }
            Call::Bind(target, reference) => {
                let result = client.bind(&target.id, &reference).await;
                Reply::Changed(target, result)
            }
            Call::Verify(target, session) => {
                let result = client.verify(&target.id, target.revision, &session).await;
                Reply::Changed(target, result)
            }
            Call::Unbind(target) => {
                let result = client.unbind(&target.id, target.revision).await;
                Reply::Changed(target, result)
            }
            Call::Get(target) => {
                let result = client.get(&target.id).await;
                Reply::Changed(target, result)
            }
        };
        Action::Received(profile, self.serial, reply)
    }
}

#[derive(Default)]
pub(super) struct AccountList {
    pending: Option<u64>,
    items: Vec<SiteAccount>,
    pub failed: bool,
    uncertain: HashSet<String>,
}

impl AccountList {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn find(&self, site: Site) -> Option<&SiteAccount> {
        self.items.iter().find(|item| item.site_key == site.key())
    }

    pub fn status(&self, p: &Profile, site: Site) -> &'static str {
        if self.failed {
            return "读取失败";
        }
        if self.busy() {
            return "更新中";
        }
        let Some(item) = self.find(site) else {
            return "未绑定";
        };
        if p.phase != Phase::Running
            || p.session_id.as_ref() != Some(&item.observed_session_id)
            || self.uncertain.contains(&item.account_id)
        {
            return "待复核";
        }
        match item.last_observation {
            Observation::Matched => "上次匹配",
            Observation::SignedOut => "未登录",
            Observation::Mismatch => "身份不符",
            Observation::Unknown => "无法确认",
        }
    }
}

#[derive(Default)]
pub(super) enum Step {
    #[default]
    Idle,
    Candidate(Site, String, Candidate),
    Remove(Target),
    Check(Target),
    Warning(&'static str),
}

pub(super) struct Dialog {
    pub profile: String,
    pub step: Step,
}

#[derive(Default)]
pub(super) struct Accounts {
    pub dialog: Option<Dialog>,
    pub lists: HashMap<String, AccountList>,
    serial: u64,
    refresh: bool,
}

impl Accounts {
    pub fn refresh_summaries(&mut self) {
        self.refresh = true;
    }
    fn begin(&mut self, id: &str, call: Call) -> Request {
        self.serial += 1;
        self.lists.entry(id.to_owned()).or_default().pending = Some(self.serial);
        Request {
            profile: id.to_owned(),
            serial: self.serial,
            call,
        }
    }

    // Refresh summaries on demand, independently of browser phase polling.
    pub fn sync(&mut self, profiles: &[Profile]) -> Vec<Request> {
        let present: HashSet<_> = profiles.iter().map(|p| p.profile_id.as_str()).collect();
        self.lists.retain(|id, _| present.contains(id.as_str()));
        if let Some(dialog) = &mut self.dialog {
            if let Some(p) = profiles.iter().find(|p| p.profile_id == dialog.profile) {
                let changed = match &dialog.step {
                    Step::Candidate(_, session, _) => {
                        p.phase != Phase::Running || p.session_id.as_ref() != Some(session)
                    }
                    Step::Remove(_) => p.phase != Phase::Stopped,
                    _ => false,
                };
                if changed {
                    dialog.step = Step::Warning("浏览器状态已变化，请重新核对。");
                }
            } else {
                self.dialog = None;
            }
        }
        let mut requests = vec![];
        let refresh = std::mem::take(&mut self.refresh);
        for p in profiles {
            let viewing = self
                .dialog
                .as_ref()
                .is_some_and(|d| d.profile == p.profile_id);
            if !self.lists.contains_key(&p.profile_id) || (refresh && !viewing) {
                requests.push(self.begin(&p.profile_id, Call::List));
            }
        }
        requests
    }

    pub fn update(&mut self, action: Action, profiles: &[Profile]) -> Option<Request> {
        match action {
            Action::Received(id, serial, reply) => {
                let p = profiles.iter().find(|p| p.profile_id == id)?;
                return self.receive(p, serial, reply);
            }
            Action::Show(id) if self.dialog.is_none() => {
                profiles.iter().find(|p| p.profile_id == id)?;
                self.dialog = Some(Dialog {
                    profile: id.clone(),
                    step: Step::Idle,
                });
                return Some(self.begin(&id, Call::List));
            }
            _ => {}
        }
        let dialog = self.dialog.as_mut()?;
        let p = profiles.iter().find(|p| p.profile_id == dialog.profile)?;
        let list = self.lists.get(&p.profile_id)?;
        if list.busy() {
            return None;
        }
        if matches!(action, Action::Close) {
            self.dialog = None;
            return None;
        }
        let running = || p.session_id.clone().filter(|_| p.phase == Phase::Running);
        let ready = !list.failed && matches!(dialog.step, Step::Idle | Step::Warning(_));
        let call = match action {
            Action::Reload => match &dialog.step {
                Step::Check(target) => Call::Get(target.clone()),
                _ => Call::List,
            },
            Action::Inspect(site) if ready && list.find(site).is_none() => {
                Call::Inspect(site, running()?)
            }
            Action::Verify(site) | Action::Remove(site) if ready => {
                let item = list.find(site)?;
                let target = Target {
                    site,
                    id: item.account_id.clone(),
                    revision: item.revision,
                    unbind: matches!(action, Action::Remove(_)),
                };
                if target.unbind {
                    if p.phase == Phase::Stopped {
                        dialog.step = Step::Remove(target);
                    }
                    return None;
                }
                Call::Verify(target, running()?)
            }
            Action::Cancel if matches!(dialog.step, Step::Candidate(..) | Step::Remove(_)) => {
                dialog.step = Step::Idle;
                return None;
            }
            Action::Confirm => match &dialog.step {
                Step::Candidate(site, session, candidate)
                    if running()?.as_str() == session && list.find(*site).is_none() =>
                {
                    Call::Bind(
                        Target {
                            site: *site,
                            id: new_id(),
                            revision: 0,
                            unbind: false,
                        },
                        candidate.observation_ref.clone(),
                    )
                }
                Step::Remove(target)
                    if p.phase == Phase::Stopped
                        && list.find(target.site).is_some_and(|item| {
                            item.account_id == target.id && item.revision == target.revision
                        }) =>
                {
                    Call::Unbind(target.clone())
                }
                _ => return None,
            },
            _ => return None,
        };
        if !matches!(call, Call::Get(_)) {
            dialog.step = Step::Idle;
        }
        Some(self.begin(&p.profile_id, call))
    }

    fn receive(&mut self, p: &Profile, serial: u64, reply: Reply) -> Option<Request> {
        let list = self.lists.get_mut(&p.profile_id)?;
        if list.pending != Some(serial) {
            return None;
        }
        list.pending = None;
        if let Reply::Listed(result) = reply {
            match result {
                Ok(items)
                    if items.iter().all(|item| {
                        item.profile_id == p.profile_id
                            && !item.revoked
                            && !list.items.iter().any(|old| {
                                old.account_id == item.account_id && old.revision > item.revision
                            })
                    }) =>
                {
                    list.failed = false;
                    list.items = items;
                }
                _ => list.failed = true,
            }
            return None;
        }
        let dialog = self.dialog.as_mut().filter(|d| d.profile == p.profile_id)?;
        match reply {
            Reply::Inspected(site, session, result) => {
                dialog.step = match result {
                    Ok(candidate)
                        if p.phase == Phase::Running
                            && p.session_id.as_ref() == Some(&session)
                            && list.find(site).is_none()
                            && !candidate.masked_label.trim().is_empty()
                            && !candidate.observation_ref.is_empty() =>
                    {
                        Step::Candidate(site, session, candidate)
                    }
                    _ => Step::Warning(
                        "无法确认身份。请在对应站点完成登录。若仍无法识别，可继续手动使用。",
                    ),
                };
            }
            Reply::Changed(target, result) => {
                let checking = matches!(dialog.step, Step::Check(_));
                let item = match result {
                    Ok(item)
                        if item.profile_id == p.profile_id
                            && item.site_key == target.site.key()
                            && item.account_id == target.id
                            && item.revision > target.revision
                            && item.revoked == target.unbind =>
                    {
                        item
                    }
                    Err(ClientError::Timeout | ClientError::Unavailable) if !checking => {
                        list.uncertain.insert(target.id.clone());
                        dialog.step = Step::Check(target.clone());
                        return Some(self.begin(&p.profile_id, Call::Get(target)));
                    }
                    Err(
                        ClientError::Timeout | ClientError::Unavailable | ClientError::Internal,
                    ) if checking => return None,
                    error => {
                        list.uncertain.insert(target.id);
                        dialog.step = Step::Warning(match error {
                            Err(ClientError::AlreadyExists) => {
                                "该站点或身份已有绑定，请刷新账号列表。"
                            }
                            Err(ClientError::Conflict) => "绑定版本有变化，请刷新账号列表。",
                            _ if checking => "未查到预期结果，请刷新后重新核对。",
                            _ if target.unbind => "无法解除，请确认浏览器已停止，且没有待查操作。",
                            _ => "身份或浏览器状态无法确认，请检查登录后重新核对。",
                        });
                        return None;
                    }
                };
                list.uncertain.remove(&item.account_id);
                list.items.retain(|old| old.account_id != item.account_id);
                if !item.revoked {
                    list.items.push(item);
                }
                dialog.step = Step::Idle;
            }
            Reply::Listed(_) => {}
        }
        None
    }
}

#[cfg(test)]
mod tests;
