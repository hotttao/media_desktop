use crate::accounts::{self, Site};
use std::collections::HashMap;
mod browser;
use profile_client::{Client, ClientError, Extensions, Phase, Profile, Proxy, new_id};
use profile_client::{NodeReport, SubscriptionAction, SubscriptionStatus};

// Login shortcuts are browser destinations only. Account verification
// accepts the narrower accounts::Site type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Destination {
    Account(Site),
    Extensions,
    Douyin,
    Xiaohongshu,
    Kuaishou,
    Bilibili,
    Weibo,
    Tieba,
    Zhihu,
}

impl Destination {
    pub const SITES: [Self; 9] = [
        Self::Account(Site::Doubao),
        Self::Account(Site::Muse),
        Self::Douyin,
        Self::Xiaohongshu,
        Self::Kuaishou,
        Self::Bilibili,
        Self::Weibo,
        Self::Tieba,
        Self::Zhihu,
    ];

    pub fn needs_bridge(self) -> bool {
        !matches!(self, Self::Account(_) | Self::Extensions)
    }

    pub fn visible(self, selected: &profile_client::Shortcuts, extensions: Extensions) -> bool {
        selected.contains(self.key()) && (!self.needs_bridge() || extensions.cookie_bridge)
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Account(site) => site.key(),
            Self::Extensions => "extensions",
            Self::Douyin => "douyin",
            Self::Xiaohongshu => "xiaohongshu",
            Self::Kuaishou => "kuaishou",
            Self::Bilibili => "bilibili",
            Self::Weibo => "weibo",
            Self::Tieba => "tieba",
            Self::Zhihu => "zhihu",
        }
    }
}

