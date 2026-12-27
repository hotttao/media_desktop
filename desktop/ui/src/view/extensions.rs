use super::*;
use iced::widget::{column, toggler};
use profile_client::{ExtensionState, Extensions};

pub(super) fn selection(options: Extensions) -> &'static str {
    match (options.side_panel, options.cookie_bridge) {
        (false, false) => "已关闭",
        (true, false) => "侧边栏",
        (false, true) => "CookieBridge",
        (true, true) => "侧边栏 · CookieBridge",
    }
}

pub(super) fn fields(options: Extensions, editable: bool) -> Element<'static, Action> {
    let choice =
        |icon, label: &'static str, description: &'static str, on, change: fn(bool) -> Action| {
            let tone = if on { ACCENT } else { MUTED };
            let toggle = toggler(on)
                .size(21)
                .on_toggle_maybe(editable.then_some(change))
                .style(move |theme, status| {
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
                });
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
            "快捷访问站点、保存草稿和复制提示词",
            options.side_panel,
            Action::SidePanel
        ),
        line(),
        choice(
            Glyph::Shield,
            "CookieBridge",
            "独立插件，需另行提供兼容版本",
            options.cookie_bridge,
            Action::CookieBridge
        ),
    ];
    column![
        row![
            text("扩展").size(15).color(INK),
            space::horizontal(),
            text("内置侧边栏 · 外部插件").size(12).color(MUTED),
        ]
        .align_y(Center),
        container(controls).width(Fill).style(card),
        text("下次启动生效。仅支持自动加载到受管 Chromium。")
            .size(13)
            .color(MUTED),
    ]
    .spacing(9)
    .into()
}

fn status(state: ExtensionState, phase: Phase) -> (&'static str, Color) {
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

impl App {
    pub(super) fn extension_settings(&self, p: &Profile) -> Ui<'static> {
        let options = p.extensions;
        let can_edit = p.phase == Phase::Stopped && !self.profiles.in_flight(&p.profile_id);
        let (label, tone) = status(p.extension_state, p.phase);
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
        if !enabled {
            return edit.into();
        }

        let mut info = column![].spacing(9).width(Fill);
        let state = p.extension_state;
        if options.side_panel {
            let failed = matches!(
                state,
                ExtensionState::Unavailable | ExtensionState::CookieBridgeOnly
            );
            let hint = if failed {
                "侧边栏未加载，请检查是否使用受管 Chromium。"
            } else {
                "打开站点后，点浏览器右上角「扩展程序 → Media Desktop」展开侧边栏。"
            };
            info = info.push(text(hint).size(13).color(if failed { RED } else { MUTED }));
        }
        if options.cookie_bridge {
            let failed = matches!(
                state,
                ExtensionState::Unavailable | ExtensionState::SidePanelOnly
            );
            let hint = if failed {
                "CookieBridge 未加载。请检查 Chromium 和插件目录，旧版本 1.2.0 不兼容。"
            } else {
                "在「扩展程序 → CookieBridge」中操作。平台授权状态由插件单独确认。"
            };
            info = info.push(text(hint).size(13).color(if failed { RED } else { MUTED }));
        }
        if matches!(
            state,
            ExtensionState::Unavailable
                | ExtensionState::SidePanelOnly
                | ExtensionState::CookieBridgeOnly
        ) {
            info = info.push(control(
                "查看设置方法",
                Some(Message::Navigate(Page::Help)),
                ACCENT,
                false,
            ));
        }
        if options.cookie_bridge {
            let open = |label, site| {
                let action = Action::Browser(p.profile_id.clone(), p.revision, Some(site));
                control(
                    label,
                    self.profiles.can_open(p).then_some(profile_action(action)),
                    INK,
                    false,
                )
            };
            info = info.push(
                row![
                    open("打开抖音", Destination::Douyin),
                    open("打开小红书", Destination::Xiaohongshu)
                ]
                .spacing(10),
            );
        }
        let inset = iced::Padding::default().left(49).right(18).bottom(16);
        column![edit, container(info).padding(inset)].into()
    }
}
