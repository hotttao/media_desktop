use super::*;
use iced::widget::{column, toggler};
use profile_client::{BrowserEngine, ExtensionState, Extensions};

pub(super) fn selection(options: Extensions) -> &'static str {
    match (options.side_panel, options.cookie_bridge) {
        (false, false) => "已关闭",
        (true, false) => "侧边栏",
        (false, true) => "CookieBridge",
        (true, true) => "侧边栏 · CookieBridge",
    }
}

pub(super) fn switch_style(on: bool) -> impl Fn(&iced::Theme, toggler::Status) -> toggler::Style {
    move |theme, status| {
        let track = if on { GREEN } else { color!(0xc8cfcc) };
        let background = match status {
            toggler::Status::Disabled { .. } => track.scale_alpha(0.5),
            toggler::Status::Hovered { .. } if on => ACCENT,
            toggler::Status::Hovered { .. } => color!(0xaeb8b4),
            _ => track,
        };
        toggler::Style {
            background: background.into(),
            foreground: WHITE.into(),
            ..toggler::default(theme, status)
        }
    }
}

pub(super) fn fields(options: Extensions, editable: bool) -> Element<'static, Action> {
    let choice =
        |icon, label: &'static str, description: &'static str, on, change: fn(bool) -> Action| {
            let tone = if on { ACCENT } else { MUTED };
            let toggle = toggler(on)
                .size(21)
                .on_toggle_maybe(editable.then_some(change))
                .style(switch_style(on));
            row![
                container(glyph(icon, 18, tone))
                    .center(32)
                    .style(move |_| panel(if on { MINT } else { SUBTLE }, 9.)),
                column![
                    text(label).font(MEDIUM).size(14).color(INK),
                    text(description).size(12).color(MUTED),
                ]
                .spacing(3)
                .width(Fill),
                toggle,
            ]
            .align_y(Center)
            .spacing(11)
            .padding([11, 13])
        };
    let controls = column![
        choice(
            Glyph::Panel,
            "侧边栏",
            "Muse 多图视频、站点快捷入口和本地草稿",
            options.side_panel,
            Action::SidePanel
        ),
        line(),
        choice(
            Glyph::Shield,
            "CookieBridge",
            "Crawler · 打开抖音、小红书等站点登录",
            options.cookie_bridge,
            Action::CookieBridge
        ),
    ];
    column![
        row![
            text("扩展").size(15).color(INK),
            space::horizontal(),
            text("Media Desktop · Crawler").size(12).color(MUTED),
        ]
        .align_y(Center),
        container(controls).width(Fill).style(card),
        text("仅受管 Chromium 可自动加载。配对不会授予网站访问权限。")
            .size(13)
            .color(MUTED),
    ]
    .spacing(9)
    .into()
}

pub(super) fn incompatible(engine: BrowserEngine, options: Extensions) -> bool {
    engine == BrowserEngine::Chrome && (options.side_panel || options.cookie_bridge)
}

fn status(
    engine: BrowserEngine,
    options: Extensions,
    state: ExtensionState,
    phase: Phase,
) -> (&'static str, Color) {
    if incompatible(engine, options) {
        return ("不支持自动加载", RED);
    }
    match state {
        ExtensionState::Off => ("已关闭", MUTED),
        ExtensionState::Pending if phase == Phase::Stopped => ("下次启动生效", ACCENT),
        ExtensionState::Pending if phase == Phase::Stopping => ("正在关闭", MUTED),
        ExtensionState::Pending if phase == Phase::Uncertain => ("待核实", MUTED),
        ExtensionState::Pending => ("等待加载", MUTED),
        ExtensionState::Ready => ("启动时已加载", GREEN),
        ExtensionState::SidePanelOnly => ("仅侧边栏已加载", ACCENT),
        ExtensionState::CookieBridgeOnly => ("仅 CookieBridge 已加载", ACCENT),
        ExtensionState::Unavailable => ("不可用", RED),
    }
}

pub(super) fn chrome_notice(p: &Profile) -> Ui<'static> {
    let title = format!("系统 Chrome 无法自动加载 {}", selection(p.extensions));
    let detail = column![
        text(title).size(14).font(MEDIUM).color(INK),
        text("可沿用代理、网站和扩展设置新建受管浏览器。原登录保留，新浏览器需重新登录。")
            .size(13)
            .color(MUTED)
    ]
    .width(Fill)
    .spacing(5);
    let action = control(
        "按此设置新建",
        Some(profile_action(Action::NewFromChrome(p.profile_id.clone()))),
        GREEN,
        false,
    );
    container(row![detail, action].spacing(12).align_y(Center))
        .width(Fill)
        .padding([12, 16])
        .style(|_| panel(color!(0xfff7e8), 10.))
        .into()
}