#[derive(Clone, Debug)]
pub(super) enum Action {
    Reload,
    Poll,
    RefreshNodes,
    Subscription(SubscriptionAction),
    Nodes(u64, Result<NodeReport, ClientError>),
    Accounts(accounts::Action),
    Browser(String, i64, Option<Destination>),
    Outcome(String, u64, Result<Profile, ClientError>),
    New,
    NewExtensions,
    NewFromChrome(String),
    Edit(String),
    ManageSites(String),
    SitesTab(bool),
    ToggleSite(Destination),
    Retire(String),
    Rename(String),
    Select(Proxy),
    SidePanel(bool),
    CookieBridge(bool),
    Cancel,
    Submit,
    Read,
    UseLatest,
    Listed(u64, Result<Vec<Profile>, ClientError>),
    Snapshot(u64, Result<Profile, ClientError>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Create,
    Edit(i64),
    Retire(i64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Issue {
    Retry(&'static str),
    Read(&'static str),
    Verify(&'static str),
    Review,
    Blocked(&'static str),
}

#[derive(Clone, Debug)]
pub(super) struct Form {
    pub id: String,
    pub name: String,
    pub proxy: Proxy,
    pub extensions: Extensions,
    pub shortcuts: profile_client::Shortcuts,
    pub sites_tab: bool,
    pub mode: Mode,
    pub issue: Option<Issue>,
}

impl Form {
    pub fn retiring(&self) -> bool {
        matches!(self.mode, Mode::Retire(_))
    }

    pub fn editable(&self) -> bool {
        !self.retiring() && matches!(self.issue, None | Some(Issue::Retry(_) | Issue::Review))
    }

    pub fn valid_name(&self) -> bool {
        (1..=80).contains(&self.name.trim().chars().count()) && !self.name.contains('\0')
    }

    fn matches_result(&self, item: &Profile) -> bool {
        let revision = match self.mode {
            Mode::Create => 1,
            Mode::Edit(v) | Mode::Retire(v) => v.saturating_add(1),
        };
        item.revision == revision
            && if self.retiring() {
                item.phase == Phase::Retired
            } else {
                item.phase == Phase::Stopped
                    && item.display_name == self.name.trim()
                    && item.proxy == self.proxy
                    && item.extensions == self.extensions
                    && item.shortcuts == self.shortcuts
            }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NodeStatus {
    Idle,
    Refreshing,
    Updated,
    Failed,
}

enum Call {
    RefreshNodes(SubscriptionAction),
    List,
    Browser(Profile, Option<Destination>),
    Check(String),
    Get(String),
    Write(Form),
}

pub(super) struct Request {
    serial: u64,
    call: Call,
}

impl Request {
    pub async fn send(self, client: Client) -> Action {
        let result = match self.call {
            Call::Browser(item, site) => {
                let id = item.profile_id;
                let session = item.session_id.as_deref().unwrap_or_default();
                let result = match site {
                    Some(site) => client.open(&id, item.revision, session, site.key()).await,
                    None => client.stop(&id, item.revision, session).await,
                };
                return Action::Outcome(id, self.serial, result);
            }
            Call::Check(id) => {
                let result = client.get(&id).await;
                return Action::Outcome(id, self.serial, result);
            }
            Call::RefreshNodes(action) => {
                return Action::Nodes(self.serial, client.sync_proxy_nodes(action).await);
            }
            Call::List => return Action::Listed(self.serial, client.list().await),
            Call::Get(id) => client.get(&id).await,
            Call::Write(f) => match f.mode {
                Mode::Create => {
                    client
                        .create_configured(
                            &f.id,
                            f.name.trim(),
                            f.proxy,
                            Some(f.extensions),
                            Some(f.shortcuts),
                        )
                        .await
                }
                Mode::Edit(revision) => {
                    client
                        .update_configured(
                            &f.id,
                            revision,
                            f.name.trim(),
                            f.proxy,
                            Some(f.extensions),
                            Some(f.shortcuts),
                        )
                        .await
                }
                Mode::Retire(revision) => client.delete(&f.id, revision).await,
            },
        };
        Action::Snapshot(self.serial, result)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pending {
    List,
    Read,
    Write,
}

pub(super) struct Profiles {
    pub items: Vec<Profile>,
    pub accounts: Option<accounts::Accounts>,
    browser_errors: HashMap<String, &'static str>,
    browser_serial: u64,
    browsers: HashMap<String, browser::Flight>,
    pub nodes: Vec<(String, String)>,
    pub node_status: NodeStatus,
    pub subscription: SubscriptionStatus,
    node_serial: u64,
    pub form: Option<Form>,
    pub loaded: bool,
    pub list_error: Option<ClientError>,
    pub notice: Option<&'static str>,
    serial: u64,
    pending: Option<Pending>,
}

impl Profiles {
    pub fn new(nodes: Vec<(String, String)>) -> Self {
        Self {
            nodes,
            node_status: NodeStatus::Idle,
            subscription: SubscriptionStatus::default(),
            node_serial: 0,
            items: Vec::new(),
            accounts: None,
            browser_errors: HashMap::new(),
            browser_serial: 0,
            browsers: HashMap::new(),
            loaded: false,
            list_error: None,
            notice: None,
            form: None,
            serial: 0,
            pending: None,
        }
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn can_reload(&self) -> bool {
        !self.busy() && self.browsers.is_empty()
    }

    pub fn reading(&self) -> bool {
        self.pending == Some(Pending::Read)
    }

    pub fn find(&self, id: &str) -> Option<&Profile> {
        self.items.iter().find(|item| item.profile_id == id)
    }

    pub fn known(&self, proxy: &Proxy) -> bool {
        match proxy {
            Proxy::Direct => true,
            Proxy::Clash(key) => self.nodes.iter().any(|(id, _)| id == key),
        }
    }

    pub fn can_submit(&self, form: &Form) -> bool {
        !self.busy()
            && matches!(form.issue, None | Some(Issue::Retry(_)))
            && (form.retiring() || (form.valid_name() && self.known(&form.proxy)))
    }

    // Browser commands may overlap a form write on another profile. They only
    // invalidate background lists, never the editor's request serial.
    fn begin(&mut self, call: Call) -> Request {
        let pending = match call {
            Call::RefreshNodes(_) => {
                self.node_serial += 1;
                self.node_status = NodeStatus::Refreshing;
                return Request {
                    serial: self.node_serial,
                    call,
                };
            }
            Call::List => Pending::List,
            Call::Get(_) => Pending::Read,
            Call::Write(_) => Pending::Write,
            Call::Browser(..) | Call::Check(_) => {
                self.browser_serial += 1;
                if self.pending == Some(Pending::List) {
                    self.pending = None;
                }
                return Request {
                    serial: self.browser_serial,
                    call,
                };
            }
        };
        self.serial += 1;
        self.pending = Some(pending);
        Request {
            serial: self.serial,
            call,
        }
    }

    pub fn update(&mut self, action: Action) -> Option<Request> {
        match action {
            // The catalog may refresh during a profile write or browser operation.
            // It never changes the proxy selected in a draft or saved profile.
            Action::RefreshNodes if self.node_status != NodeStatus::Refreshing => {
                return Some(self.begin(Call::RefreshNodes(SubscriptionAction::Check)));
            }
            Action::Subscription(op)
                if self.node_status != NodeStatus::Refreshing && self.subscription.available =>
            {
                return Some(self.begin(Call::RefreshNodes(op)));
            }
            Action::Nodes(serial, result)
                if serial == self.node_serial && self.node_status == NodeStatus::Refreshing =>
            {
                self.node_status = match result {
                    Ok(report) => {
                        self.subscription = report.subscription;
                        self.nodes = report.nodes;
                        NodeStatus::Updated
                    }
                    Err(_) => NodeStatus::Failed,
                };
            }
            Action::Browser(id, revision, site) => return self.browser(id, revision, site),
            Action::Outcome(id, serial, result) => return self.outcome(id, serial, result),
            Action::Poll if self.poll_seconds().is_some() && self.can_reload() => {
                return Some(self.begin(Call::List));
            }
            Action::Listed(serial, result)
                if serial == self.serial && self.pending == Some(Pending::List) =>
            {
                self.pending = None;
                match result {
                    Ok(items) => {
                        let stale = items.iter().any(|p| {
                            self.find(&p.profile_id)
                                .is_some_and(|old| old.revision > p.revision)
                        });
                        if stale {
                            self.list_error = Some(ClientError::Conflict);
                        } else {
                            self.observe_phases(&items);
                            self.items = items;
                            self.loaded = true;
                            self.list_error = None;
                        }
                    }
                    Err(error) => self.list_error = Some(error),
                }
            }
            Action::Snapshot(serial, result)
                if serial == self.serial && self.form.is_some() && self.busy() =>
            {
                let reading = self.reading();
                self.pending = None;
                return self.snapshot(result, reading);
            }
            Action::Reload if self.can_reload() && self.form.is_none() => {
                if let Some(accounts) = &mut self.accounts {
                    accounts.refresh_summaries();
                }
                self.notice = None;
                self.browser_errors.clear();
                self.list_error = None;
                return Some(self.begin(Call::List));
            }
            Action::New
            | Action::NewExtensions
            | Action::NewFromChrome(_)
            | Action::Edit(_)
            | Action::ManageSites(_)
            | Action::Retire(_)
                if self.loaded && self.form.is_none() =>
            {
                self.form = match &action {
                    Action::Edit(id) | Action::ManageSites(id) | Action::Retire(id) => {
                        let item = self
                            .find(id)
                            .filter(|p| p.phase == Phase::Stopped && !self.in_flight(id))?;
                        Some(Form {
                            id: id.clone(),
                            name: item.display_name.clone(),
                            proxy: item.proxy.clone(),
                            extensions: item.extensions,
                            shortcuts: item.shortcuts.clone(),
                            sites_tab: matches!(action, Action::ManageSites(_)),
                            mode: if matches!(action, Action::Retire(_)) {
                                Mode::Retire(item.revision)
                            } else {
                                Mode::Edit(item.revision)
                            },
                            issue: None,
                        })
                    }
                    Action::NewFromChrome(id) => {
                        let p = self.find(id).filter(|p| {
                            p.engine == profile_client::BrowserEngine::Chrome
                                && (p.extensions.cookie_bridge || p.extensions.side_panel)
                        })?;
                        // Carry only settings into a fresh draft. Never reuse the data directory.
                        let suffix = " · Chromium";
                        let mut name: String = p
                            .display_name
                            .chars()
                            .take(80 - suffix.chars().count())
                            .collect();
                        name.push_str(suffix);
                        Some(Form {
                            id: new_id(),
                            name,
                            proxy: p.proxy.clone(),
                            extensions: p.extensions,
                            shortcuts: p.shortcuts.clone(),
                            sites_tab: false,
                            mode: Mode::Create,
                            issue: None,
                        })
                    }
                    Action::NewExtensions => Some(Form {
                        id: new_id(),
                        name: "扩展浏览器".into(),
                        proxy: Proxy::Direct,
                        extensions: Extensions {
                            side_panel: true,
                            cookie_bridge: true,
                        },
                        shortcuts: profile_client::default_shortcuts(),
                        sites_tab: false,
                        mode: Mode::Create,
                        issue: None,
                    }),
                    _ => Some(Form {
                        id: new_id(),
                        name: String::new(),
                        proxy: Proxy::Direct,
                        extensions: Extensions::default(),
                        shortcuts: profile_client::default_shortcuts(),
                        sites_tab: false,
                        mode: Mode::Create,
                        issue: None,
                    }),
                };
                self.pending = None;
                self.notice = None;
            }
            Action::Cancel if !self.busy() => self.form = None,
            Action::Submit if self.form.as_ref().is_some_and(|form| self.can_submit(form)) => {
                return Some(self.begin(Call::Write(self.form.clone()?)));
            }
            Action::Read if !self.busy() => {
                let form = self.form.as_ref()?;
                if matches!(form.issue, Some(Issue::Read(_) | Issue::Verify(_))) {
                    return Some(self.begin(Call::Get(form.id.clone())));
                }
            }
            Action::UseLatest if !self.busy() => {
                let form = self.form.as_ref()?;
                if matches!(form.issue, Some(Issue::Review)) {
                    let revision = self.find(&form.id)?.revision;
                    let form = self.form.as_mut()?;
                    form.mode = Mode::Edit(revision);
                    form.issue = None;
                }
            }
            _ if !self.busy() => {
                let form = self.form.as_mut().filter(|form| form.editable())?;
                match action {
                    Action::SitesTab(show) => {
                        form.sites_tab = show;
                        return None;
                    }
                    Action::ToggleSite(site)
                        if site != Destination::Extensions
                            && (!site.needs_bridge() || form.extensions.cookie_bridge) =>
                    {
                        if !form.shortcuts.remove(site.key()) {
                            form.shortcuts.insert(site.key().into());
                        }
                    }
                    Action::Rename(name) => form.name = name,
                    Action::Select(proxy) => form.proxy = proxy,
                    Action::SidePanel(on) => form.extensions.side_panel = on,
                    Action::CookieBridge(on) => form.extensions.cookie_bridge = on,
                    _ => return None,
                }
                if matches!(form.issue, Some(Issue::Retry(_))) {
                    form.issue = None;
                }
            }
            _ => {}
        }
        None
    }

    fn snapshot(&mut self, result: Result<Profile, ClientError>, reading: bool) -> Option<Request> {
        let form = self.form.as_mut()?;
        let verifying = matches!(form.issue, Some(Issue::Verify(_)));
        let item = match result {
            Ok(item) => item,
            Err(error) => {
                form.issue = Some(match error {
                    ClientError::Timeout | ClientError::AlreadyExists if !reading => {
                        form.issue = Some(Issue::Verify("正在按原标识核对保存结果…"));
                        let id = form.id.clone();
                        return Some(self.begin(Call::Get(id)));
                    }
                    ClientError::NotFound if reading && form.mode == Mode::Create => {
                        Issue::Retry("尚未查到记录，可用原标识再次提交。")
                    }
                    ClientError::NotFound => Issue::Blocked("没有找到此配置，请关闭后刷新列表。"),
                    _ if verifying => Issue::Verify("结果尚未确认，请按原标识重新读取。"),
                    _ if reading => Issue::Read("核对失败，请重新读取。草稿已保留。"),
                    ClientError::Conflict => {
                        Issue::Read("其他窗口已修改此配置，请重新读取后核对。")
                    }
                    _ => Issue::Retry(error_text(&error)),
                });
                return None;
            }
        };

        // Never replace a newer snapshot, or apply a reply to a different editor.
        if item.profile_id != form.id
            || self
                .items
                .iter()
                .any(|old| old.profile_id == form.id && old.revision > item.revision)
        {
            form.issue = Some(Issue::Read("返回的配置或版本不匹配，请重新读取。"));
            return None;
        }
        self.items.retain(|p| p.profile_id != item.profile_id);
        let retired = item.phase == Phase::Retired;
        if !retired {
            self.items.push(item.clone());
            self.items.sort_by(|a, b| {
                (&a.display_name, &a.profile_id).cmp(&(&b.display_name, &b.profile_id))
            });
        }
        if (!reading || verifying) && form.matches_result(&item) {
            self.notice = Some(if reading {
                "已核对，当前配置与提交结果一致。"
            } else {
                match form.mode {
                    Mode::Create => "已创建浏览器",
                    Mode::Edit(_) => "已保存修改",
                    Mode::Retire(_) => "已退役浏览器，磁盘资料已保留。",
                }
            });
            self.form = None;
        } else {
            form.issue = Some(if retired {
                Issue::Blocked("此配置已退役，无法再修改。")
            } else if item.phase != Phase::Stopped {
                Issue::Blocked("配置当前未停止，请停止后再操作。")
            } else {
                match form.mode {
                    Mode::Create => Issue::Blocked("该标识已有其他配置，请关闭并核对列表。"),
                    Mode::Retire(_) => {
                        Issue::Blocked("配置尚未退役，请关闭并核对最新内容后重新操作。")
                    }
                    Mode::Edit(_) => Issue::Review,
                }
            });
        }
        None
    }
}

pub(super) fn error_text(error: &ClientError) -> &'static str {
    match error {
        ClientError::Invalid => "配置内容无效，请检查名称和出口。",
        ClientError::NotFound => "未找到配置。",
        ClientError::AlreadyExists => "此配置标识已被使用。",
        ClientError::Conflict => "版本已过期，请刷新列表。",
        ClientError::Precondition => "无法提交，请检查配置状态、节点及关联操作。",
        ClientError::Unavailable => "管理服务暂时不可用，请稍后重试。",
        ClientError::Unauthenticated => "管理会话已失效，请重启工作台。",
        ClientError::PermissionDenied => "当前会话没有管理权限。",
        ClientError::Unimplemented => "管理服务暂不支持该操作。",
        ClientError::Timeout => "请求超时，请稍后重试。",
        ClientError::Internal => "管理服务发生错误，请稍后重试。",
    }
}

#[cfg(test)]
mod tests;
