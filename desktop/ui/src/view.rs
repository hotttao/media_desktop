mod accounts;
mod art;
mod detail;
mod extensions;
mod images;
mod infra;
mod shell;
mod shortcuts;
use crate::workspace::Page;
use art::{Glyph, glyph, logo, portrait, site_icon};

use super::{
    App, FONT, Message, Status,
    profiles::{Action, Destination, Form, Issue, Mode, NodeStatus, Profiles, error_text},
};
use crate::accounts::{Action as AccountAction, Site};
use iced::{
    Alignment::Center,
    Color, Element, Fill, Font, border, color, font,
    widget::{
        Space, button, column, container, opaque, pick_list, row, space, stack, text, text_input,
    },
};
use profile_client::{Phase, Profile, Proxy};
use std::fmt;

const INK: Color = color!(0x202423);
const MUTED: Color = color!(0x737a78);
const LINE: Color = color!(0xe6e9e8);
const ACCENT: Color = color!(0x07855f);
const RED: Color = color!(0xc04242);
const GREEN: Color = color!(0x0a9168);
const WHITE: Color = Color::WHITE;

fn scrollable<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> iced::widget::Scrollable<'a, M> {
    use iced::widget::scrollable as scroll;
    iced::widget::scrollable(content)
        .direction(scroll::Direction::Vertical(
            scroll::Scrollbar::new().width(5).scroller_width(5),
        ))
        .style(|theme, status| {
            let mut style = scroll::default(theme, status);
            let rail = &mut style.vertical_rail;
            rail.background = None;
            rail.border = Default::default();
            rail.scroller.border = border::rounded(5);
            rail.scroller.background = color!(0xcbd2ce).into();
            style
        })
}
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
        .color(if active { ACCENT } else { color!(0xd8dddb) })
}

fn card(_: &iced::Theme) -> container::Style {
    container::Style {
        border: border::rounded(12).width(1).color(LINE),
        ..panel(WHITE, 12.)
    }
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
                    (color!(0x999f9c), color!(0xf2f4f3), Color::TRANSPARENT)
                }
                button::Status::Active if solid => (WHITE, tone, tone),
                _ if solid => (WHITE, tone.scale_alpha(0.86), tone),
                button::Status::Active => (tone, WHITE, LINE),
                _ => (tone, color!(0xf4faf7), tone),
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

#[derive(Clone, PartialEq)]
struct Choice(Proxy, String);

impl fmt::Display for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&cut(&self.1, 43))
    }
}

fn ident(id: &str) -> String {
    format!("#{id:.8}")
}

