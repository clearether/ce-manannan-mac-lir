//! One pair of OS reads at a time. A timeout releases the UI, not the worker slot.
use crate::{
    Bus, Event,
    setup::{self, Handler, Login, Status},
};
use gpui::{AppContext, AsyncApp, Task};
use std::{rc::Rc, time::Duration};

pub enum Update {
    Begin(u64),
    Links(u64, [Handler; 2]),
    Login(u64, Login),
    Timeout(u64),
}

#[derive(Default)]
pub struct Checks {
    request: Option<u64>,
    active: Option<u64>,
    status: Status,
    timeout: Option<Task<()>>,
}

impl Checks {
    // Requests and replies are serialized on the app thread. Even an obsolete
    // worker must report completion before starting the most recent request.
    fn accept(&mut self, update: Update) -> Option<(u64, Status)> {
        match update {
            Update::Begin(request) => self.request = Some(request),
            Update::Timeout(id) => {
                if self.request == Some(id) {
                    let partial = if self.active == Some(id) {
                        self.status
                    } else {
                        Status::default()
                    };
                    return self.request.take().map(|r| (r, partial));
                }
            }
            Update::Links(id, links) if self.active == Some(id) => self.status.links = Some(links),
            Update::Login(id, login) if self.active == Some(id) => self.status.login = Some(login),
            _ => return None,
        }
        if self.status.links.is_some()
            && self.status.login.is_some()
            && let Some(id) = self.active.take()
            && self.request == Some(id)
        {
            return self.request.take().map(|r| (r, self.status));
        }
        None
    }

    fn start(&mut self) -> Option<u64> {
        if self.active.is_some() {
            return None;
        }
        let id = self.request?;
        self.active = Some(id);
        self.status = Status::default();
        Some(id)
    }

    pub fn handle(
        &mut self,
        update: Update,
        bus: &Rc<Bus>,
        cx: &AsyncApp,
    ) -> Option<(u64, Status)> {
        if let Update::Begin(request) = &update {
            let id = *request;
            let timer = cx.background_executor().timer(Duration::from_secs(2));
            let bus = bus.clone();
            self.timeout = Some(cx.spawn(async move |_| {
                timer.await;
                bus.post(Event::Check(Update::Timeout(id)));
            }));
        }
        let ready = self.accept(update);
        if ready.is_some() {
            self.timeout = None;
        }
        if let Some(id) = self.start() {
            let installation = bus.installation.clone();
            let links = cx.background_spawn(async move {
                installation.map_or([Handler::Unknown; 2], |app| app.handlers())
            });
            let login = cx.background_spawn(async { setup::login_status() });
            let first = bus.clone();
            cx.spawn(async move |_| {
                first.post(Event::Check(Update::Links(id, links.await)));
            })
            .detach();
            let second = bus.clone();
            cx.spawn(async move |_| {
                second.post(Event::Check(Update::Login(id, login.await)));
            })
            .detach();
        }
        ready.filter(|(r, _)| *r == bus.last_check.get())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn begin(number: u64) -> Update {
        Update::Begin(number)
    }

    #[test]
    fn late_worker_cannot_replace_the_latest_or_create_a_parallel_worker() {
        let mut checks = Checks::default();
        checks.accept(begin(1));
        assert_eq!(checks.start(), Some(1));
        for n in 2..=5 {
            assert!(checks.accept(begin(n)).is_none());
            assert_eq!(checks.start(), None);
        }
        assert!(checks.accept(Update::Timeout(1)).is_none());
        checks.accept(Update::Login(1, Login::Enabled));
        assert!(
            checks
                .accept(Update::Links(1, [Handler::This; 2]))
                .is_none()
        );
        assert_eq!(checks.start(), Some(5));
        checks.accept(Update::Login(5, Login::Check));
        let (r, status) = checks
            .accept(Update::Links(5, [Handler::Other; 2]))
            .unwrap();
        assert_eq!(r, 5);
        assert_eq!(status.login, Some(Login::Check));
        assert!(checks.accept(Update::Timeout(5)).is_none());
    }

    #[test]
    fn timeout_keeps_partial_results_and_drops_late_replies() {
        let mut checks = Checks::default();
        checks.accept(begin(1));
        checks.start();
        checks.accept(Update::Links(1, [Handler::This; 2]));
        let (_, status) = checks.accept(Update::Timeout(1)).unwrap();
        assert_eq!(status.links, Some([Handler::This; 2]));
        assert_eq!(status.login, None);
        checks.accept(begin(2));
        assert_eq!(checks.start(), None);
        assert_eq!(checks.accept(Update::Timeout(2)).unwrap().1.links, None);
        assert!(checks.accept(Update::Login(1, Login::Enabled)).is_none());
        assert_eq!(checks.start(), None);
    }
}
