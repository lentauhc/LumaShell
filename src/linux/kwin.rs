//! Jelly can also cover native applications under KWin. The D-Bus API
//! loads effects for this session without touching the user's kwinrc.
use crate::media;
use glib::variant::ToVariant;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::JoinHandle,
};

struct Wobble {
    bus: gio::DBusConnection,
    owner: String,
    ours: bool,
}
impl Wobble {
    fn acquire() -> Option<Self> {
        let bus = media::bus()?;
        let (owner,) = media::call(
            &bus,
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetNameOwner",
            Some(&("org.kde.KWin",).to_variant()),
        )?
        .get::<(String,)>()?;
        // Target the unique owner even on release, so a restarted compositor
        // cannot accidentally lose an effect it loaded from its own profile.
        let mut lease = Self {
            bus,
            owner,
            ours: false,
        };
        if !lease.flag("isEffectLoaded")? {
            if !lease.flag("isEffectSupported")? || !lease.flag("loadEffect")? {
                return None;
            }
            lease.ours = true;
        }
        Some(lease)
    }
    fn call(&self, method: &str) -> Option<glib::Variant> {
        media::call(
            &self.bus,
            &self.owner,
            "/Effects",
            "org.kde.kwin.Effects",
            method,
            Some(&("wobblywindows",).to_variant()),
        )
    }
    fn flag(&self, method: &str) -> Option<bool> {
        self.call(method)?.get::<(bool,)>().map(|r| r.0)
    }
}
impl Drop for Wobble {
    fn drop(&mut self) {
        if self.ours {
            self.call("unloadEffect");
        }
    }
}

#[derive(Default)]
pub(super) struct Jelly {
    requested: bool,
    active: Arc<AtomicBool>,
    sender: Option<mpsc::Sender<bool>>,
    worker: Option<JoinHandle<()>>,
}
impl Jelly {
    pub(super) fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
    pub(super) fn set(&mut self, enable: bool) {
        if self.requested == enable {
            return;
        }
        self.requested = enable;
        if self.sender.is_none() {
            let (send, recv) = mpsc::channel::<bool>();
            let active = self.active.clone();
            let Ok(job) = std::thread::Builder::new()
                .name("luma-window-effects".into())
                .spawn(move || {
                    let mut current = None;
                    while let Ok(enable) = recv.recv() {
                        if !enable {
                            current = None;
                        } else if current.is_none() {
                            current = Wobble::acquire();
                        }
                        active.store(current.is_some(), Ordering::Release);
                    }
                    drop(current);
                })
            else {
                return;
            };
            self.sender = Some(send);
            self.worker = Some(job);
        }
        if let Some(sender) = &self.sender {
            let _ = sender.send(enable);
        }
    }
}
impl Drop for Jelly {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(task) = self.worker.take() {
            let _ = task.join();
        }
    }
}