impl App {
    pub(super) fn extension_settings(&self, p: &Profile) -> Ui<'static> {
        let options = p.extensions;
        let can_edit = p.phase == Phase::Stopped && !self.profiles.in_flight(&p.profile_id);
        let (label, tone) = status(p.engine, options, p.extension_state, p.phase);
        let enabled = options.side_panel || options.cookie_bridge;
        let mut header = row![
            glyph(Glyph::Extensions, 19, color!(0x616963)),
            text("扩展").size(14).color(INK),
            text(if enabled { selection(options) } else { "" })
                .size(13)
                .color(MUTED)
                .width(Fill),
            container(text(label).size(12).color(tone))
                .padding([4, 9])
                .style(move |_| panel(tone.scale_alpha(0.09), 16.)),
        ]
        .spacing(12)
        .align_y(Center);
        if can_edit {
            header = header.push(glyph(Glyph::Next, 15, MUTED));
        }
        let edit = button(header)
            .width(Fill)
            .padding([14, 18])
            .style(soft(WHITE, 11.))
            .on_press_maybe(can_edit.then(|| profile_action(Action::Edit(p.profile_id.clone()))));
        let new_browser = || {
            control(
                "新建扩展浏览器",
                Some(profile_action(Action::NewExtensions)),
                ACCENT,
                false,
            )
        };
        if !enabled {
            return column![
                edit,
                container(
                    row![
                        text(if p.engine == BrowserEngine::Chrome {
                            "系统 Chrome 无法自动加载，旧登录资料将保留"
                        } else {
                            "侧边栏和 Crawler 均未开启"
                        })
                        .size(13)
                        .color(MUTED)
                        .width(Fill),
                        new_browser()
                    ]
                    .align_y(Center)
                    .spacing(8)
                )
                .padding(iced::Padding::default().left(49).right(18).bottom(14))
            ]
            .into();
        }

        let mut info = column![].spacing(9).width(Fill);
        let state = p.extension_state;
        let manage = p.phase == Phase::Running || p.proxy == Proxy::Direct;
        if manage {
            let action = Action::Browser(
                p.profile_id.clone(),
                p.revision,
                Some(Destination::Extensions),
            );
            info = info.push(
                row![
                    control(
                        "查看扩展",
                        self.profiles.can_open(p).then_some(profile_action(action)),
                        ACCENT,
                        false
                    ),
                    text(if p.engine == BrowserEngine::Chrome {
                        "仅查看 Chrome 已安装的扩展。需要自动加载请在上方按此设置新建。"
                    } else {
                        "在浏览器右上角的拼图菜单中可固定图标"
                    })
                    .size(13)
                    .color(MUTED)
                    .width(Fill)
                ]
                .align_y(Center)
                .spacing(12),
            );
        } else {
            info = info.push(
                text("请先打开站点验证代理，再查看扩展。")
                    .size(13)
                    .color(MUTED),
            );
        }
        let inset = iced::Padding::default().left(49).right(18).bottom(16);
        if incompatible(p.engine, options) {
            return column![edit, container(info).padding(inset)].into();
        }
        if options.side_panel {
            let failed = matches!(
                state,
                ExtensionState::Unavailable | ExtensionState::CookieBridgeOnly
            );
            let hint = if failed {
                "侧边栏未加载，请检查是否使用受管 Chromium。"
            } else {
                "点「扩展程序 → Media Desktop」展开侧边栏。"
            };
            info = info.push(text(hint).size(13).color(if failed { RED } else { MUTED }));
        }
        if options.cookie_bridge {
            let failed = matches!(
                state,
                ExtensionState::Unavailable | ExtensionState::SidePanelOnly
            );
            let hint = if failed {
                "CookieBridge 未加载。请检查 Chromium、插件目录、包摘要和平台地址。"
            } else {
                match (&self.infra, &self.platform.username) {
                    (None, _) => "当前使用离线扩展。请配置 Infra 后重新启动工作台。",
                    (_, None) => "请先点右上角「登录 Infra」，再重新打开该浏览器。",
                    _ => "在浏览器的拼图菜单中打开 CookieBridge，核对配对码后在桌面确认。",
                }
            };
            info = info.push(text(hint).size(13).color(if failed { RED } else { MUTED }));
        }
        if matches!(
            state,
            ExtensionState::Unavailable
                | ExtensionState::SidePanelOnly
                | ExtensionState::CookieBridgeOnly
        ) {
            if state == ExtensionState::Unavailable {
                info = info.push(new_browser());
            }
            info = info.push(control(
                "查看设置方法",
                Some(Message::Navigate(Page::Help)),
                ACCENT,
                false,
            ));
        }
        column![edit, container(info).padding(inset)].into()
    }
}

#[test]
fn chrome_never_promises_autoload_or_reports_a_package_error() {
    for (phase, state) in [
        (Phase::Stopped, ExtensionState::Pending),
        (Phase::Running, ExtensionState::Unavailable),
    ] {
        for (side_panel, cookie_bridge) in [(true, false), (false, true), (true, true)] {
            let options = Extensions {
                side_panel,
                cookie_bridge,
            };
            assert_eq!(
                status(BrowserEngine::Chrome, options, state, phase).0,
                "不支持自动加载"
            );
            assert!(!incompatible(BrowserEngine::Chromium, options));
            assert!(!incompatible(BrowserEngine::Unknown, options));
        }
    }
    assert_eq!(
        status(
            BrowserEngine::Chrome,
            Extensions::default(),
            ExtensionState::Off,
            Phase::Stopped
        )
        .0,
        "已关闭"
    );
}
