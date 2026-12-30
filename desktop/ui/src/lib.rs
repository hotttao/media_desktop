//! The window owns presentation state. The clients own their transport and timeouts.
mod accounts;
mod images;
mod profiles;
mod view;
mod workspace;
use workspace::{Page, Workspace};

use health_client::Report;
use iced::{Font, Size, Subscription, Task, Theme, time, widget::operation, window};
use profile_client::Client;
use profiles::{Action, Profiles};
use std::time::Duration;

pub fn run(
    health_port: u16,
    management: Option<Client>,
    accounts: Option<account_client::Client>,
    infra: Option<infra_view::Client>,
    image_tasks: Option<image_view::Client>,
) -> iced::Result {
    let title = if infra.is_some() {
        "Media Desktop · Infra"
    } else {
        "Media Desktop"
    };
    iced::application(
        move || {
            let (mut app, task) = App::start(
                health_port,
                management.clone(),
                Vec::new(),
                accounts.clone(),
            );
            app.images.client = image_tasks.clone();
            if let Some(client) = infra.clone() {
                app.platform = client.snapshot();
                app.infra = Some(client);
            }
            (app, task)
        },
        App::update,
        App::view,
    )
    .title(title)
    .subscription(App::subscription)
    .theme(Theme::Light)
    .default_font(FONT)
    .window(window::Settings {
        size: Size::new(1080.0, 710.0),
        min_size: Some(Size::new(680.0, 450.0)),
        ..Default::default()
    })
    .centered()
    .run()
}

const FONT: Font = Font::with_name(if cfg!(target_os = "windows") {
    "Microsoft YaHei"
} else if cfg!(target_os = "macos") {
    "PingFang SC"
} else {
    "Noto Sans CJK SC"
});

struct App {
    infra: Option<infra_view::Client>,
    platform: infra_view::Snapshot,
    images: images::Images,
    port: u16,
    status: Status,
    management: Option<Client>,
    profiles: Profiles,
    workspace: Workspace,
    accounts: Option<account_client::Client>,
}

enum Status {
    Checking,
    Ready(Report),
    Failed,
}

#[derive(Clone, Debug)]
enum Message {
    Infra(infra_view::Action),
    PollInfra,
    Image(images::Action),
    Navigate(Page),
    Select(String),
    Search(String),
    SearchNodes(String),
    ResetSearch,
    RunningOnly,
    ChooseProxy(String, profile_client::Proxy),
    ToggleSidebar,
    Info(bool),
    CopyId,
    Resize(f32),
    Escape,
    Find,
    Refresh,
    Checked(Option<Report>),
    Profiles(Action),
}

impl App {
    fn start(
        port: u16,
        management: Option<Client>,
        nodes: Vec<(String, String)>,
        accounts: Option<account_client::Client>,
    ) -> (Self, Task<Message>) {
        let mut app = Self {
            infra: None,
            platform: Default::default(),
            images: Default::default(),
            port,
            status: Status::Checking,
            management,
            profiles: Profiles::new(nodes),
            workspace: Workspace::default(),
            accounts,
        };
        if app.accounts.is_some() {
            app.profiles.accounts = Some(accounts::Accounts::default());
        }
        let list = app.update(Message::Profiles(Action::Reload));
        let refresh = app.update(Message::Profiles(Action::RefreshNodes));
        (app, Task::batch([Self::probe(port), list, refresh]))
    }

