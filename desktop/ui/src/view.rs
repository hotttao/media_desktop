mod accounts;
use super::{
    App, FONT, Message, Status,
    profiles::{Action, Form, Issue, Mode, Profiles, error_text},
};
use crate::accounts::{Action as AccountAction, Site};
use iced::{
    Alignment::Center,
    Color, Element, Fill, Font, border, color, font,
    widget::{
        Space, button, column, container, opaque, pick_list, row, scrollable, space, stack, text,
        text_input,
    },
};
use profile_client::{Phase, Profile, Proxy};
use std::fmt;

const INK: Color = color!(0x19283f);
const MUTED: Color = color!(0x596b83);
const LINE: Color = color!(0xdce4ef);
const BLUE: Color = color!(0x285bce);
const RED: Color = color!(0xb33244);
const GREEN: Color = color!(0x087455);
const WHITE: Color = Color::WHITE;
const BOLD: Font = Font {
    weight: font::Weight::Bold,
    ..FONT
};

fn panel(color: Color, radius: f32) -> container::Style {
    container::Style {
        background: Some(color.into()),
        border: border::rounded(radius),
        ..Default::default()
    }
}

fn field_border(active: bool) -> iced::Border {
    border::rounded(7)
        .width(1)
        .color(if active { BLUE } else { color!(0xc0ccdd) })
}

fn card(_: &iced::Theme) -> container::Style {
    container::Style {
        border: border::rounded(12).width(1).color(LINE),
        ..panel(WHITE, 12.)
    }
}

fn block<M: 'static>(width: f32, height: f32, tone: Color) -> Element<'static, M> {
    container(Space::new().width(width).height(height))
        .style(move |_| panel(tone, 4.))
        .into()
}

fn line<M: 'static>() -> Element<'static, M> {
    container(space::horizontal().height(1))
        .style(|_| panel(LINE, 0.))
        .into()
}

fn control<M: Clone + 'static>(
    label: &'static str,
    event: Option<M>,
    tone: Color,
    solid: bool,
) -> Element<'static, M> {
    styled_button(text(label).size(14).into(), event, tone, solid)
}

fn cell(
    label: &'static str,
    event: Option<Action>,
    tone: Color,
    solid: bool,
    width: u32,
) -> Element<'static, Action> {
    styled_button(
        text(label)
            .size(14)
            .width(width - 30)
            .align_x(Center)
            .into(),
        event,
        tone,
        solid,
    )
}

fn styled_button<M: Clone + 'static>(
    content: Element<'static, M>,
    event: Option<M>,
    tone: Color,
    solid: bool,
) -> Element<'static, M> {
    button(content)
        .padding([8, 15])
        .style(move |_, status| {
            let (fg, bg, edge) = match status {
                button::Status::Disabled => {
                    (color!(0x7d8999), color!(0xf0f3f7), Color::TRANSPARENT)
                }
                button::Status::Active if solid => (WHITE, tone, tone),
                _ if solid => (WHITE, tone.scale_alpha(0.86), tone),
                button::Status::Active => (tone, WHITE, LINE),
                _ => (tone, color!(0xf6f8ff), tone),
            };
            button::Style {
                background: Some(bg.into()),
                text_color: fg,
                border: border::rounded(7).width(1).color(edge),
                ..Default::default()
            }
        })
        .on_press_maybe(event)
        .into()
}

impl App {
    pub(super) fn view(&self) -> Element<'_, Message> {
        let (status, tone, details) = match &self.status {
            Status::Checking => ("检测中", BLUE, String::new()),
            Status::Ready(report) => (
                "已连接",
                GREEN,
                format!(
                    "v{}   ·   {:.2} ms",
                    report.version,
                    report.elapsed.as_secs_f64() * 1000.
                ),
            ),
            Status::Failed => ("连接失败", RED, String::new()),
        };
        let mark = container(
            row![
                block(4., 10., WHITE),
                block(4., 19., WHITE),
                block(4., 14., WHITE),
            ]
            .spacing(3)
            .align_y(Center),
        )
        .center(34)
        .style(|_| panel(BLUE, 9.));
        let header = row![
            mark,
            text("Media Desktop").size(20).font(BOLD).color(INK),
            space::horizontal(),
            block(8., 8., tone),
            text(format!("本机服务{status}")).size(14).color(tone),
            text(details).size(13).color(MUTED),
            control(
                "重新检测",
                (!matches!(self.status, Status::Checking)).then_some(Message::Refresh),
                INK,
                false
            )
        ]
        .align_y(Center)
        .spacing(11)
        .padding([14, 28]);
        let base = column![
            container(header).style(|_| panel(WHITE, 0.)),
            line(),
            container(
                self.profiles
                    .page(self.management.is_some())
                    .map(Message::Profiles)
            )
            .padding([22, 28])
            .center_x(Fill)
            .height(Fill)
        ];
        let page = container(base).style(|_| panel(color!(0xf3f6fb), 0.));
        let content = if let Some(form) = &self.profiles.form {
            self.profiles.dialog(form)
        } else if let Some(dialog) = self.profiles.account_panel() {
            dialog.map(Action::Accounts)
        } else {
            return stack![page].into();
        };
        let dialog = container(content.map(Message::Profiles))
            .padding(20)
            .center(Fill)
            .style(|_| panel(INK.scale_alpha(0.34), 0.));
        stack![page, opaque(dialog)].into()
    }
}

