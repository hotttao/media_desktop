//! Serialise platform decisions separately from the per-profile browser gates.
//! The UI sees snapshots, and a browser owns a launch only until its bundle drops.
use infra_view::{Action, Connection, Link, Port, Snapshot};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub struct Session {
    pub token: String,
    pub user: String,
    pub name: String,
    pub expires: Instant,
}

#[derive(Debug, PartialEq)]
pub enum Failure {
    Unauthorized,
    Offline,
    Rejected,
}

pub trait Identity: Send + 'static {
    fn login(&self, cancel: &AtomicBool) -> Result<Session, Failure>;
    fn logout(&self, token: &str) -> Result<(), Failure>;
    fn launch(&self, token: &str, id: &str, name: &str, run: &str) -> Result<String, Failure>;
    fn status(&self, token: &str, launch: &str) -> Result<Link, Failure>;
    fn approve(&self, token: &str, launch: &str, request: &str, code: &str) -> Result<(), Failure>;
    fn close(&self, token: &str, launch: &str, unbind: bool) -> Result<(), Failure>;
}

enum Command {
    User(Action),
    Open {
        id: String,
        name: String,
        run: String,
        owner: String,
        reply: mpsc::Sender<Option<String>>,
    },
    Release(String),
    Shutdown,
}

#[derive(Default)]
struct View {
    snapshot: Snapshot,
    owner: Option<String>,
}

#[derive(Clone)]
pub struct Controller {
    tx: mpsc::Sender<Command>,
    view: Arc<Mutex<View>>,
    cancel: Arc<AtomicBool>,
}

impl Port for Controller {
    fn snapshot(&self) -> Snapshot {
        self.view
            .lock()
            .map(|v| v.snapshot.clone())
            .unwrap_or_default()
    }
    fn dispatch(&self, action: Action) {
        if matches!(action, Action::Cancel) {
            self.cancel.store(true, Ordering::Release);
        } else {
            if matches!(action, Action::Login) {
                self.cancel.store(false, Ordering::Release);
            }
            let _ = self.tx.send(Command::User(action));
        }
    }
}

pub struct Launch {
    pub id: String,
    tx: mpsc::Sender<Command>,
}

impl Drop for Launch {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Release(self.id.clone()));
    }
}

impl Controller {
    pub fn start(origin: String, api: impl Identity) -> std::io::Result<(Self, JoinHandle<()>)> {
        let (tx, rx) = mpsc::channel();
        let mut worker = Worker::new(origin, api);
        let client = Self {
            tx,
            view: worker.view.clone(),
            cancel: worker.cancel.clone(),
        };
        worker.publish();
        let handle = thread::Builder::new()
            .name("infra-session".into())
            .spawn(move || worker.run(rx))?;
        Ok((client, handle))
    }

    pub fn shutdown(&self) {
        self.cancel.store(true, Ordering::Release);
        let _ = self.tx.send(Command::Shutdown);
    }

    pub fn owner(&self) -> Option<String> {
        self.view.lock().ok()?.owner.clone()
    }

    pub fn register(&self, id: &str, name: &str, run: &str, owner: &str) -> Option<Launch> {
        let (reply, rx) = mpsc::channel();
        self.tx
            .send(Command::Open {
                id: id.into(),
                name: name.into(),
                run: run.into(),
                owner: owner.into(),
                reply,
            })
            .ok()?;
        let id = rx.recv_timeout(Duration::from_secs(8)).ok()??;
        Some(Launch {
            id,
            tx: self.tx.clone(),
        })
    }
}

struct Worker<A> {
    api: A,
    cancel: Arc<AtomicBool>,
    view: Arc<Mutex<View>>,
    snapshot: Snapshot,
    session: Option<Session>,
    polls: HashMap<String, Instant>,
    revoking: Option<(Session, Instant)>,
}

impl<A: Identity> Worker<A> {
    fn new(origin: String, api: A) -> Self {
        Self {
            api,
            view: Default::default(),
            cancel: Default::default(),
            snapshot: Snapshot {
                origin,
                ..Default::default()
            },
            session: None,
            polls: Default::default(),
            revoking: None,
        }
    }

    fn publish(&self) {
        if let Ok(mut view) = self.view.lock() {
            view.snapshot = self.snapshot.clone();
            view.owner = self.session.as_ref().map(|s| s.user.clone());
        }
    }

