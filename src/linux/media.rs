//! MPRIS playback controls over the user's session bus.
use crate::files::{Outbox, Reply};
use glib::variant::ToVariant;
use std::{collections::HashMap, sync::mpsc::Receiver};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    Read,
    Prev,
    Toggle,
    Next,
}
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub available: bool,
}

pub fn bus() -> Option<gio::DBusConnection> {
    gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()
}
pub fn call(
    bus: &gio::DBusConnection,
    name: &str,
    path: &str,
    interface: &str,
    method: &str,
    args: Option<&glib::Variant>,
) -> Option<glib::Variant> {
    bus.call_sync(
        Some(name),
        path,
        interface,
        method,
        args,
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        900,
        gio::Cancellable::NONE,
    )
    .ok()
}
pub fn names(bus: &gio::DBusConnection) -> Vec<String> {
    call(
        bus,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "ListNames",
        None,
    )
    .and_then(|r| r.get::<(Vec<String>,)>())
    .map(|r| r.0)
    .unwrap_or_default()
}
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PATH: &str = "/org/mpris/MediaPlayer2";
type Props = HashMap<String, glib::Variant>;
fn track(bus: &gio::DBusConnection, name: &str) -> Option<Track> {
    let (data,) = call(
        bus,
        name,
        PATH,
        "org.freedesktop.DBus.Properties",
        "GetAll",
        Some(&(PLAYER,).to_variant()),
    )?
    .get::<(Props,)>()?;
    let playing = data.get("PlaybackStatus").and_then(|v| v.str()) == Some("Playing");
    let meta = data.get("Metadata")?.get::<Props>()?;
    let title = meta
        .get("xesam:title")
        .and_then(|v| v.str())
        .unwrap_or("")
        .to_string();
    let artist = meta
        .get("xesam:artist")
        .and_then(|v| v.get::<Vec<String>>())
        .unwrap_or_default()
        .join(", ");
    Some(Track {
        title,
        artist,
        playing,
        available: true,
    })
}
fn current(bus: &gio::DBusConnection, action: Transport) -> Option<Track> {
    let (name, t) = names(bus)
        .into_iter()
        .filter(|s| s.starts_with("org.mpris.MediaPlayer2."))
        .take(16)
        .filter_map(|name| Some((name.clone(), track(bus, &name)?)))
        .max_by_key(|(_, t)| (t.playing, !t.title.is_empty()))?;
    let method = match action {
        Transport::Read => return Some(t),
        Transport::Prev => "Previous",
        Transport::Toggle => "PlayPause",
        Transport::Next => "Next",
    };
    call(bus, &name, PATH, PLAYER, method, None)?;
    std::thread::sleep(std::time::Duration::from_millis(80));
    track(bus, &name)
}
pub fn run(input: Receiver<Transport>, out: Outbox) {
    for cmd in input {
        let value = bus().and_then(|b| current(&b, cmd)).unwrap_or_default();
        if out.send(Reply::Track(value)).is_err() {
            break;
        }
    }
}