impl Profiles {
    fn node_refresh(&self) -> Element<'static, Action> {
        let n = self.nodes.len();
        let (state, tone) = match self.node_status {
            NodeStatus::Idle => ("待刷新", MUTED),
            NodeStatus::Refreshing => ("刷新中…", ACCENT),
            NodeStatus::Updated if self.subscription.subscription_failed => ("使用已有列表", MUTED),
            NodeStatus::Updated => ("已刷新", ACCENT),
            NodeStatus::Failed if n == 0 => ("刷新失败，请重试", RED),
            NodeStatus::Failed => ("刷新失败，保留上次列表", RED),
        };
        let action = (self.node_status != NodeStatus::Refreshing).then_some(Action::RefreshNodes);
        row![
            text(format!("Clash · {n} 个节点")).size(13).color(INK),
            text(state).size(12).color(tone).width(Fill),
            button(
                row![
                    glyph(
                        Glyph::Refresh,
                        14,
                        if action.is_some() { ACCENT } else { MUTED }
                    ),
                    text("刷新节点")
                        .size(13)
                        .color(if action.is_some() { ACCENT } else { MUTED })
                ]
                .spacing(6)
                .align_y(Center)
            )
            .style(soft(MINT, 7.))
            .padding([6, 10])
            .on_press_maybe(action),
        ]
        .align_y(Center)
        .spacing(10)
        .into()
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
            Mode::Create => ("新建浏览器", "创建浏览器"),
            Mode::Edit(_) => ("编辑浏览器", "保存修改"),
            Mode::Retire(_) => ("退役此浏览器？", "确认退役"),
        };
        let heading = if form.sites_tab && matches!(form.mode, Mode::Edit(_)) {
            format!("{title} · {}", cut(&form.name, 14))
        } else {
            title.to_string()
        };
        let mut body = column![
            row![
                text(heading).font(BOLD).color(INK).size(19),
                space::horizontal(),
                glyph(Glyph::Browser, 21, MUTED)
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
            let editable = !self.busy() && form.editable();
            body = body.push(shortcuts::tabs(form, editable));
            if self
                .find(&form.id)
                .is_some_and(|p| p.engine == profile_client::BrowserEngine::Chrome)
            {
                body = body.push(text("此配置使用系统 Chrome，只能保存扩展偏好。启用后请回首页点「按此设置新建」，在受管 Chromium 中使用扩展。")
                    .size(13).color(RED));
            }
            body = if form.sites_tab {
                body.push(shortcuts::choices(form, editable))
            } else {
                body.push(self.fields(form))
                    .push(extensions::fields(form.extensions, editable))
            };
        }
        if matches!(form.mode, Mode::Create) && !form.sites_tab {
            body = body.push(
                text("每个浏览器独立保存登录资料和扩展设置。")
                    .size(13)
                    .color(MUTED),
            );
        }
        if form.sites_tab && form.editable() && (!form.valid_name() || !self.known(&form.proxy)) {
            let hint = if !form.valid_name() {
                "请先在「基本设置」填写有效的浏览器名称。"
            } else {
                "请先在「基本设置」选择可用的代理节点。"
            };
            body = body.push(text(hint).size(13).color(RED));
        }
        let primary = match &form.issue {
            Some(Issue::Review) => {
                if let Some(item) = self.find(&form.id) {
                    body = body.push(text(format!(
                        "当前版本 {}   ·   {}   ·   {}\n扩展设置    {}\n快捷访问    {}\n上方保留了你的草稿。核对后可基于当前版本继续编辑。",
                        item.revision, item.display_name, self.output(&item.proxy), extensions::selection(item.extensions),shortcuts::summary(item)
                    )).size(14).color(ACCENT));
                }
                control(
                    "基于当前版本继续编辑",
                    Some(Action::UseLatest),
                    ACCENT,
                    true,
                )
            }
            Some(Issue::Read(reason) | Issue::Verify(reason)) => {
                body = body.push(text(*reason).size(14).color(if self.reading() {
                    ACCENT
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
                    ACCENT,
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
                    if form.retiring() { RED } else { ACCENT },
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
        let name = text_input("输入浏览器名称", &form.name)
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
                selection: color!(0xcaeee1),
            })
            .on_input_maybe(mutable.then_some(Action::Rename))
            .on_submit_maybe(self.can_submit(form).then_some(Action::Submit));
        let count = format!("{} / 80", form.name.trim().chars().count());
        let mut fields = column![
            row![
                text("浏览器名称").size(15).color(INK),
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
            text("网络代理").size(15).color(INK)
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
                        selected_text_color: ACCENT,
                        selected_background: color!(0xe7f6ef).into(),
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
                    .style(|_| panel(color!(0xf6f7f7), 5.)),
            );
        }
        fields = fields.push(self.node_refresh());
        if !self.known(&form.proxy) {
            fields = fields.push(
                text("原节点已失效，请重新选择网络代理。")
                    .size(13)
                    .color(RED),
            );
        } else if self.nodes.is_empty() && self.node_status == NodeStatus::Updated {
            fields = fields.push(
                text("未发现节点，请检查 Clash Verge 配置后刷新。")
                    .size(13)
                    .color(MUTED),
            );
        }
        fields.into()
    }
}

const SUBTLE: Color = color!(0xf4f5f5);
const MINT: Color = color!(0xe5f5ee);
const MEDIUM: Font = Font {
    weight: font::Weight::Medium,
    ..FONT
};
type Ui<'a> = Element<'a, Message>;

fn dot(tone: Color) -> Ui<'static> {
    container(Space::new().width(7).height(7))
        .style(move |_| panel(tone, 4.))
        .into()
}

fn cut(s: &str, limit: usize) -> String {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        units += if c.is_ascii() { 1 } else { 2 };
        if units > limit {
            return format!("{}…", &s[..i]);
        }
    }
    s.to_owned()
}

fn soft(bg: Color, round: f32) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, s| {
        let color = match s {
            button::Status::Active | button::Status::Disabled => bg,
            button::Status::Hovered => {
                if bg == MINT {
                    color!(0xd9f1e6)
                } else {
                    color!(0xedeff0)
                }
            }
            button::Status::Pressed => color!(0xe4e8e6),
        };
        button::Style {
            background: Some(color.into()),
            border: border::rounded(round),
            text_color: INK,
            ..Default::default()
        }
    }
}

fn hint<'a>(content: Ui<'a>, label: &'static str, side: iced::widget::tooltip::Position) -> Ui<'a> {
    iced::widget::tooltip(content, text(label).size(12).color(WHITE), side)
        .style(|_| panel(color!(0x29312f), 6.))
        .padding(7)
        .gap(5)
        .delay(std::time::Duration::from_millis(370))
        .into()
}

fn tool(icon: Glyph, label: &'static str, action: Option<Message>) -> Ui<'static> {
    let tone = if action.is_some() {
        color!(0x545c59)
    } else {
        color!(0xb7bdbb)
    };
    let item = button(glyph(icon, 18, tone))
        .on_press_maybe(action)
        .padding(7)
        .style(soft(Color::TRANSPARENT, 8.))
        .into();
    hint(item, label, iced::widget::tooltip::Position::Bottom)
}

fn profile_action(action: Action) -> Message {
    Message::Profiles(action)
}
fn accounts_action(action: AccountAction) -> Message {
    profile_action(Action::Accounts(action))
}

impl Profiles {
    fn phase(&self, p: &Profile) -> (&'static str, Color) {
        if self.in_flight(&p.profile_id) {
            return ("请求中", ACCENT);
        }
        match p.phase {
            Phase::Running => ("运行中", GREEN),
            Phase::Stopped => ("已停止", MUTED),
            Phase::Starting => ("启动中", ACCENT),
            Phase::Stopping => ("关闭中", ACCENT),
            Phase::Uncertain => ("待核实", RED),
            Phase::Retired => ("已退役", MUTED),
        }
    }
}