    fn run(&mut self, rx: mpsc::Receiver<Command>) {
        loop {
            let cmd = rx.recv_timeout(Duration::from_millis(200));
            if self
                .session
                .as_ref()
                .is_some_and(|s| s.expires <= Instant::now())
            {
                self.expire();
            }
            match cmd {
                Ok(Command::User(action)) => self.action(action),
                Ok(Command::Open {
                    id,
                    name,
                    run,
                    owner,
                    reply,
                }) => {
                    let launch = self.open(&id, &name, &run, &owner);
                    if let Err(mpsc::SendError(Some(launch))) = reply.send(launch) {
                        self.release(&launch);
                    }
                }
                Ok(Command::Release(launch)) => self.release(&launch),
                Ok(Command::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => self.tick(),
            }
            self.publish();
        }
        if let Some(s) = self
            .session
            .take()
            .or_else(|| self.revoking.take().map(|r| r.0))
        {
            let _ = self.api.logout(&s.token);
        }
    }

    fn expire(&mut self) {
        self.session = None;
        self.snapshot.connections.clear();
        self.snapshot.username = None;
        self.polls.clear();
        self.snapshot.notice = Some("登录已失效，请重新登录并重启浏览器。");
    }

    fn revoke(&mut self, session: Session) {
        if session.expires > Instant::now()
            && matches!(
                self.api.logout(&session.token),
                Err(Failure::Offline | Failure::Rejected)
            )
        {
            self.snapshot.revoking = true;
            self.revoking = Some((session, Instant::now() + Duration::from_secs(10)));
            self.snapshot.notice = Some("本机已退出，正在重试平台撤销。请关闭网站窗口。");
        } else {
            self.snapshot.revoking = false;
            self.snapshot.notice = Some("已退出 Infra，网站可能仍已登录，请关闭浏览器窗口。");
        }
    }

    fn action(&mut self, action: Action) {
        match action {
            Action::Login if self.session.is_none() && self.revoking.is_none() => {
                self.snapshot.authorizing = true;
                self.snapshot.notice = None;
                if self.cancel.load(Ordering::Acquire) {
                    self.snapshot.authorizing = false;
                    return;
                }
                self.publish();
                let result = self.api.login(&self.cancel);
                self.snapshot.authorizing = false;
                if self.cancel.load(Ordering::Acquire) {
                    if let Ok(s) = result {
                        self.revoke(s);
                    }
                } else if let Ok(session) = result {
                    self.snapshot.username = Some(session.name.clone());
                    self.session = Some(session);
                } else {
                    self.snapshot.notice = Some("授权未完成或已超时，请检查平台连接并重新登录。");
                }
            }
            Action::Logout => {
                if let Some(session) = self.session.take() {
                    self.expire();
                    self.snapshot.revoking = true;
                    self.snapshot.notice = Some("正在撤销平台连接…");
                    self.publish();
                    self.revoke(session);
                }
            }
            Action::Approve(id, c) => self.decide(&id, c, true, false),
            Action::Reject(id, c) => self.decide(&id, c, false, false),
            Action::Unbind(id, c) => self.decide(&id, c, false, true),
            _ => {}
        }
    }

    fn decide(&mut self, id: &str, c: Connection, approve: bool, unbind: bool) {
        let Some(session) = self.session.as_ref() else {
            return;
        };
        if self.snapshot.connections.get(id) != Some(&c) {
            return;
        }
        let result = match &c.link {
            Link::Pending { request, code } if approve => {
                self.api.approve(&session.token, &c.launch, request, code)
            }
            Link::Pending { .. } if !unbind => self.api.close(&session.token, &c.launch, false),
            Link::Connected if unbind => self.api.close(&session.token, &c.launch, true),
            _ => return,
        };
        match result {
            Ok(()) if !approve => {
                self.polls.remove(id);
                self.set_link(
                    id,
                    Link::Offline(if unbind {
                        "已解除绑定。重启浏览器可重新配对。"
                    } else {
                        "已拒绝连接。重启浏览器可重新配对。"
                    }),
                );
            }
            Err(Failure::Unauthorized) => self.expire(),
            other => {
                if other.is_err() {
                    self.snapshot.notice = Some("操作未确认，请检查平台连接及当前配对状态。");
                }
                self.set_link(id, Link::Waiting);
                self.polls.insert(id.into(), Instant::now());
            }
        }
    }

    fn set_link(&mut self, id: &str, link: Link) {
        if let Some(c) = self.snapshot.connections.get_mut(id) {
            c.link = link;
        }
    }

    fn open(&mut self, id: &str, name: &str, run: &str, owner: &str) -> Option<String> {
        let session = self.session.as_ref().filter(|s| s.user == owner)?;
        self.snapshot.notice = None;
        self.polls.remove(id);
        let (launch, link) = match self.api.launch(&session.token, id, name, run) {
            Ok(launch) => {
                self.polls
                    .insert(id.into(), Instant::now() + Duration::from_secs(2));
                (launch, Link::Waiting)
            }
            Err(Failure::Unauthorized) => {
                self.expire();
                return None;
            }
            Err(Failure::Rejected) => (
                String::new(),
                Link::Offline("登记被拒绝，请检查账号或新建独立浏览器。"),
            ),
            Err(Failure::Offline) => (
                String::new(),
                Link::Offline("无法连接平台，请检查网络后重启浏览器。"),
            ),
        };
        self.snapshot.connections.insert(
            id.into(),
            Connection {
                launch: launch.clone(),
                link,
            },
        );
        (!launch.is_empty()).then_some(launch)
    }

    fn release(&mut self, launch: &str) {
        let Some((id, _)) = self
            .snapshot
            .connections
            .iter()
            .find(|(_, c)| c.launch == launch)
        else {
            return;
        };
        let id = id.clone();
        self.snapshot.connections.remove(&id);
        self.publish();
        if self.polls.remove(&id).is_some()
            && let Some(s) = &self.session
        {
            let _ = self.api.close(&s.token, launch, false);
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        if let Some((session, due)) = self.revoking.take() {
            if now >= due {
                self.revoke(session);
            } else {
                self.revoking = Some((session, due));
            }
            return;
        }
        let Some(s) = &self.session else { return };
        let Some((id, _)) = self
            .polls
            .iter()
            .filter(|(_, due)| **due <= now)
            .min_by_key(|(_, due)| **due)
        else {
            return;
        };
        let id = id.clone();
        let Some(c) = self.snapshot.connections.get(&id) else {
            return;
        };
        let link = match self.api.status(&s.token, &c.launch) {
            Ok(link) => link,
            Err(Failure::Unauthorized) => {
                self.expire();
                return;
            }
            Err(Failure::Offline) => Link::Offline("无法核实连接，正在重试…"),
            Err(Failure::Rejected) => {
                self.polls.remove(&id);
                self.set_link(&id, Link::Offline("连接已关闭或过期，请重启浏览器。"));
                return;
            }
        };
        let seconds = if link == Link::Connected { 12 } else { 2 };
        self.polls
            .insert(id.clone(), now + Duration::from_secs(seconds));
        self.set_link(&id, link);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    struct Fake {
        approved: Cell<usize>,
        closed: Cell<usize>,
        offline: Cell<bool>,
    }

    impl Identity for Fake {
        fn login(&self, _: &AtomicBool) -> Result<Session, Failure> {
            Ok(Session {
                token: "temporary".into(),
                user: "p".into(),
                name: "Alice".into(),
                expires: Instant::now() + Duration::from_secs(30),
            })
        }
        fn logout(&self, _: &str) -> Result<(), Failure> {
            if self.offline.get() {
                Err(Failure::Offline)
            } else {
                Ok(())
            }
        }
        fn launch(&self, _: &str, _: &str, _: &str, run: &str) -> Result<String, Failure> {
            Ok(run.into())
        }
        fn status(&self, _: &str, _: &str) -> Result<Link, Failure> {
            Ok(Link::Pending {
                request: "request".into(),
                code: "123456".into(),
            })
        }
        fn approve(&self, _: &str, _: &str, request: &str, code: &str) -> Result<(), Failure> {
            assert_eq!((request, code), ("request", "123456"));
            self.approved.set(self.approved.get() + 1);
            Ok(())
        }
        fn close(&self, _: &str, _: &str, _: bool) -> Result<(), Failure> {
            self.closed.set(self.closed.get() + 1);
            Ok(())
        }
    }
    fn worker() -> Worker<Fake> {
        let mut w = Worker::new(
            "https://infra.example".into(),
            Fake {
                approved: Cell::new(0),
                closed: Cell::new(0),
                offline: Cell::new(false),
            },
        );
        w.action(Action::Login);
        w
    }
    fn pending(w: &mut Worker<Fake>, run: &str) -> Connection {
        assert!(w.open("A", "Browser", run, "p").is_some());
        w.polls.insert("A".into(), Instant::now());
        w.tick();
        w.snapshot.connections["A"].clone()
    }
    #[test]
    fn approval_checks_owner_launch_and_current_request() {
        let mut w = worker();
        assert!(w.open("A", "Browser", "one", "q").is_none());
        let one = pending(&mut w, "one");
        let two = pending(&mut w, "two");
        w.release("one");
        w.action(Action::Approve("A".into(), one));
        let mut wrong = two.clone();
        wrong.link = Link::Pending {
            request: "stale".into(),
            code: "123456".into(),
        };
        w.action(Action::Approve("A".into(), wrong));
        assert_eq!(w.api.approved.get(), 0);
        w.action(Action::Approve("A".into(), two.clone()));
        w.action(Action::Approve("A".into(), two));
        assert_eq!(w.api.approved.get(), 1);
        w.release("two");
        assert!(w.snapshot.connections.is_empty());
        assert_eq!(w.api.closed.get(), 1);
    }
    #[test]
    fn rejecting_a_request_prevents_late_approval_and_duplicate_close() {
        let mut w = worker();
        let old = pending(&mut w, "one");
        w.action(Action::Reject("A".into(), old.clone()));
        w.action(Action::Approve("A".into(), old));
        w.release("one");
        assert_eq!(w.api.approved.get(), 0);
        assert_eq!(w.api.closed.get(), 1);
        assert!(w.polls.is_empty());
    }

    #[test]
    fn logout_is_local_even_when_revocation_must_retry() {
        let mut w = worker();
        let old = pending(&mut w, "one");
        w.api.offline.set(true);
        w.action(Action::Logout);
        w.action(Action::Approve("A".into(), old));
        w.action(Action::Login);
        assert!(w.session.is_none() && w.polls.is_empty() && w.snapshot.connections.is_empty());
        assert_eq!(w.api.approved.get(), 0);
        w.api.offline.set(false);
        if let Some((_, due)) = &mut w.revoking {
            *due = Instant::now();
        }
        w.tick();
        assert!(w.revoking.is_none());
        w.action(Action::Login);
        assert!(w.session.is_some());
    }
}
