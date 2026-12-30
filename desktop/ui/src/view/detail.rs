use super::*;
use iced::widget::column;

fn title(s: &'static str) -> Ui<'static> {
    text(s).font(BOLD).color(INK).size(16).into()
}
fn note(s: impl Into<String>, tone: Color) -> Ui<'static> {
    text(s.into()).size(13).color(tone).into()
}
fn section<'a>(content: Ui<'a>) -> Ui<'a> {
    container(content).width(Fill).padding(1).style(card).into()
}
fn setting(icon: Glyph, name: &'static str, value: String, action: Option<Message>) -> Ui<'static> {
    let mut line = row![
        glyph(icon, 19, color!(0x616963)),
        text(name).size(14).color(INK),
        space::horizontal(),
        text(value).size(13).color(MUTED)
    ]
    .align_y(Center)
    .spacing(12);
    if action.is_some() {
        line = line.push(glyph(Glyph::Next, 15, MUTED));
    }
    button(line)
        .width(Fill)
        .padding([16, 18])
        .style(soft(WHITE, 11.))
        .on_press_maybe(action)
        .into()
}
fn launch_button(site: Destination, primary: bool, enabled: bool, msg: Message) -> Ui<'static> {
    let label = format!("打开 {}", shortcuts::label(site));
    let tone = if enabled {
        if primary { WHITE } else { INK }
    } else {
        color!(0x9aa39e)
    };
    let label = row![
        text(label).size(14).font(MEDIUM),
        glyph(Glyph::External, 16, tone)
    ]
    .align_y(Center)
    .spacing(6);
    styled_button(
        container(label).center_x(110).into(),
        enabled.then_some(msg),
        if primary { GREEN } else { INK },
        primary,
    )
}

