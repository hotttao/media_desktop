//! The window owns presentation state. The clients own their transport and timeouts.
mod accounts;
mod profiles;
mod view;

use health_client::Report;
use iced::{Font, Size, Subscription, Task, Theme, time, widget::operation, window};
use profile_client::Client;
use profiles::{Action, Profiles};
use std::time::Duration;

pub fn run(
    health_port: u16,
    management: Option<Client>,
    nodes: Vec<(String, String)>,
    accounts: Option<account_client::Client>,
) -> iced::Result {
    iced::application(
        move || {
            App::start(
                health_port,
                management.clone(),
                nodes.clone(),
                accounts.clone(),
            )
        },
        App::update,
        App::view,
    )
    .title("Media Desktop")
    .subscription(App::subscription)
    .theme(Theme::Light)
    .default_font(FONT)
    .window(window::Settings {
        size: Size::new(944.0, 610.0),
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
    port: u16,
    status: Status,
    management: Option<Client>,
    profiles: Profiles,
    accounts: Option<account_client::Client>,
}

enum Status {
    Checking,
    Ready(Report),
    Failed,
}

#[derive(Clone, Debug)]
enum Message {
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
            port,
            status: Status::Checking,
            management,
            profiles: Profiles::new(nodes),
            accounts,
        };
        if app.accounts.is_some() {
            app.profiles.accounts = Some(accounts::Accounts::default());
        }
        let list = app.update(Message::Profiles(Action::Reload));
        (app, Task::batch([Self::probe(port), list]))
    }

    fn subscription(&self) -> Subscription<Message> {
        match self.profiles.poll_seconds() {
            Some(seconds) => {
                time::every(Duration::from_secs(seconds)).map(|_| Message::Profiles(Action::Poll))
            }
            None => Subscription::none(),
        }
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
        match message {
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
                if let Some(request) = self.profiles.update(action) {
                    return Task::perform(request.send(client.clone()), Message::Profiles);
                }
                if opening && self.profiles.form.as_ref().is_some_and(|f| !f.retiring()) {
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