#[derive(Clone, PartialEq)]
struct Choice(Proxy, String);

impl fmt::Display for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}

fn ident(id: &str) -> String {
    format!("#{id:.8}")
}

impl Profiles {
    fn page(&self, enabled: bool) -> Element<'_, Action> {
        let empty = self.loaded && self.items.is_empty();
        let mut heading = row![text("浏览器配置").size(25).font(BOLD).color(INK)]
            .align_y(Center)
            .spacing(10);
        if self.loaded {
            heading = heading.push(
                container(text(self.items.len().to_string()).size(14).color(BLUE))
                    .padding([3, 10])
                    .style(|_| panel(color!(0xe1eafe), 12.)),
            );
        }
        heading = heading.push(space::horizontal());
        if self.loaded {
            heading = heading.push(control(
                "刷新列表",
                self.can_reload().then_some(Action::Reload),
                INK,
                false,
            ));
            if !empty {
                heading = heading.push(control("＋ 新建配置", Some(Action::New), BLUE, true));
            }
        }
        let mut page = column![heading].spacing(16).max_width(1120).height(Fill);
        if self.loaded
            && let Some(error) = &self.list_error
        {
            page = page.push(
                text(format!("刷新失败，仍显示上次的列表。{}", error_text(error)))
                    .size(14)
                    .color(RED),
            );
        } else if let Some(notice) = self.notice {
            page = page.push(text(notice).size(14).color(GREEN));
        } else if self.loaded && !empty {
            let hint = if self.accounts.is_some() {
                "请在 Chrome 窗口中登录，完成后可通过「站点账号」核验身份。"
            } else {
                "打开站点后，请在独立的 Chrome 窗口中完成登录。"
            };
            page = page.push(text(hint).size(14).color(MUTED));
        }
        let body = if !enabled {
            placeholder(
                "配置管理不可用",
                "请检查本机数据目录和服务启动记录后重启工作台。",
                None,
            )
        } else if !self.loaded {
            if let Some(error) = &self.list_error {
                placeholder(
                    "无法读取配置",
                    error_text(error),
                    Some(("重新加载", Action::Reload)),
                )
            } else {
                placeholder("正在读取本机配置…", "", None)
            }
        } else if empty {
            placeholder(
                "还没有浏览器配置",
                "先新建配置，再打开豆包或 Muse。请在独立的 Chrome 窗口中登录。",
                Some(("＋ 新建配置", Action::New)),
            )
        } else {
            self.table()
        };
        page.push(
            container(body)
                .padding(1)
                .width(Fill)
                .height(Fill)
                .style(card),
        )
        .into()
    }

    fn table(&self) -> Element<'_, Action> {
        let header = row![
            text("配置与网络出口").width(Fill),
            text("运行状态").width(86),
            text("浏览器操作").width(228).align_x(Center)
        ]
        .padding([13, 20])
        .spacing(10);
        let mut rows = column![];
        for item in &self.items {
            rows = rows.push(self.entry(item)).push(line());
        }
        column![
            container(header).style(|_| container::Style {
                text_color: Some(MUTED),
                ..panel(color!(0xf8fafd), 11.)
            }),
            line(),
            scrollable(rows).height(Fill)
        ]
        .into()
    }

    fn entry<'a>(&'a self, item: &'a Profile) -> Element<'a, Action> {
        let id = &item.profile_id;
        let (phase, tone) = if self.in_flight(id) {
            ("请求中", BLUE)
        } else {
            match item.phase {
                Phase::Stopped => ("已停止", MUTED),
                Phase::Starting => ("启动中", BLUE),
                Phase::Running => ("运行中", GREEN),
                Phase::Stopping => ("关闭中", BLUE),
                Phase::Uncertain => ("待核实", RED),
                Phase::Retired => ("已退役", MUTED),
            }
        };
        let editable = item.phase == Phase::Stopped && !self.in_flight(id);
        let meta = format!(
            "{}   ·   版本 {}   ·   {}",
            ident(id),
            item.revision,
            self.output(&item.proxy)
        );
        let browser = |site| Action::Browser(id.clone(), item.revision, site);
        let actions = row![
            cell(
                "打开豆包",
                self.can_open(item).then(|| browser(Some(Site::Doubao))),
                BLUE,
                true,
                88
            ),
            cell(
                "Muse",
                self.can_open(item).then(|| browser(Some(Site::Muse))),
                BLUE,
                false,
                68
            ),
            cell(
                "关闭",
                self.can_close(item).then(|| browser(None)),
                INK,
                false,
                58
            )
        ]
        .width(228)
        .spacing(7);
        let top = row![
            column![
                text(&item.display_name).size(17).color(INK).font(BOLD),
                text(meta)
                    .size(13)
                    .color(if self.known(&item.proxy) { MUTED } else { RED })
            ]
            .spacing(5)
            .width(Fill),
            container(
                row![block(7., 7., tone), text(phase).size(14).color(tone)]
                    .spacing(7)
                    .align_y(Center)
            )
            .width(86),
            actions
        ]
        .spacing(10)
        .align_y(Center);
        let mut bottom = row![].align_y(Center).spacing(7);
        if let Some(accounts) = &self.accounts {
            if let Some(list) = accounts.lists.get(id) {
                let summary = format!(
                    "豆包 · {}      Muse · {}",
                    list.status(item, Site::Doubao),
                    list.status(item, Site::Muse)
                );
                bottom = bottom.push(text(summary).size(14).color(MUTED).width(Fill));
            } else {
                bottom = bottom.push(space::horizontal());
            }
            bottom = bottom.push(cell(
                "站点账号",
                (!self.in_flight(id)).then(|| Action::Accounts(AccountAction::Show(id.clone()))),
                INK,
                false,
                88,
            ));
        } else {
            bottom = bottom.push(
                text("站点核验不可用，可在浏览器中手动登录。")
                    .width(Fill)
                    .size(13)
                    .color(MUTED),
            );
        }
        bottom = bottom
            .push(cell(
                "编辑",
                editable.then(|| Action::Edit(id.clone())),
                INK,
                false,
                68,
            ))
            .push(cell(
                "退役",
                editable.then(|| Action::Retire(id.clone())),
                RED,
                false,
                58,
            ));
        let mut entry = column![top, bottom].spacing(12).padding([16, 20]);
        if let Some(message) = self.browser_error(item) {
            entry = entry.push(text(message).size(14).color(RED));
        }
        entry.into()
    }

    fn output(&self, proxy: &Proxy) -> String {
        match proxy {
            Proxy::Direct => "直连".to_owned(),
            Proxy::Clash(id) => self
                .nodes
                .iter()
                .find(|(key, _)| key == id)
                .map(|(_, name)| format!("Clash · {name}"))
                .unwrap_or_else(|| format!("节点失效 · {id}")),
        }
    }

    fn dialog<'a>(&'a self, form: &'a Form) -> Element<'a, Action> {
        let (title, submit) = match form.mode {
            Mode::Create => ("新建配置", "创建配置"),
            Mode::Edit(_) => ("编辑配置", "保存修改"),
            Mode::Retire(_) => ("确认退役配置？", "确认退役"),
        };
        let mut body = column![
            row![
                text(title).font(BOLD).color(INK).size(22),
                space::horizontal(),
                text(ident(&form.id)).size(13).color(MUTED)
            ]
            .align_y(Center),
        ]
        .spacing(18);
        if form.retiring() {
            body = body
                .push(
                    text(format!("{}   ·   {}", form.name, self.output(&form.proxy)))
                        .size(16)
                        .color(INK),
                )
                .push(
                    text("退役后将从列表中移除，无法重新启用。磁盘上的浏览器资料会保留。")
                        .size(15)
                        .color(RED),
                );
        } else {
            body = body.push(self.fields(form));
        }
        let primary = match &form.issue {
            Some(Issue::Review) => {
                if let Some(item) = self.find(&form.id) {
                    body = body.push(text(format!("当前版本 {}   ·   {}   ·   {}\n上方保留了你的草稿。核对后可基于当前版本继续编辑。", item.revision, item.display_name, self.output(&item.proxy))).size(14).color(BLUE));
                }
                control("基于当前版本继续编辑", Some(Action::UseLatest), BLUE, true)
            }
            Some(Issue::Read(reason) | Issue::Verify(reason)) => {
                body = body.push(text(*reason).size(14).color(if self.reading() {
                    BLUE
                } else {
                    RED
                }));
                control(
                    if self.reading() {
                        "读取中…"
                    } else {
                        "重新读取"
                    },
                    (!self.busy()).then_some(Action::Read),
                    BLUE,
                    true,
                )
            }
            Some(Issue::Blocked(reason)) => {
                body = body.push(text(*reason).size(14).color(RED));
                control("关闭", Some(Action::Cancel), INK, false)
            }
            issue => {
                if let Some(Issue::Retry(reason)) = issue {
                    body = body.push(text(*reason).size(14).color(RED));
                }
                control(
                    if self.busy() { "提交中…" } else { submit },
                    self.can_submit(form).then_some(Action::Submit),
                    if form.retiring() { RED } else { BLUE },
                    true,
                )
            }
        };
        let mut buttons = row![space::horizontal()].spacing(10);
        if !matches!(form.issue, Some(Issue::Blocked(_))) {
            buttons = buttons.push(control(
                "取消",
                (!self.busy()).then_some(Action::Cancel),
                INK,
                false,
            ));
        }
        let content = body.push(line()).push(buttons.push(primary)).padding(26);
        container(scrollable(content)).width(470).style(card).into()
    }

    fn fields<'a>(&'a self, form: &'a Form) -> Element<'a, Action> {
        let mutable = !self.busy() && form.editable();
        let name = text_input("输入配置名称", &form.name)
            .id("name")
            .size(15)
            .padding([10, 12])
            .style(|_, status| text_input::Style {
                background: WHITE.into(),
                border: field_border(matches!(
                    status,
                    text_input::Status::Focused { .. } | text_input::Status::Hovered
                )),
                icon: MUTED,
                placeholder: MUTED,
                value: INK,
                selection: color!(0xd9e6ff),
            })
            .on_input_maybe(mutable.then_some(Action::Rename))
            .on_submit_maybe(self.can_submit(form).then_some(Action::Submit));
        let count = format!("{} / 80", form.name.trim().chars().count());
        let mut fields = column![
            row![
                text("配置名称").size(15).color(INK),
                space::horizontal(),
                text(count)
                    .size(13)
                    .color(if !form.name.is_empty() && !form.valid_name() {
                        RED
                    } else {
                        MUTED
                    })
            ],
            name,
            Space::new().height(3),
            text("默认出口").size(15).color(INK)
        ]
        .spacing(9);
        if mutable && (!self.nodes.is_empty() || !self.known(&form.proxy)) {
            let options = std::iter::once(Choice(Proxy::Direct, "直连".to_owned()))
                .chain(self.nodes.iter().map(|(key, name)| {
                    Choice(Proxy::Clash(key.clone()), format!("Clash · {name}"))
                }))
                .collect::<Vec<_>>();
            let selected = Choice(form.proxy.clone(), self.output(&form.proxy));
            fields = fields.push(
                pick_list(options, Some(selected), |choice| Action::Select(choice.0))
                    .padding([10, 12])
                    .style(|_, status| pick_list::Style {
                        background: WHITE.into(),
                        border: field_border(!matches!(status, pick_list::Status::Active)),
                        placeholder_color: MUTED,
                        text_color: INK,
                        handle_color: MUTED,
                    })
                    .menu_style(|_| iced::widget::overlay::menu::Style {
                        background: WHITE.into(),
                        border: field_border(false),
                        text_color: INK,
                        selected_text_color: BLUE,
                        selected_background: color!(0xeaf1ff).into(),
                        shadow: Default::default(),
                    })
                    .text_size(15)
                    .width(Fill),
            );
        } else {
            fields = fields.push(
                container(text(self.output(&form.proxy)).color(INK).size(15))
                    .padding([10, 12])
                    .width(Fill)
                    .style(|_| panel(color!(0xf2f5fa), 5.)),
            );
        }
        if !self.known(&form.proxy) {
            fields = fields.push(
                text("原节点已失效，请重新选择默认出口。")
                    .size(13)
                    .color(RED),
            );
        } else if self.nodes.is_empty() {
            fields = fields.push(
                text("本机未配置 Clash 节点，仅可直连。")
                    .size(13)
                    .color(MUTED),
            );
        }
        fields.into()
    }
}

fn placeholder(
    title: &'static str,
    hint: &'static str,
    action: Option<(&'static str, Action)>,
) -> Element<'static, Action> {
    let icon = container(
        column![
            row![
                block(4., 4., BLUE),
                block(4., 4., BLUE),
                block(4., 4., BLUE)
            ]
            .spacing(3),
            block(44., 2., BLUE),
            Space::new().height(10)
        ]
        .spacing(6),
    )
    .padding(7)
    .style(|_| container::Style {
        border: border::rounded(8).width(2).color(BLUE),
        ..panel(color!(0xeaf1ff), 8.)
    });
    let mut content = column![
        icon,
        text(title).size(19).font(BOLD).color(INK),
        text(hint).size(14).color(MUTED)
    ]
    .spacing(12)
    .align_x(Center);
    if let Some((label, event)) = action {
        content =
            content
                .push(Space::new().height(2))
                .push(control(label, Some(event), BLUE, true));
    }
    container(content).center(Fill).into()
}
