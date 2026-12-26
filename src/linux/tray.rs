//! StatusNotifierItem host. Use an existing watcher (e.g. Plasma) or
//! publish our own interface from the verified Tray pack for a bare session.
//! Only the watcher's registration callbacks run on GTK. All queries to
//! external processes, including DBusMenu, run on a worker with deadlines.
use super::{HashMap, Instant, tr};
use crate::media::{bus, call};
use gio::DBusConnection;
use glib::{Variant, variant::ToVariant};
use std::sync::{Arc, Mutex};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const PATH: &str = "/StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";
const PROPS: &str = "org.freedesktop.DBus.Properties";
const DBUS: &str = "org.freedesktop.DBus";
type Props = HashMap<String, Variant>;
type Registry = Arc<Mutex<Vec<(String, String)>>>;
fn owner(conn: &DBusConnection, service: &str) -> Option<String> {
    if !gio::dbus_is_name(service) {
        return None;
    }
    if gio::dbus_is_unique_name(service) {
        return Some(service.into());
    }
    call(
        conn,
        DBUS,
        "/org/freedesktop/DBus",
        DBUS,
        "GetNameOwner",
        Some(&(service,).to_variant()),
    )?
    .get::<(String,)>()
    .map(|v| v.0)
}
fn endpoint(id: &str) -> Option<(&str, &str)> {
    let (service, path) = match id.find('/') {
        Some(i) => id.split_at(i),
        None => (id, "/StatusNotifierItem"),
    };
    (gio::dbus_is_name(service) && Variant::is_object_path(path)).then_some((service, path))
}
fn emit(conn: &DBusConnection, signal: &str, tag: &str) {
    let _ = conn.emit_signal(None, PATH, WATCHER, signal, Some(&(tag,).to_variant()));
}
fn register(conn: &DBusConnection, items: &Registry, sender: &str, id: &str) -> bool {
    let (service, path) = if id.starts_with('/') && Variant::is_object_path(id) {
        (sender, id)
    } else if let Some(e) = endpoint(id) {
        e
    } else {
        return false;
    };
    // Don't let another app register a fabricated entry for an unrelated name.
    if owner(conn, service).as_deref() != Some(sender) {
        return false;
    }
    let tag = format!("{service}{path}");
    let Ok(mut list) = items.lock() else {
        return false;
    };
    if list.iter().any(|(v, _)| v == &tag) {
        return true;
    }
    if list.len() >= 256 {
        return false;
    }
    list.push((tag.clone(), sender.to_owned()));
    drop(list);
    emit(conn, "StatusNotifierItemRegistered", &tag);
    true
}

