use super::{Call, ClientError, Destination, Phase, Profile, Profiles, Request};

const FAILED: &str = "未能打开站点，请检查浏览器安装、资料目录和代理设置。";
const UNSURE: &str = "暂时无法确认浏览器状态，请先手动关闭对应的浏览器窗口，再刷新列表。";

pub(super) struct Flight {
    serial: u64,
    checking: bool,
    closing: bool,
}

impl Profiles {
    pub fn poll_seconds(&self) -> Option<u64> {
        if self.form.is_some() {
            return None;
        }
        if self
            .items
            .iter()
            .any(|p| matches!(p.phase, Phase::Starting | Phase::Stopping))
        {
            return Some(1);
        }
        self.items
            .iter()
            .any(|p| matches!(p.phase, Phase::Running | Phase::Uncertain))
            .then_some(4)
    }

    pub fn in_flight(&self, id: &str) -> bool {
        self.browsers.contains_key(id)
    }

    pub fn can_open(&self, p: &Profile) -> bool {
        !self.in_flight(&p.profile_id)
            && self.list_error.is_none()
            && match p.phase {
                Phase::Stopped => self.known(&p.proxy),
                Phase::Running => p.session_id.is_some(),
                _ => false,
            }
    }

    pub fn can_close(&self, p: &Profile) -> bool {
        !self.in_flight(&p.profile_id)
            && p.session_id.is_some()
            && matches!(p.phase, Phase::Starting | Phase::Running | Phase::Uncertain)
    }

    pub fn browser_error(&self, p: &Profile) -> Option<&'static str> {
        use profile_client::ProxyFailure;
        if let Some(reason) = p.proxy_failure
            && !self.in_flight(&p.profile_id)
            && self.known(&p.proxy)
        {
            return Some(match reason {
                ProxyFailure::Timeout => "等待代理连接超时。请检查节点连通性，或选择其他节点再试。",
                ProxyFailure::TunnelClosed => {
                    "本机代理已响应，但隧道在出口核对完成前断开。请重试，或在「网络代理」更换节点。"
                }
                ProxyFailure::Unavailable => {
                    "代理节点或本机 Mihomo 不可用。请刷新节点并检查 Clash 设置。"
                }
                ProxyFailure::Mismatch => {
                    "实际代理出口与所选节点不一致。已阻止启动，请检查代理设置。"
                }
                ProxyFailure::Controller => "无法读取 Mihomo 连接列表。请检查本机控制器和 curl。",
            });
        }
        if p.phase == Phase::Uncertain {
            Some(UNSURE)
        } else {
            self.browser_errors.get(&p.profile_id).copied()
        }
    }

    pub(super) fn observe_phases(&mut self, items: &[Profile]) {
        for item in items {
            let Some(old) = self.find(&item.profile_id) else {
                continue;
            };
            if old.phase == Phase::Starting && item.phase == Phase::Stopped {
                self.browser_errors.insert(item.profile_id.clone(), FAILED);
            } else if old.phase != item.phase {
                self.browser_errors.remove(&item.profile_id);
            }
        }
    }

    pub(super) fn browser(
        &mut self,
        id: String,
        revision: i64,
        site: Option<Destination>,
    ) -> Option<Request> {
        let p = self.find(&id)?;
        if self.form.is_some()
            || p.revision != revision
            || (matches!(site, Some(Destination::Douyin | Destination::Xiaohongshu))
                && !p.extensions.cookie_bridge)
            || (site == Some(Destination::Extensions)
                && (!(p.extensions.side_panel || p.extensions.cookie_bridge)
                    || (p.phase == Phase::Stopped && p.proxy != profile_client::Proxy::Direct)))
            || (site.is_some() && !self.can_open(p))
            || (site.is_none() && !self.can_close(p))
        {
            return None;
        }
        // This also invalidates a background list started before the click.
        let request = self.begin(Call::Browser(p.clone(), site));
        self.notice = None;
        self.browser_errors.remove(&id);
        self.browsers.insert(
            id,
            Flight {
                serial: request.serial,
                checking: false,
                closing: site.is_none(),
            },
        );
        Some(request)
    }

    pub(super) fn outcome(
        &mut self,
        id: String,
        serial: u64,
        result: Result<Profile, ClientError>,
    ) -> Option<Request> {
        if self.browsers.get(&id)?.serial != serial {
            return None;
        }
        let flight = self.browsers.remove(&id)?;
        match result {
            Ok(item) => {
                let old = self.items.iter_mut().find(|p| p.profile_id == id)?;
                if item.profile_id != id || item.revision < old.revision {
                    self.browser_errors
                        .insert(id, "配置版本已过期，请刷新列表。");
                    return None;
                }
                if item.phase == Phase::Retired {
                    self.items.retain(|p| p.profile_id != id);
                    return None;
                }
                if !flight.closing && item.phase == Phase::Stopped {
                    self.browser_errors.insert(id, FAILED);
                } else if flight.checking && item.revision == old.revision {
                    self.browser_errors
                        .insert(id, "请求结果未确认，请先检查浏览器窗口。");
                } else if !flight.closing && !flight.checking && item.phase == Phase::Running {
                    self.notice = Some("已请求打开站点，请在对应的浏览器窗口中完成登录。");
                }
                *old = item;
            }
            Err(ClientError::Timeout | ClientError::Conflict | ClientError::Unavailable)
                if !flight.checking =>
            {
                // A different profile may have an in-flight form write. Don't
                // invalidate its serial or replace its pending operation.
                let request = self.begin(Call::Check(id.clone()));
                let next = request.serial;
                self.browsers.insert(
                    id.clone(),
                    Flight {
                        serial: next,
                        checking: true,
                        ..flight
                    },
                );
                return Some(request);
            }
            Err(_) => {
                let error = if flight.checking {
                    "状态核对失败，请刷新列表并检查浏览器窗口。"
                } else if flight.closing {
                    "未能关闭浏览器，请手动关闭对应的浏览器窗口并刷新。"
                } else {
                    FAILED
                };
                self.browser_errors.insert(id, error);
            }
        }
        None
    }
}
