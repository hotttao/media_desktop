use super::*;
use iced::widget::column;

const RAIL: Color = color!(0xf1f3f2);
const SIDE: Color = color!(0xf9faf9);
const BAR: u32 = 58;

fn rule() -> Ui<'static> {
    container(Space::new().width(1).height(Fill))
        .style(|_| panel(LINE, 0.))
        .into()
}

impl App {
    pub(crate) fn view(&self) -> Ui<'_> {
        let page = self.workspace.page;
        let has_list = matches!(
            page,
            Page::Browser | Page::Accounts | Page::Network | Page::Images
        );
        let mut panes = row![self.rail()];
        if has_list && !self.workspace.collapsed {
            panes = panes.push(self.sidebar()).push(rule());
        }
        let content = column![self.toolbar(has_list), line()]
            .extend(self.infra_banner())
            .push(self.body())
            .width(Fill)
            .height(Fill);
        let window = container(panes.push(content))
            .style(|_| panel(WHITE, 0.))
            .height(Fill);
        let popup = if let Some(form) = &self.profiles.form {
            self.profiles.dialog(form).map(profile_action)
        } else if let Some(dialog) = self.profiles.account_panel() {
            dialog.map(accounts_action)
        } else if self.workspace.info
            && let Some(p) = self.current()
        {
            self.info(p)
        } else {
            return stack![window].into();
        };
        let scrim = container(popup)
            .padding(18)
            .center(Fill)
            .style(|_| panel(color!(0x182620).scale_alpha(0.28), 0.));
        stack![window, opaque(scrim)].into()
    }

    pub(super) fn current(&self) -> Option<&Profile> {
        self.profiles.find(self.workspace.selected.as_deref()?)
    }

    fn rail(&self) -> Ui<'static> {
        let nav = |kind: Glyph, page: Page| {
            let active = self.workspace.page == page;
            let bg = if active { WHITE } else { Color::TRANSPARENT };
            let symbol = glyph(kind, 22, if active { ACCENT } else { color!(0x5b6360) });
            let item = button(container(symbol).center(40))
                .padding(0)
                .style(move |theme, s| {
                    let mut style = soft(bg, 12.)(theme, s);
                    if active {
                        style.shadow = iced::Shadow {
                            color: INK.scale_alpha(0.08),
                            offset: iced::Vector::new(0., 1.),
                            blur_radius: 5.,
                        };
                    }
                    style
                })
                .on_press(Message::Navigate(page))
                .into();
            hint(item, page.title(), iced::widget::tooltip::Position::Right)
        };
        let rail = column![
            container(logo(35)).height(BAR).center_y(BAR),
            Space::new().height(5),
            nav(Glyph::Browser, Page::Browser),
            nav(Glyph::Picture, Page::Images),
            nav(Glyph::Users, Page::Accounts),
            nav(Glyph::Globe, Page::Network),
            space::vertical(),
            nav(Glyph::Help, Page::Help),
            nav(Glyph::Sliders, Page::Service),
            Space::new().height(6)
        ]
        .spacing(10)
        .align_x(Center);
        container(rail)
            .height(Fill)
            .center_x(if self.workspace.compact { 54 } else { 62 })
            .style(|_| panel(RAIL, 0.))
            .into()
    }

    fn sidebar(&self) -> Ui<'_> {
        let p = &self.profiles;
        let w = &self.workspace;
        let title = row![
            text("Media Desktop")
                .size(if w.compact { 15 } else { 17 })
                .font(BOLD)
                .color(INK),
            space::horizontal(),
            tool(
                Glyph::Plus,
                "新建浏览器",
                p.loaded.then_some(profile_action(Action::New))
            )
        ]
        .align_y(Center)
        .height(BAR);
        let search = text_input("搜索浏览器", &w.query)
            .id("search")
            .on_input(Message::Search)
            .padding([7, 0])
            .size(14)
            .style(|_, _| text_input::Style {
                background: Color::TRANSPARENT.into(),
                border: Default::default(),
                icon: MUTED,
                value: INK,
                placeholder: color!(0x8a918e),
                selection: color!(0xcaeee1),
            });
        let mut find = row![glyph(Glyph::Search, 16, MUTED), search]
            .spacing(7)
            .align_y(Center)
            .padding([0, 10]);
        if !w.query.is_empty() {
            find = find.push(
                button(glyph(Glyph::Close, 15, MUTED))
                    .padding(1)
                    .on_press(Message::Search(String::new()))
                    .style(soft(WHITE, 4.)),
            );
        }
        let find = container(find).width(Fill).style(|_| container::Style {
            border: border::rounded(8).width(1).color(LINE),
            ..panel(WHITE, 8.)
        });
        let matches = p
            .items
            .iter()
            .filter(|item| w.matches(item))
            .collect::<Vec<_>>();
        let filter = if w.running_only {
            "仅运行中"
        } else {
            "全部浏览器"
        };
        let count = matches.len();
        let filter_button = button(glyph(
            Glyph::Filter,
            17,
            if w.running_only { ACCENT } else { MUTED },
        ))
        .padding(5)
        .on_press(Message::RunningOnly)
        .style(soft(
            if w.running_only {
                MINT
            } else {
                Color::TRANSPARENT
            },
            7.,
        ));
        let header = row![
            text(format!("{filter}  {count}"))
                .font(MEDIUM)
                .size(13)
                .color(MUTED),
            space::horizontal(),
            hint(
                filter_button.into(),
                if w.running_only {
                    "显示全部"
                } else {
                    "只看运行中"
                },
                iced::widget::tooltip::Position::Bottom
            ),
        ]
        .align_y(Center);
        let mut items = column![].spacing(4).width(Fill);
        let mut counts = std::collections::HashMap::new();
        for item in &p.items {
            *counts.entry(item.display_name.as_str()).or_insert(0usize) += 1;
        }
        for item in matches {
            let chosen = Some(&item.profile_id) == w.selected.as_ref();
            let (status, tone) = p.phase(item);
            let flag = if item.phase == Phase::Stopped {
                color!(0xb5bbb8)
            } else {
                tone
            };
            let label = cut(&item.display_name, if w.compact { 13 } else { 20 });
            let proxy = match &item.proxy {
                Proxy::Direct => "直连",
                Proxy::Clash(_) if p.known(&item.proxy) => "Clash",
                _ => "节点失效",
            };
            let duplicate = counts[item.display_name.as_str()] > 1;
            let detail = if duplicate {
                format!("{status} · #{:.4}", item.profile_id)
            } else {
                format!("{status} · {proxy}")
            };
            let info = column![
                text(label)
                    .font(if chosen { BOLD } else { MEDIUM })
                    .size(14)
                    .color(if chosen { color!(0x096945) } else { INK }),
                row![
                    dot(flag),
                    text(detail)
                        .size(12)
                        .color(if item.phase == Phase::Running {
                            GREEN
                        } else {
                            MUTED
                        })
                ]
                .spacing(5)
                .align_y(Center)
            ]
            .spacing(5)
            .width(Fill);
            let entry = row![portrait(&item.profile_id, 34), info]
                .spacing(11)
                .align_y(Center);
            items = items.push(
                button(entry)
                    .padding([10, 11])
                    .width(Fill)
                    .on_press(Message::Select(item.profile_id.clone()))
                    .style(soft(if chosen { MINT } else { Color::TRANSPARENT }, 10.)),
            );
        }
        if p.loaded && count == 0 && !p.items.is_empty() {
            items = items.push(
                container(text("没有符合条件的浏览器").size(13).color(MUTED))
                    .center_x(Fill)
                    .padding(10),
            );
        }
        if p.loaded && !p.items.is_empty() {
            items = items.push(
                button(
                    row![
                        glyph(Glyph::Plus, 16, MUTED),
                        text("新建浏览器").size(14).color(MUTED)
                    ]
                    .spacing(9)
                    .align_y(Center),
                )
                .padding([12, 11])
                .width(Fill)
                .on_press(profile_action(Action::New))
                .style(soft(Color::TRANSPARENT, 9.)),
            );
        }
        let (status, tone) = match self.status {
            Status::Checking => ("检测中", MUTED),
            Status::Ready(_) => ("已连接", GREEN),
            Status::Failed => ("连接失败", RED),
        };
        let footer = button(
            row![
                glyph(Glyph::Server, 16, MUTED),
                text("本机服务").size(13).color(MUTED),
                space::horizontal(),
                dot(tone),
                text(status).size(12).color(tone)
            ]
            .spacing(7)
            .align_y(Center),
        )
        .on_press(Message::Navigate(Page::Service))
        .width(Fill)
        .padding([10, 7])
        .style(soft(Color::TRANSPARENT, 8.));
        let pane = column![
            container(title).padding([0, 5]),
            container(find).padding([2, 3]),
            Space::new().height(10),
            container(header).padding([0, 6]),
            Space::new().height(5),
            scrollable(container(items).padding(iced::Padding::default().right(6))).height(Fill),
            line(),
            container(footer).padding([8, 0])
        ]
        .padding([0, 12]);
        container(pane)
            .width(if w.compact { 196 } else { 244 })
            .height(Fill)
            .style(|_| panel(SIDE, 0.))
            .into()
    }

    fn toolbar(&self, has_list: bool) -> Ui<'static> {
        let mut bar = row![]
            .align_y(Center)
            .spacing(10)
            .height(BAR)
            .padding([0, 18]);
        if has_list {
            bar = bar.push(tool(
                Glyph::Panel,
                if self.workspace.collapsed {
                    "显示浏览器列表"
                } else {
                    "收起浏览器列表"
                },
                Some(Message::ToggleSidebar),
            ));
        } else {
            bar = bar.push(tool(
                Glyph::Browser,
                "返回浏览器",
                Some(Message::Navigate(Page::Browser)),
            ));
        }
        let images = self.workspace.page == Page::Images;
        if images {
            let back = row![
                glyph(Glyph::Back, 17, ACCENT),
                text("返回").size(14).font(MEDIUM).color(ACCENT)
            ]
            .spacing(5)
            .align_y(Center);
            bar = bar.push(
                button(back)
                    .padding([7, 10])
                    .style(soft(MINT, 8.))
                    .on_press(Message::Navigate(self.workspace.images_origin)),
            );
        }
        if !images || !self.workspace.compact {
            bar = bar.push(
                text(self.workspace.page.title())
                    .font(MEDIUM)
                    .color(INK)
                    .size(15),
            );
        }
        bar = bar.push(space::horizontal());
        if self.infra.is_some() {
            bar = bar.push(self.infra_controls());
        }
        if has_list {
            bar = bar.push(tool(
                Glyph::Refresh,
                "刷新列表",
                (self.management.is_some() && self.profiles.can_reload())
                    .then_some(profile_action(Action::Reload)),
            ));
            if self.current().is_some() {
                bar = bar.push(tool(
                    Glyph::More,
                    "浏览器资料与退役",
                    Some(Message::Info(true)),
                ));
            }
        }
        bar.into()
    }
}