pub(super) struct Watcher {
    conn: DBusConnection,
    registration: Option<gio::RegistrationId>,
    signals: Option<gio::SignalSubscriptionId>,
    host: Option<gio::OwnerId>,
    service: Option<gio::OwnerId>,
    remote: Option<Box<dyn FnOnce()>>,
}
impl Watcher {
    pub(super) fn start(xml: &str) -> Option<Self> {
        let conn = bus()?;
        let info = gio::DBusNodeInfo::for_xml(xml)
            .ok()?
            .lookup_interface(WATCHER)?;
        let items = Registry::default();
        let methods = items.clone();
        let props = items.clone();
        let registration = conn
            .register_object(
                PATH,
                &info,
                move |conn, sender, _, _, method, args, request| {
                    let ok = match method {
                        "RegisterStatusNotifierItem" => args
                            .get::<(String,)>()
                            .is_some_and(|(s,)| register(&conn, &methods, sender, &s)),
                        "RegisterStatusNotifierHost" => true,
                        _ => false,
                    };
                    if ok {
                        request.return_value(None);
                    } else {
                        request.return_dbus_error(
                            "org.freedesktop.DBus.Error.InvalidArgs",
                            "Invalid tray registration",
                        );
                    }
                },
                move |_, _, _, _, key| match key {
                    "RegisteredStatusNotifierItems" => props
                        .lock()
                        .map(|items| {
                            items
                                .iter()
                                .map(|(name, _)| name.clone())
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default()
                        .to_variant(),
                    "IsStatusNotifierHostRegistered" => true.to_variant(),
                    _ => 0i32.to_variant(),
                },
                |_, _, _, _, _, _| false,
            )
            .ok()?;
        let signals = conn.signal_subscribe(
            Some(DBUS),
            Some(DBUS),
            Some("NameOwnerChanged"),
            Some("/org/freedesktop/DBus"),
            None,
            gio::DBusSignalFlags::NONE,
            move |conn, _, _, _, _, data| {
                if let Some((service, previous, new)) = data.get::<(String, String, String)>()
                    && !previous.is_empty()
                    && previous != new
                    && let Ok(mut list) = items.lock()
                {
                    list.retain(|(tag, unique)| {
                        if (service == *unique || tag.split('/').next() == Some(&service))
                            && previous == *unique
                        {
                            emit(conn, "StatusNotifierItemUnregistered", tag);
                            false
                        } else {
                            true
                        }
                    });
                }
            },
        );
        let name = format!("org.kde.StatusNotifierHost-{}", std::process::id());
        let host = gio::bus_own_name_on_connection(
            &conn,
            &name,
            gio::BusNameOwnerFlags::NONE,
            |_, _| {},
            |_, _| {},
        );
        // Never request replacement of another desktop's watcher.
        let service = gio::bus_own_name_on_connection(
            &conn,
            WATCHER,
            gio::BusNameOwnerFlags::NONE,
            |c, _| {
                let _ = c.emit_signal(None, PATH, WATCHER, "StatusNotifierHostRegistered", None);
            },
            |_, _| {},
        );
        let remote = gio::bus_watch_name_on_connection(
            &conn,
            WATCHER,
            gio::BusNameWatcherFlags::NONE,
            move |conn, _, unique| {
                if conn.unique_name().as_deref() != Some(unique) {
                    conn.call(
                        Some(unique),
                        PATH,
                        WATCHER,
                        "RegisterStatusNotifierHost",
                        Some(&(&name,).to_variant()),
                        None,
                        gio::DBusCallFlags::NO_AUTO_START,
                        900,
                        gio::Cancellable::NONE,
                        |_| {},
                    );
                }
            },
            |_, _| {},
        );
        Some(Self {
            conn,
            registration: Some(registration),
            signals: Some(signals),
            host: Some(host),
            service: Some(service),
            remote: Some(Box::new(move || gio::bus_unwatch_name(remote))),
        })
    }
}
impl Drop for Watcher {
    fn drop(&mut self) {
        if let Some(stop) = self.remote.take() {
            stop();
        }
        for id in [self.host.take(), self.service.take()]
            .into_iter()
            .flatten()
        {
            gio::bus_unown_name(id);
        }
        if let Some(id) = self.signals.take() {
            self.conn.signal_unsubscribe(id);
        }
        if let Some(id) = self.registration.take() {
            let _ = self.conn.unregister_object(id);
        }
    }
}

#[derive(Clone)]
pub(super) struct Target {
    name: String,
    path: String,
    menu: String,
}
#[derive(Clone)]
pub(super) enum Action {
    List,
    Activate(Target),
    Menu(Target, i32, bool),
    Invoke(Target, i32),
}
pub(super) struct Entry {
    pub label: String,
    pub action: Action,
}
fn label(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect::<String>()
        .trim()
        .to_string()
}
fn list(conn: &DBusConnection) -> Option<Vec<Entry>> {
    let items = call(
        conn,
        WATCHER,
        PATH,
        PROPS,
        "Get",
        Some(&(WATCHER, "RegisteredStatusNotifierItems").to_variant()),
    )?
    .get::<(Variant,)>()?
    .0
    .get::<Vec<String>>()?;
    let start = Instant::now();
    let mut entries = Vec::new();
    for item in items.into_iter().take(128) {
        if start.elapsed().as_secs() >= 4 {
            break;
        }
        let Some((service, path)) = endpoint(&item) else {
            continue;
        };
        let Some(unique) = owner(conn, service) else {
            continue;
        };
        let Some((props,)) = call(
            conn,
            &unique,
            path,
            PROPS,
            "GetAll",
            Some(&(ITEM,).to_variant()),
        )
        .and_then(|r| r.get::<(Props,)>()) else {
            continue;
        };
        let title = ["Title", "Id", "IconName"]
            .iter()
            .filter_map(|k| props.get(*k)?.str())
            .map(label)
            .find(|s| !s.is_empty())
            .unwrap_or_else(|| label(service));
        let menu = props
            .get("Menu")
            .and_then(|v| v.str())
            .filter(|v| *v != "/" && *v != "/NO_DBUSMENU" && Variant::is_object_path(v));
        let only = props
            .get("ItemIsMenu")
            .and_then(|v| v.get::<bool>())
            .unwrap_or(false);
        let target = Target {
            name: unique,
            path: path.to_string(),
            menu: menu.unwrap_or_default().to_owned(),
        };
        let entry = if menu.is_some() {
            Entry {
                label: format!("{title}  ›"),
                action: Action::Menu(target, 0, !only),
            }
        } else {
            Entry {
                label: title,
                action: Action::Activate(target),
            }
        };
        entries.push(entry);
    }
    entries.sort_by_cached_key(|e| e.label.to_lowercase());
    Some(entries)
}
fn children(target: Target, id: i32, open: bool, en: bool, layout: Variant) -> Option<Vec<Entry>> {
    let (_, (_, _, nodes)) = layout.get::<(u32, (i32, Props, Vec<Variant>))>()?;
    let mut rows = vec![Entry {
        label: tr(en, "‹ Все программы трея", "‹ All tray apps").into(),
        action: Action::List,
    }];
    if id == 0 && open {
        rows.push(Entry {
            label: tr(en, "Открыть приложение", "Open application").into(),
            action: Action::Activate(target.clone()),
        });
    }
    for child in nodes.into_iter().take(128) {
        let Some((sub, props, _)) = child.get::<(i32, Props, Vec<Variant>)>() else {
            continue;
        };
        let get = |name: &str| props.get(name).and_then(|v| v.str()).unwrap_or("");
        if get("type") == "separator"
            || ["visible", "enabled"]
                .iter()
                .any(|&k| props.get(k).and_then(|v| v.get::<bool>()) == Some(false))
        {
            continue;
        }
        let title = label(&get("label").replace('_', ""));
        if title.is_empty() {
            continue;
        }
        if get("children-display") == "submenu" {
            rows.push(Entry {
                label: format!("{title}  ›"),
                action: Action::Menu(target.clone(), sub, false),
            });
        } else {
            let checked = props.get("toggle-state").and_then(|v| v.get::<i32>()) == Some(1);
            let title = if checked {
                format!("✓ {title}")
            } else {
                title
            };
            rows.push(Entry {
                label: title,
                action: Action::Invoke(target.clone(), sub),
            });
        }
    }
    Some(rows)
}
impl Action {
    pub(super) fn opens_menu(&self) -> bool {
        matches!(self, Self::Menu(..) | Self::List)
    }
    pub(super) fn perform(self, en: bool, x: i32, y: i32) -> Option<Vec<Entry>> {
        let conn = bus()?;
        match self {
            Self::List => list(&conn),
            Self::Activate(target) => {
                let args = (x, y).to_variant();
                call(
                    &conn,
                    &target.name,
                    &target.path,
                    ITEM,
                    "Activate",
                    Some(&args),
                )
                .or_else(|| {
                    call(
                        &conn,
                        &target.name,
                        &target.path,
                        ITEM,
                        "ContextMenu",
                        Some(&args),
                    )
                })?;
                Some(Vec::new())
            }
            Self::Menu(target, id, open) => {
                let _ = call(
                    &conn,
                    &target.name,
                    &target.menu,
                    MENU,
                    "AboutToShow",
                    Some(&(id,).to_variant()),
                );
                let keys = vec![
                    "label",
                    "visible",
                    "enabled",
                    "type",
                    "children-display",
                    "toggle-state",
                ];
                let layout = call(
                    &conn,
                    &target.name,
                    &target.menu,
                    MENU,
                    "GetLayout",
                    Some(&(id, 1i32, keys).to_variant()),
                )?;
                children(target, id, open, en, layout)
            }
            Self::Invoke(target, id) => {
                let args = (id, "clicked", 0i32.to_variant(), 0u32).to_variant();
                call(
                    &conn,
                    &target.name,
                    &target.menu,
                    MENU,
                    "Event",
                    Some(&args),
                )?;
                Some(Vec::new())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_are_validated() {
        assert_eq!(
            endpoint("org.examples.Tray"),
            Some(("org.examples.Tray", "/StatusNotifierItem"))
        );
        assert_eq!(endpoint(":1.55/custom_1"), Some((":1.55", "/custom_1")));
        assert_eq!(endpoint("not a bus"), None);
        assert_eq!(endpoint(":1.55/../bad"), None);
    }

    #[test]
    fn dbusmenu_is_mapped_to_live_actions() {
        let visible = Props::from([
            ("label".into(), "_Show".to_variant()),
            ("toggle-state".into(), 1i32.to_variant()),
        ]);
        let hidden = Props::from([
            ("label".into(), "Hidden".to_variant()),
            ("visible".into(), false.to_variant()),
        ]);
        let nodes = vec![
            (3i32, visible, Vec::<Variant>::new()).to_variant(),
            (4i32, hidden, Vec::<Variant>::new()).to_variant(),
        ];
        let layout = (1u32, (0i32, Props::new(), nodes)).to_variant();
        assert_eq!(layout.type_().as_str(), "(u(ia{sv}av))");
        let target = Target {
            name: ":1.12".into(),
            path: "/StatusNotifierItem".into(),
            menu: "/Menu".into(),
        };
        let entries = children(target, 0, false, true, layout).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].label, "✓ Show");
        assert!(matches!(entries[1].action, Action::Invoke(_, 3)));
    }

    #[test]
    #[ignore = "Run this test only inside dbus-run-session with LUMA_PRIVATE_BUS_TEST=1"]
    fn private_status_notifier_round_trip() {
        use std::sync::atomic::{AtomicBool, Ordering};
        assert_eq!(std::env::var("LUMA_PRIVATE_BUS_TEST").as_deref(), Ok("1"));
        let context = glib::MainContext::new();
        context.with_thread_default(||{
            let _watcher=Watcher::start(include_str!("../../plugins/linux/Tray.xml")).unwrap();
            let conn=bus().unwrap();
            let xml=r#"<node><interface name="org.kde.StatusNotifierItem">
                <property name="Title" type="s" access="read"/>
                <method name="Activate"><arg type="i" direction="in"/><arg type="i" direction="in"/></method>
                </interface></node>"#;
            let item=gio::DBusNodeInfo::for_xml(xml).unwrap().lookup_interface(ITEM).unwrap();
            let activated=Arc::new(AtomicBool::new(false));
            let signal=activated.clone();
            let registration=conn.register_object("/TestItem",&item,
                move|_,_,_,_,method,params,request|{
                    signal.store(method=="Activate"&&params.get::<(i32,i32)>()==Some((7,31)),Ordering::Release);
                    request.return_value(None);
                },
                |_,_,_,_,_|"Live Test".to_variant(),
                |_,_,_,_,_,_|false).unwrap();
            let job=std::thread::spawn(||{
                let conn=bus().unwrap();
                for _ in 0..80{
                    if owner(&conn,WATCHER).is_some(){break;}
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                call(&conn,WATCHER,PATH,WATCHER,"RegisterStatusNotifierItem",Some(&("/TestItem",).to_variant())).unwrap();
                let mut entries=Action::List.perform(true,0,0).unwrap();
                assert_eq!(entries.len(),1);
                let entry=entries.pop().unwrap();
                assert_eq!(entry.label,"Live Test");
                entry.action.perform(true,7,31).unwrap();
            });
            let start=Instant::now();
            while !job.is_finished() && start.elapsed().as_secs()<6{
                while context.iteration(false){}
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            assert!(job.is_finished());
            job.join().unwrap();
            assert!(activated.load(Ordering::Acquire));
            conn.unregister_object(registration).unwrap();
        }).unwrap();
    }
}