    fn subscription(&self) -> Subscription<Message> {
        let polling = match self.profiles.poll_seconds() {
            Some(seconds) => {
                time::every(Duration::from_secs(seconds)).map(|_| Message::Profiles(Action::Poll))
            }
            None => Subscription::none(),
        };
        let nodes = if self.management.is_some() {
            time::every(Duration::from_secs(60)).map(|_| Message::Profiles(Action::RefreshNodes))
        } else {
            Subscription::none()
        };
        use iced::keyboard::{self, Key, key::Named};
        let infra = if self.infra.is_some() {
            time::every(Duration::from_millis(500)).map(|_| Message::PollInfra)
        } else {
            Subscription::none()
        };
        Subscription::batch([
            infra,
            polling,
            nodes,
            window::resize_events().map(|(_, s)| Message::Resize(s.width)),
            iced::event::listen_with(|event, _, _| match event {
                iced::Event::Window(window::Event::FileDropped(path)) => {
                    Some(Message::Image(images::Action::Drop(path)))
                }
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(Named::Escape),
                    repeat: false,
                    ..
                }) => Some(Message::Escape),
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Character(c),
                    modifiers,
                    repeat: false,
                    ..
                }) if modifiers.command() && c.eq_ignore_ascii_case("f") => Some(Message::Find),
                _ => None,
            }),
        ])
    }

    fn account_task(&self, request: accounts::Request) -> Task<Message> {
        let Some(client) = self.accounts.clone() else {
            return Task::none();
        };
        Task::perform(request.send(client), |event| {
            Message::Profiles(Action::Accounts(event))
        })
    }

    fn probe(port: u16) -> Task<Message> {
        Task::perform(health_client::check(port, ""), |reply| {
            if let Err(error) = &reply {
                eprintln!("health.check failed: {error}");
            }
            Message::Checked(reply.ok())
        })
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.apply(message);
        if self.workspace.page == Page::Images
            && let Some(id) = self.workspace.selected.clone()
        {
            return Task::batch([task, self.images.ensure(id)]);
        }
        task
    }

    fn apply(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Image(event) => {
                let profile = if self.workspace.page == Page::Images
                    && self.profiles.form.is_none()
                    && !self.workspace.info
                {
                    self.workspace.selected.as_deref()
                } else {
                    None
                };
                let opened = matches!(event, images::Action::Done(_, _, true, _));
                let task = self.images.handle(profile, event);
                if opened {
                    return Task::batch([task, self.apply(Message::Profiles(Action::Reload))]);
                }
                return task;
            }
            Message::PollInfra => {
                if let Some(client) = &self.infra {
                    self.platform = client.snapshot();
                }
            }
            Message::Infra(action) => {
                if let Some(client) = &self.infra {
                    if matches!(action, infra_view::Action::Login) {
                        self.platform.authorizing = true;
                    }
                    client.dispatch(action);
                }
            }
            Message::Resize(width) => self.workspace.compact = width < 890.,
            Message::Escape => {
                if self.workspace.info {
                    self.workspace.info = false
                } else if self.profiles.form.is_some() {
                    return self.update(Message::Profiles(Action::Cancel));
                } else if let Some(dialog) = self
                    .profiles
                    .accounts
                    .as_ref()
                    .and_then(|a| a.dialog.as_ref())
                {
                    let event = if matches!(
                        dialog.step,
                        accounts::Step::Candidate(..) | accounts::Step::Remove(_)
                    ) {
                        accounts::Action::Cancel
                    } else {
                        accounts::Action::Close
                    };
                    return self.update(Message::Profiles(Action::Accounts(event)));
                } else {
                    return self.update(Message::Search(String::new()));
                }
            }
            Message::Find => {
                if self.profiles.form.is_none()
                    && !self.workspace.info
                    && self
                        .profiles
                        .accounts
                        .as_ref()
                        .is_none_or(|a| a.dialog.is_none())
                {
                    self.workspace.collapsed = false;
                    self.workspace.page = Page::Browser;
                    return operation::focus("search").chain(operation::select_all("search"));
                }
            }
            Message::Navigate(page) => {
                if page == Page::Images && self.workspace.page != Page::Images {
                    self.workspace.images_origin = self.workspace.page;
                }
                self.workspace.page = page;
                self.profiles.notice = None;
                self.workspace.info = false;
            }
            Message::Select(id) => {
                if self.profiles.find(&id).is_some() {
                    self.workspace.select(id);
                    self.profiles.notice = None;
                    if self.workspace.compact {
                        self.workspace.collapsed = true;
                    }
                }
            }
            Message::SearchNodes(q) => self.workspace.node_query = q,
            Message::Search(q) => {
                self.workspace.query = q;
                self.workspace.reconcile(&self.profiles.items);
                self.profiles.notice = None;
            }
            Message::ResetSearch => {
                self.workspace.running_only = false;
                return self.update(Message::Search(String::new()));
            }
            Message::ChooseProxy(id, proxy) => {
                if self.profiles.form.is_none()
                    && self.profiles.known(&proxy)
                    && self.workspace.selected.as_ref() == Some(&id)
                {
                    let focus = self.update(Message::Profiles(Action::Edit(id)));
                    let _ = self.profiles.update(Action::Select(proxy));
                    return focus;
                }
            }
            Message::RunningOnly => {
                self.workspace.running_only = !self.workspace.running_only;
                self.workspace.reconcile(&self.profiles.items);
                self.profiles.notice = None;
            }
            Message::ToggleSidebar => self.workspace.collapsed = !self.workspace.collapsed,
            Message::Info(show) => {
                self.workspace.info = show;
                self.workspace.copied = false;
            }
            Message::CopyId => {
                if self.workspace.info
                    && let Some(id) = &self.workspace.selected
                {
                    self.workspace.copied = true;
                    return iced::clipboard::write(id.clone());
                }
            }
            Message::Refresh if !matches!(self.status, Status::Checking) => {
                self.status = Status::Checking;
                return Self::probe(self.port);
            }
            Message::Refresh => {}
            Message::Checked(Some(report)) => self.status = Status::Ready(report),
            Message::Checked(None) => self.status = Status::Failed,
            Message::Profiles(action) => {
                let Some(client) = &self.management else {
                    return Task::none();
                };
                if let Action::Accounts(event) = action {
                    if self.profiles.list_error.is_some()
                        && matches!(
                            event,
                            accounts::Action::Inspect(_)
                                | accounts::Action::Verify(_)
                                | accounts::Action::Remove(_)
                                | accounts::Action::Confirm
                        )
                    {
                        return Task::none();
                    }
                    if let Some(accounts) = &mut self.profiles.accounts
                        && let Some(request) = accounts.update(event, &self.profiles.items)
                    {
                        return self.account_task(request);
                    }
                    return Task::none();
                }
                let refresh = matches!(
                    action,
                    Action::Listed(..) | Action::Snapshot(..) | Action::Outcome(..)
                );
                let opening = self.profiles.form.is_none();
                let submitted = self
                    .profiles
                    .form
                    .as_ref()
                    .filter(|form| !form.retiring() && matches!(action, Action::Snapshot(..)))
                    .map(|f| f.id.clone());
                let request = self.profiles.update(action);
                if refresh {
                    if self.profiles.form.is_none()
                        && let Some(id) = submitted
                    {
                        self.workspace.focus(id);
                    }
                    self.workspace.reconcile(&self.profiles.items);
                }
                if self.profiles.form.is_some() {
                    self.workspace.info = false;
                }
                if let Some(request) = request {
                    return Task::perform(request.send(client.clone()), Message::Profiles);
                }
                if opening
                    && self
                        .profiles
                        .form
                        .as_ref()
                        .is_some_and(|f| !f.retiring() && !f.sites_tab)
                {
                    return operation::focus("name").chain(operation::move_cursor_to_end("name"));
                }
                if refresh && let Some(accounts) = &mut self.profiles.accounts {
                    let requests = accounts.sync(&self.profiles.items);
                    return Task::batch(requests.into_iter().map(|req| self.account_task(req)));
                }
            }
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_choice_prefills_only_the_current_stopped_browser_and_needs_confirmation() {
        use profile_client::{Phase, Profile, Proxy};
        let (mut app, _) = App::start(0, None, vec![("node-a".into(), "示例节点".into())], None);
        let id = profile_client::new_id();
        app.management = Some(Client::new(0, String::new()));
        app.profiles.loaded = true;
        app.profiles.items.push(Profile {
            profile_id: id.clone(),
            display_name: "本人".into(),
            revision: 1,
            proxy: Proxy::Direct,
            phase: Phase::Stopped,
            session_id: None,
            shortcuts: profile_client::default_shortcuts(),
            extensions: profile_client::Extensions::default(),
            engine: profile_client::BrowserEngine::Unknown,
            proxy_failure: None,
            extension_state: profile_client::ExtensionState::Off,
        });
        app.workspace.select(id.clone());
        let proxy = Proxy::Clash("node-a".into());
        let _ = app.update(Message::ChooseProxy("other".into(), proxy.clone()));
        assert!(app.profiles.form.is_none());
        let _ = app.update(Message::ChooseProxy(id.clone(), proxy.clone()));
        assert_eq!(app.profiles.form.as_ref().map(|f| &f.proxy), Some(&proxy));
        assert_eq!(app.profiles.items[0].proxy, Proxy::Direct);
        let _ = app.update(Message::Escape);
        assert!(app.profiles.form.is_none());
        app.profiles.items[0].phase = Phase::Running;
        let _ = app.update(Message::ChooseProxy(id, proxy));
        assert!(app.profiles.form.is_none());
    }

    #[test]
    fn leaving_images_restores_the_entry_page_and_keeps_the_editor() {
        let (mut app, _) = App::start(0, None, Vec::new(), None);
        let id = profile_client::new_id();
        app.workspace.select(id.clone());
        app.workspace.query = "创作".into();
        let editor = app.images.editors.entry(id.clone()).or_default();
        editor.prompt = iced::widget::text_editor::Content::with_text("未保存的提示词");
        editor.dirty = true;

        for origin in [Page::Browser, Page::Accounts, Page::Network] {
            let _ = app.update(Message::Navigate(origin));
            let _ = app.update(Message::Navigate(Page::Images));
            let _ = app.update(Message::Navigate(Page::Images));
            let _ = app.update(Message::Navigate(app.workspace.images_origin));
            assert_eq!(app.workspace.page, origin);
            assert_eq!(app.workspace.selected.as_ref(), Some(&id));
            assert_eq!(app.workspace.query, "创作");
            let editor = &app.images.editors[&id];
            assert_eq!(editor.prompt.text(), "未保存的提示词");
            assert!(editor.dirty);
        }
    }

    #[test]
    fn failed_check_can_be_retried_even_without_management() {
        let (mut app, _) = App::start(0, None, Vec::new(), None);
        let _ = app.update(Message::Profiles(Action::Reload));
        assert!(!app.profiles.busy());
        let _ = app.update(Message::Checked(None));
        assert!(matches!(app.status, Status::Failed));
        let _ = app.update(Message::Refresh);
        assert!(matches!(app.status, Status::Checking));
    }
}