impl App {
    pub(super) fn body(&self) -> Ui<'_> {
        let profiles = &self.profiles;
        if self.workspace.page == Page::Help {
            return self.guide();
        }
        if self.workspace.page == Page::Service {
            return self.service();
        }
        if self.management.is_none() {
            return self.empty(
                "配置管理不可用",
                "请检查本机数据目录，修复后重新启动应用。",
                None,
            );
        }
        if !profiles.loaded {
            if let Some(error) = &profiles.list_error {
                return self.empty(
                    "无法读取浏览器",
                    error_text(error),
                    Some(("重新加载", profile_action(Action::Reload))),
                );
            }
            return self.empty("正在载入浏览器…", "", None);
        }
        if self.workspace.page == Page::Network && self.current().is_none() {
            return self.scroll(self.network(None));
        }
        if profiles.items.is_empty() {
            return self.empty(
                "添加第一个浏览器",
                "每个浏览器都有独立的登录资料，可同时登录豆包和 Muse。",
                Some(("新建浏览器", profile_action(Action::New))),
            );
        }
        let Some(p) = self.current() else {
            return self.empty(
                "没有匹配的浏览器",
                "试试其他名称，或查看全部浏览器。",
                Some(("显示全部", Message::ResetSearch)),
            );
        };
        let id = &p.profile_id;
        let (state, tone) = profiles.phase(p);
        let stopped = p.phase == Phase::Stopped && !profiles.in_flight(id);
        let compact = self.workspace.compact && !self.workspace.collapsed;
        let label = cut(
            &p.display_name,
            if compact {
                12
            } else if self.workspace.compact {
                20
            } else {
                27
            },
        );
        let state_tag = container(
            row![
                dot(if p.phase == Phase::Stopped {
                    color!(0xa3aba7)
                } else {
                    tone
                }),
                text(state).size(12).color(tone)
            ]
            .spacing(6)
            .align_y(Center),
        )
        .padding([4, 9])
        .style(move |_| {
            panel(
                if p.phase == Phase::Running {
                    MINT
                } else {
                    SUBTLE
                },
                20.,
            )
        });
        let mut name = row![
            text(label)
                .size(if compact { 19 } else { 23 })
                .color(INK)
                .font(BOLD),
            state_tag
        ]
        .spacing(10)
        .align_y(Center);
        if stopped {
            name = name.push(tool(
                Glyph::Edit,
                "编辑浏览器",
                Some(profile_action(Action::Edit(id.clone()))),
            ));
        }
        let engine = match p.engine {
            profile_client::BrowserEngine::Chrome => "系统 Chrome",
            profile_client::BrowserEngine::Chromium => "受管 Chromium",
            profile_client::BrowserEngine::Unknown => "独立浏览器窗口",
        };
        let summary = if compact {
            engine.to_owned()
        } else {
            format!("{engine} · 登录资料保存在本机")
        };
        let info = column![name, note(summary, MUTED)].spacing(6).width(Fill);
        let mut header = row![portrait(id, if compact { 46 } else { 60 }), info]
            .align_y(Center)
            .spacing(if compact { 12 } else { 18 });
        if profiles.can_close(p) {
            let stop = profile_action(Action::Browser(id.clone(), p.revision, None));
            header = header.push(if compact {
                tool(Glyph::Power, "关闭浏览器", Some(stop))
            } else {
                styled_button(
                    row![glyph(Glyph::Power, 16, INK), text("关闭浏览器").size(14)]
                        .spacing(7)
                        .align_y(Center)
                        .into(),
                    Some(stop),
                    INK,
                    false,
                )
            });
        }
        let mut all = column![header].width(Fill);
        if self.workspace.page == Page::Browser && extensions::incompatible(p.engine, p.extensions)
        {
            all = all
                .push(Space::new().height(15))
                .push(extensions::chrome_notice(p));
        }
        if let Some(err) = &profiles.list_error {
            all = all.push(Space::new().height(14)).push(note(
                format!("刷新失败，仍显示上次的列表。{}", error_text(err)),
                RED,
            ));
        } else if let Some(reason) = profiles.browser_error(p) {
            all = all.push(Space::new().height(14)).push(note(reason, RED));
        } else if !profiles.known(&p.proxy) && profiles.node_status == NodeStatus::Refreshing {
            all = all
                .push(Space::new().height(14))
                .push(note("正在读取代理节点…", MUTED));
        } else if !profiles.known(&p.proxy) {
            let warning = if p.phase == Phase::Running {
                "原节点已不在列表中。本次运行保持原出口，下次启动前请检查代理。"
            } else {
                "原节点已不在列表中。请刷新节点或重新选择代理后再启动。"
            };
            all = all.push(Space::new().height(14)).push(note(warning, RED));
        }
        all = all.push(Space::new().height(if compact { 20 } else { 32 }));
        let extra = match self.workspace.page {
            Page::Images => self.images_page(p),
            Page::Accounts => self.accounts_page(p),
            Page::Network => self.network(Some(p)),
            _ => self.overview(p),
        };
        all = all.push(extra);
        if let Some(notice) = profiles.notice {
            all = all.push(Space::new().height(16)).push(note(notice, ACCENT));
        }
        self.scroll(all.into())
    }

    fn scroll<'a>(&self, content: Ui<'a>) -> Ui<'a> {
        let inset = if self.workspace.compact { 18 } else { 36 };
        let body = container(content)
            .max_width(880)
            .width(Fill)
            .padding([inset, inset]);
        scrollable(container(body).center_x(Fill))
            .height(Fill)
            .width(Fill)
            .into()
    }

    fn empty(
        &self,
        headline: &'static str,
        detail: &'static str,
        action: Option<(&'static str, Message)>,
    ) -> Ui<'static> {
        let art = iced::widget::svg(iced::widget::svg::Handle::from_memory(
            include_bytes!("../../assets/welcome.svg").as_slice(),
        ))
        .width(166)
        .height(119);
        let mut boxy = column![
            art,
            Space::new().height(4),
            text(headline).font(BOLD).size(21).color(INK),
            text(detail).size(14).align_x(Center).color(MUTED)
        ]
        .align_x(Center)
        .spacing(12);
        if let Some((label, action)) = action {
            boxy = boxy.push(Space::new().height(6)).push(styled_button(
                row![
                    glyph(
                        if label == "新建浏览器" {
                            Glyph::Plus
                        } else {
                            Glyph::Arrow
                        },
                        17,
                        WHITE
                    ),
                    text(label).size(14)
                ]
                .spacing(7)
                .align_y(Center)
                .into(),
                Some(action),
                GREEN,
                true,
            ));
        }
        container(boxy).padding(24).center(Fill).into()
    }

    fn sites(&self, p: &Profile, home: bool) -> Ui<'static> {
        let available = self.profiles.can_open(p);
        let sites = if home {
            shortcuts::visible(p)
        } else {
            vec![
                Destination::Account(Site::Doubao),
                Destination::Account(Site::Muse),
            ]
        };
        let mut content = column![].width(Fill);
        if sites.is_empty() {
            let hint = if p.phase == Phase::Stopped {
                "还没有快捷入口，点「管理网站」选择要显示的网站。"
            } else {
                "当前浏览器未启用任何网站。"
            };
            content = content.push(container(note(hint, MUTED)).padding([22, 20]));
        }
        for (index, site) in sites.into_iter().enumerate() {
            let binding = match site {
                Destination::Account(account) => self
                    .profiles
                    .accounts
                    .as_ref()
                    .and_then(|a| a.lists.get(&p.profile_id))
                    .map(|l| l.status(p, account)),
                _ => None,
            };
            let host = match site {
                Destination::Account(Site::Muse) if !p.extensions.side_panel => {
                    "muse.ai · 启用侧边栏可用多图视频"
                }
                Destination::Account(Site::Muse)
                    if p.phase == Phase::Running
                        && !matches!(
                            p.extension_state,
                            profile_client::ExtensionState::Ready
                                | profile_client::ExtensionState::SidePanelOnly
                        ) =>
                {
                    "muse.ai · 请检查侧边栏"
                }
                _ => shortcuts::host(site),
            };
            let msg = profile_action(Action::Browser(
                p.profile_id.clone(),
                p.revision,
                Some(site),
            ));
            let mut identity = row![text(shortcuts::label(site)).font(BOLD).color(INK).size(16)]
                .align_y(Center)
                .spacing(9);
            if let Some(status) = binding {
                let accent = match status {
                    "上次匹配" => GREEN,
                    "身份不符" | "读取失败" => RED,
                    _ => MUTED,
                };
                identity = identity.push(text(status).color(accent).size(12));
            }
            let detail = column![identity, text(host).color(MUTED).size(13)]
                .spacing(4)
                .width(Fill);
            if index > 0 {
                content = content.push(line());
            }
            let favicon = container(shortcuts::icon(site, 36)).center(42);
            content = content.push(
                row![
                    favicon,
                    detail,
                    launch_button(site, index == 0, available, msg)
                ]
                .spacing(15)
                .align_y(Center)
                .padding(if self.workspace.compact {
                    [14, 12]
                } else {
                    [17, 20]
                }),
            );
        }
        section(content.into())
    }

    fn overview(&self, p: &Profile) -> Ui<'static> {
        let count = self
            .profiles
            .accounts
            .as_ref()
            .and_then(|a| a.lists.get(&p.profile_id))
            .map(|list| {
                if list.failed {
                    return "读取失败".to_owned();
                }
                if list.busy() {
                    return "更新中".to_owned();
                }
                let n = [Site::Doubao, Site::Muse]
                    .iter()
                    .filter(|site| list.find(**site).is_some())
                    .count();
                if n == 0 {
                    "未绑定".into()
                } else {
                    format!("已绑定 {n} 个站点")
                }
            })
            .unwrap_or_else(|| "暂无数据".into());
        let options = section(
            column![
                setting(
                    Glyph::Globe,
                    "网络代理",
                    cut(&self.profiles.output(&p.proxy), 24),
                    Some(Message::Navigate(Page::Network))
                ),
                line(),
                setting(
                    Glyph::Users,
                    "站点账号",
                    count,
                    Some(Message::Navigate(Page::Accounts))
                ),
                line(),
                setting(
                    Glyph::Picture,
                    "ChatGPT 生图",
                    "本机创作与接单".into(),
                    Some(Message::Navigate(Page::Images))
                ),
                line(),
                self.extension_settings(p)
            ]
            .into(),
        );
        column![
            row![
                title("快捷访问"),
                space::horizontal(),
                if p.phase == Phase::Stopped {
                    control(
                        "管理网站",
                        (!self.profiles.in_flight(&p.profile_id))
                            .then(|| profile_action(Action::ManageSites(p.profile_id.clone()))),
                        ACCENT,
                        false,
                    )
                } else {
                    note("关闭浏览器后可管理网站", MUTED)
                }
            ]
            .align_y(Center),
            self.sites(p, true),
            Space::new().height(6),
            title("浏览器设置"),
            options
        ]
        .spacing(14)
        .into()
    }

    fn accounts_page(&self, p: &Profile) -> Ui<'static> {
        let can = self.accounts.is_some() && !self.profiles.in_flight(&p.profile_id);
        let open = accounts_action(AccountAction::Show(p.profile_id.clone()));
        let heading = row![
            title("登录与核验"),
            space::horizontal(),
            control("管理绑定", can.then_some(open), ACCENT, false)
        ]
        .align_y(Center);
        let guide = if self.accounts.is_none() {
            "当前无法核验，可直接在浏览器中登录。"
        } else {
            "先打开站点并在浏览器中登录，再点「管理绑定」核验账号。手动使用无需绑定。"
        };
        column![heading, self.sites(p, false), note(guide, MUTED)]
            .spacing(15)
            .into()
    }

    fn subscription_settings(&self) -> Ui<'static> {
        use profile_client::SubscriptionAction as Op;
        let info = self.profiles.subscription;
        let waiting = self.profiles.node_status == NodeStatus::Refreshing;
        let selected = match info.interval_minutes {
            60 => "每小时",
            360 => "每 6 小时",
            1440 => "每天",
            _ => "关闭",
        };
        let cadence: Ui<'static> = if waiting {
            note(selected, MUTED)
        } else {
            pick_list(
                ["关闭", "每小时", "每 6 小时", "每天"],
                Some(selected),
                |choice| {
                    profile_action(Action::Subscription(match choice {
                        "每小时" => Op::Hourly,
                        "每 6 小时" => Op::SixHours,
                        "每天" => Op::Daily,
                        _ => Op::Disable,
                    }))
                },
            )
            .text_size(13)
            .padding([7, 10])
            .width(113)
            .style(|_, status| pick_list::Style {
                background: WHITE.into(),
                border: field_border(!matches!(status, pick_list::Status::Active)),
                text_color: INK,
                handle_color: MUTED,
                placeholder_color: MUTED,
            })
            .menu_style(|_| iced::widget::overlay::menu::Style {
                background: WHITE.into(),
                border: field_border(false),
                text_color: INK,
                selected_text_color: ACCENT,
                selected_background: MINT.into(),
                shadow: Default::default(),
            })
            .into()
        };
        let mut heading = row![
            text("订阅自动更新").size(14).color(INK).font(MEDIUM),
            space::horizontal(),
            cadence,
        ]
        .align_y(Center)
        .spacing(10);
        if info.interval_minutes != 0 {
            heading = heading.push(control(
                "立即更新",
                (!waiting).then_some(profile_action(Action::Subscription(Op::Now))),
                ACCENT,
                false,
            ));
        }
        let (status, tone) = if waiting {
            ("正在检查当前订阅…".into(), MUTED)
        } else if info.interval_minutes == 0 {
            (
                "从 Clash Verge 当前订阅获取节点，仅用于工作台。".into(),
                MUTED,
            )
        } else if info.subscription_failed {
            let fallback = if info.updated_at > 0 {
                "保留上次结果"
            } else {
                "使用本地列表"
            };
            (format!("订阅更新失败，{fallback}。5 分钟后重试。"), RED)
        } else {
            let age = super::accounts::observed_at((info.updated_at as i64).saturating_mul(1000));
            (format!("上次更新 · {age}，仅用于工作台。"), MUTED)
        };
        section(
            container(column![heading, note(status, tone)].spacing(7))
                .padding([11, 15])
                .into(),
        )
    }

    fn network(&self, profile: Option<&Profile>) -> Ui<'static> {
        let editable = profile
            .filter(|p| p.phase == Phase::Stopped && !self.profiles.in_flight(&p.profile_id));
        let heading = row![
            title("代理设置"),
            space::horizontal(),
            control(
                "更改代理",
                editable.map(|p| profile_action(Action::Edit(p.profile_id.clone()))),
                ACCENT,
                false
            )
        ]
        .align_y(Center);
        let hint = if profile.is_none() {
            "每分钟检查节点列表。选择浏览器后可设置代理。"
        } else if editable.is_none() {
            "每分钟刷新一次，不影响当前运行。关闭浏览器后可更改代理。"
        } else if self.profiles.nodes.is_empty() {
            "每分钟检查节点列表。请检查 Clash Verge 或本机节点配置。"
        } else {
            "每分钟检查节点列表。选择节点并保存后，下次启动生效。"
        };
        let mut page = column![
            heading,
            self.profiles.node_refresh().map(profile_action),
            note(hint, MUTED),
        ]
        .spacing(13);
        if self.profiles.subscription.available {
            page = page.push(self.subscription_settings());
        }
        let query = self.workspace.node_query.trim().to_lowercase();
        if self.profiles.nodes.len() > 8 || !self.workspace.node_query.is_empty() {
            let search = text_input("搜索 Clash 节点", &self.workspace.node_query)
                .on_input(Message::SearchNodes)
                .padding([8, 11])
                .size(14)
                .style(|_, status| text_input::Style {
                    background: WHITE.into(),
                    border: field_border(matches!(status, text_input::Status::Focused { .. })),
                    icon: MUTED,
                    placeholder: MUTED,
                    value: INK,
                    selection: MINT,
                });
            page = page.push(search);
        }
        let choice = |proxy: Proxy, value: &str| {
            let current = profile.is_some_and(|p| p.proxy == proxy);
            let action = editable
                .filter(|_| !current)
                .map(|p| Message::ChooseProxy(p.profile_id.clone(), proxy));
            let tone = if current { ACCENT } else { MUTED };
            let mut content = row![
                glyph(if current { Glyph::Check } else { Glyph::Globe }, 18, tone),
                text(value.to_owned())
                    .width(Fill)
                    .size(14)
                    .color(if current { ACCENT } else { INK }),
            ]
            .spacing(12)
            .align_y(Center);
            if current {
                content = content.push(text("当前选择").size(12).color(ACCENT));
            } else if action.is_some() {
                content = content.push(glyph(Glyph::Next, 15, MUTED));
            }
            button(content)
                .width(Fill)
                .padding([13, 16])
                .style(soft(if current { MINT } else { WHITE }, 10.))
                .on_press_maybe(action)
        };
        let mut nodes = column![];
        if query.is_empty() {
            nodes = nodes.push(choice(Proxy::Direct, "直连"));
        }
        let mut found = false;
        for (key, name) in &self.profiles.nodes {
            if !query.is_empty() && !name.to_lowercase().contains(&query) {
                continue;
            }
            if found || query.is_empty() {
                nodes = nodes.push(line());
            }
            found = true;
            nodes = nodes.push(choice(Proxy::Clash(key.clone()), name));
        }
        if !found && !query.is_empty() {
            return page
                .push(note("没有匹配的节点，请尝试其他名称。", MUTED))
                .into();
        }
        page.push(section(nodes.into())).into()
    }

    pub(super) fn info(&self, p: &Profile) -> Ui<'static> {
        let can = p.phase == Phase::Stopped && !self.profiles.in_flight(&p.profile_id);
        let copy = if self.workspace.copied {
            "已复制"
        } else {
            "复制标识"
        };
        let mut body = column![
            row![
                title("浏览器资料"),
                space::horizontal(),
                tool(Glyph::Close, "关闭", Some(Message::Info(false)))
            ]
            .align_y(Center),
            text(p.display_name.clone()).font(BOLD).size(19).color(INK),
            line(),
            note(format!("浏览器 ID  ·  版本 {}", p.revision), MUTED),
            row![
                text(p.profile_id.clone()).size(14).color(INK).width(Fill),
                tool(
                    if self.workspace.copied {
                        Glyph::Check
                    } else {
                        Glyph::Copy
                    },
                    copy,
                    Some(Message::CopyId)
                )
            ]
            .align_y(Center),
            note(
                format!("网络代理    {}", self.profiles.output(&p.proxy)),
                INK
            ),
            note(
                format!("扩展设置    {}", extensions::selection(p.extensions)),
                INK
            ),
            line(),
        ]
        .spacing(13)
        .padding(23);
        if !can {
            body = body.push(note("请先关闭浏览器，再退役。", MUTED));
        }
        let retire = styled_button(
            row![
                glyph(Glyph::Trash, 15, if can { RED } else { MUTED }),
                text("退役浏览器").size(14)
            ]
            .spacing(6)
            .align_y(Center)
            .into(),
            can.then(|| profile_action(Action::Retire(p.profile_id.clone()))),
            RED,
            false,
        );
        let done = control("完成", Some(Message::Info(false)), ACCENT, true);
        container(scrollable(body.push(row![
            retire,
            space::horizontal(),
            done
        ])))
        .width(450)
        .style(card)
        .into()
    }

    fn guide(&self) -> Ui<'static> {
        let block = |i, label, hint| {
            row![
                container(glyph(i, 20, ACCENT))
                    .center(38)
                    .style(|_| panel(MINT, 11.)),
                column![title(label), note(hint, MUTED)]
                    .spacing(7)
                    .width(Fill)
            ]
            .spacing(14)
        };
        self.scroll(column![
            block(Glyph::Browser,"创建独立浏览器","新建浏览器并命名。同一个网站的不同账号分别使用不同的浏览器。按 Ctrl + F 查找名称。"),
            block(Glyph::Globe,"管理快捷访问","关闭浏览器后点「管理网站」，选择首页显示的网站。启用 CookieBridge 可选更多站点。隐藏入口会保留已有登录和账号绑定。"),
            block(Glyph::Users,"选择首页网站","关闭浏览器，在「快捷访问」点「管理网站」。每个浏览器可单独选择入口。隐藏网站会保留登录和绑定。"),
            block(Glyph::Panel,"多图生成视频","在受管 Chromium 打开 Muse 空白对话，点击 Media Desktop 扩展，选择「Muse 视频」。按顺序添加多张参考图并描述动作，点「上传并填入 Muse」。核对附件和用量后在网页发送。"),
            block(Glyph::Shield,"核对账号","在「站点账号」中识别并确认绑定。无法确认身份时仍可手动使用。解除绑定不会退出网站。"),
            block(Glyph::Extensions,"使用扩展","关闭浏览器后，在「浏览器设置」中点「扩展」，可分别启用侧边栏和 CookieBridge。打开站点后，点浏览器工具栏的 Media Desktop 图标。若工具栏没有图标，请在扩展菜单中查找。"),
            block(Glyph::Extensions,"CookieBridge","点「新建扩展浏览器」，创建后点「查看扩展」。如已配置 Infra，请先登录，再在拼图菜单中打开 CookieBridge，并核对配对码。确认后该浏览器可自动重连。"),
            block(Glyph::Panel,"扩展未加载","系统 Chrome 无法自动加载扩展。请先安装受管 Chromium，再点「按此设置新建」。也可指定 MEDIA_DESKTOP_CHROMIUM 后重启工作台。新浏览器需要重新登录网站。"),
            block(Glyph::Power,"关闭与退役","关闭浏览器将关闭它的所有标签页。退役前请先解除绑定。退役后会保留磁盘资料，该配置无法再次启用。"),
            control("返回浏览器",Some(Message::Navigate(Page::Browser)),ACCENT,true)
        ].spacing(28).into())
    }

    fn service(&self) -> Ui<'static> {
        let (state, version, latency) = match &self.status {
            Status::Checking => ("正在检测", "—".into(), "—".into()),
            Status::Failed => ("连接失败", "—".into(), "—".into()),
            Status::Ready(r) => (
                "已连接",
                format!("v{}", r.version),
                format!("{:.2} ms", r.elapsed.as_secs_f64() * 1000.),
            ),
        };
        self.scroll(
            column![
                row![
                    logo(45),
                    title("Media Desktop"),
                    space::horizontal(),
                    control(
                        "重新检测",
                        (!matches!(self.status, Status::Checking)).then_some(Message::Refresh),
                        ACCENT,
                        false
                    )
                ]
                .align_y(Center)
                .spacing(14),
                section(
                    column![
                        setting(Glyph::Server, "本机服务", state.into(), None),
                        line(),
                        setting(Glyph::Monitor, "服务版本", version, None),
                        line(),
                        setting(Glyph::Globe, "响应时间", latency, None)
                    ]
                    .into()
                ),
                note(
                    "此处只检测桌面应用和本机服务的连接。网站登录状态请在站点账号中核验。",
                    MUTED
                )
            ]
            .spacing(22)
            .into(),
        )
    }
}
