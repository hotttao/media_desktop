//! UI messages describe local RPC state only. The client owns the transport.
use health_client::Report;
use iced::{
    Alignment::Center,
    Color, Element, Fill, Font, Size, Task, Theme, border, color,
    widget::{button, column, container, row, space, text},
    window,
};

const INK: Color = color!(0x16243b);
const MUTED: Color = color!(0x566883);

pub fn run(port: u16) -> iced::Result {
    iced::application(move || App::start(port), App::update, App::view)
        .title("Media Desktop")
        .theme(Theme::Light)
        .window(window::Settings {
            size: Size::new(720.0, 480.0),
            min_size: Some(Size::new(560.0, 450.0)),
            ..Default::default()
        })
        .centered()
        .run()
}

struct App {
    port: u16,
    status: Status,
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
}

impl App {
    fn start(port: u16) -> (Self, Task<Message>) {
        (
            Self {
                port,
                status: Status::Checking,
            },
            Self::probe(port),
        )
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
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let (state, fg, bg) = match self.status {
            Status::Checking => ("检测中", color!(0x275ac1), color!(0xe4eeff)),
            Status::Ready(_) => ("已连接", color!(0x087455), color!(0xdcf7eb)),
            Status::Failed => ("连接失败", color!(0xaa3142), color!(0xffe6e8)),
        };
        let (version, latency) = match &self.status {
            Status::Ready(report) => (
                format!("v{}", report.version),
                format!("{:.2} ms", report.elapsed.as_secs_f64() * 1000.0),
            ),
            _ => ("—".into(), "—".into()),
        };
        let badge = container(text(state).size(14).color(fg))
            .padding([5, 13])
            .style(move |_| panel(bg, 20.0));
        let header = row![
            text("Media Desktop").size(24).color(INK),
            space::horizontal(),
            text("本地工作台").size(15).color(MUTED)
        ]
        .align_y(Center);
        let mut refresh = button(text("重新检测").size(15)).padding([9, 20]);
        if !matches!(self.status, Status::Checking) {
            refresh = refresh.on_press(Message::Refresh);
        }
        let card = container(
            column![
                row![
                    text("本机服务").size(23).color(INK),
                    space::horizontal(),
                    badge
                ]
                .align_y(Center),
                text("CloudWeGo Volo  /  gRPC").size(15).color(MUTED),
                space::vertical().height(12),
                row![
                    detail("监听地址", format!("127.0.0.1:{}", self.port)),
                    space::horizontal(),
                    detail("服务版本", version),
                    space::horizontal(),
                    detail("往返耗时", latency),
                ]
                .spacing(14),
                space::vertical().height(14),
                row![space::horizontal(), refresh],
            ]
            .spacing(12),
        )
        .padding(26)
        .style(|_| panel(Color::WHITE, 16.0));
        let body = column![
            header,
            card,
            text("此处仅检测本机通信。浏览器登录与工作流接单尚未接入。")
                .size(14)
                .color(MUTED)
        ]
        .spacing(22)
        .max_width(760);
        container(body)
            .padding(28)
            .center(Fill)
            .style(|_| panel(color!(0xf1f5fa), 0.0))
            .into()
    }
}

fn panel(background: Color, radius: f32) -> container::Style {
    container::Style {
        background: Some(background.into()),
        border: border::rounded(radius),
        ..Default::default()
    }
}

fn detail(label: &'static str, value: String) -> Element<'static, Message> {
    column![
        text(label).size(14).color(MUTED),
        text(value).font(Font::MONOSPACE).color(INK).size(16)
    ]
    .spacing(7)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_check_can_be_retried() {
        let (mut app, _) = App::start(0);
        let _ = app.update(Message::Checked(None));
        assert!(matches!(app.status, Status::Failed));
        let _ = app.update(Message::Refresh);
        assert!(matches!(app.status, Status::Checking));
    }
}
