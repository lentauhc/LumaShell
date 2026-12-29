//! MPRIS playback controls over the user's session bus.
use crate::files::{Outbox, Reply};
use crate::now_playing::{Covers, MAX_COVER, SIDE};
pub use crate::now_playing::{Track, Transport};
use gio::prelude::FileExt;
use glib::variant::ObjectPath;
use glib::variant::ToVariant;
use std::{collections::HashMap, sync::mpsc::Receiver};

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
struct Session {
    track: Track,
    path: Option<ObjectPath>,
    art: String,
}

fn track(bus: &gio::DBusConnection, name: &str) -> Option<Session> {
    let (data,) = call(
        bus,
        name,
        PATH,
        "org.freedesktop.DBus.Properties",
        "GetAll",
        Some(&(PLAYER,).to_variant()),
    )?
    .get::<(Props,)>()?;
    let meta = data.get("Metadata")?.get::<Props>()?;
    let playing = data.get("PlaybackStatus").and_then(|v| v.str()) == Some("Playing");
    let can = |key: &str| data.get(key).and_then(|v| v.get::<bool>()).unwrap_or(true);
    let mut t = Track {
        playing,
        can_previous: can("CanControl") && can("CanGoPrevious"),
        can_next: can("CanControl") && can("CanGoNext"),
        can_toggle: can("CanControl") && can(if playing { "CanPause" } else { "CanPlay" }),
        title: meta
            .get("xesam:title")
            .and_then(|v| v.str())
            .unwrap_or_default()
            .into(),
        artist: meta
            .get("xesam:artist")
            .and_then(|v| v.get::<Vec<String>>())
            .unwrap_or_default()
            .join(", "),
        available: true,
        ..Default::default()
    };
    let path = meta
        .get("mpris:trackid")
        .and_then(|v| v.get::<ObjectPath>());
    t.identify(name, path.as_deref().unwrap_or(""));
    let art = meta
        .get("mpris:artUrl")
        .and_then(|v| v.str())
        .unwrap_or_default()
        .to_owned();
    t.timeline(
        data.get("Position")
            .and_then(|v| v.get::<i64>())
            .unwrap_or_default(),
        meta.get("mpris:length")
            .and_then(|v| v.get::<i64>())
            .unwrap_or_default(),
        1_000_000,
        path.is_some()
            && can("CanControl")
            && data.get("CanSeek").and_then(|v| v.get::<bool>()) == Some(true),
    );
    Some(Session {
        track: t,
        path,
        art,
    })
}
fn artwork(uri: &str) -> Option<crate::assets::Pixels> {
    // Only read a local cover exposed by the session, never dereference
    // network URLs or open arbitrary streams supplied by another program.
    if !uri.starts_with("file:///") {
        return None;
    }
    let path = gio::File::for_uri(uri).path()?;
    let file = path.metadata().ok()?;
    if !file.is_file() || !(1..=MAX_COVER).contains(&file.len()) {
        return None;
    }
    crate::assets::load_photo(&path, SIDE).ok()
}
fn current(bus: &gio::DBusConnection, action: Transport, cache: &mut Covers) -> Option<Track> {
    let (name, mut session) = names(bus)
        .into_iter()
        .filter(|s| s.starts_with("org.mpris.MediaPlayer2."))
        .take(16)
        .filter_map(|name| Some((name.clone(), track(bus, &name)?)))
        .max_by_key(|(_, s)| (s.track.playing, !s.track.title.is_empty()))?;
    let mut args = None;
    let method = match action {
        Transport::Read => None,
        Transport::Prev => Some("Previous"),
        Transport::Toggle => Some("PlayPause"),
        Transport::Next => Some("Next"),
        Transport::Seek { item, seconds } => session
            .path
            .as_ref()
            .zip(session.track.target(item, seconds))
            .map(|(path, pos)| {
                args = Some((path, pos * 1_000_000).to_variant());
                "SetPosition"
            }),
    };
    if let Some(method) = method
        && call(bus, &name, PATH, PLAYER, method, args.as_ref()).is_some()
    {
        std::thread::sleep(std::time::Duration::from_millis(65));
        if let Some(next) = track(bus, &name) {
            session = next;
        }
    }
    let mut t = session.track;
    t.cover = cache.get(t.item, || artwork(&session.art));
    Some(t)
}

pub fn run(input: Receiver<Transport>, out: Outbox) {
    let mut cache = Covers::default();
    for cmd in input {
        let value = bus()
            .and_then(|b| current(&b, cmd, &mut cache))
            .unwrap_or_default();
        if !value.available {
            cache = Covers::default();
        }
        if out.send(Reply::Track(value)).is_err() {
            break;
        }
    }
}

#[test]
#[ignore = "Private D-Bus only. Run under dbus-run-session with LUMA_PRIVATE_BUS_TEST=1"]
fn mpris_player_round_trip() {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering::Relaxed},
        },
        time::{Duration, Instant},
    };
    assert_eq!(std::env::var("LUMA_PRIVATE_BUS_TEST").as_deref(), Ok("1"));
    let context = glib::MainContext::new();
    context.with_thread_default(||{
        let connection=bus().unwrap();
        let name="org.mpris.MediaPlayer2.LumaTest";
        assert!(!names(&connection).iter().any(|v|v.starts_with("org.mpris.MediaPlayer2.")));
        let request=call(&connection,"org.freedesktop.DBus","/org/freedesktop/DBus","org.freedesktop.DBus",
            "RequestName",Some(&(name,4u32).to_variant())).unwrap();
        assert_eq!(request.get::<(u32,)>(),Some((1,)));
        let xml=r#"<node><interface name="org.mpris.MediaPlayer2.Player">
           <property name="Metadata" type="a{sv}" access="read"/>
           <property name="CanSeek" type="b" access="read"/>
           <property name="Position" type="x" access="read"/>
           <property name="PlaybackStatus" type="s" access="read"/>
           <method name="SetPosition"><arg type="o" direction="in"/><arg type="x" direction="in"/></method>
           <method name="PlayPause"/>
           <method name="Next"/><method name="Previous"/>
        </interface></node>"#;
        let interface=gio::DBusNodeInfo::for_xml(xml).unwrap().lookup_interface(PLAYER).unwrap();
        let position=Arc::new(AtomicI64::new(46_000_000));
        let play=Arc::new(AtomicBool::new(true));
        let pos=position.clone();
        let playing=play.clone();
        let index=Arc::new(AtomicI32::new(0));
        let track_no=index.clone();
        let image=gio::File::for_path("assets/reference.png").uri();
        let registration=connection.register_object(PATH,&interface,
            move|_,_,_,_,method,params,request|{
                match method{
                    "SetPosition"=>{
                        let (id,time)=params.get::<(ObjectPath,i64)>().unwrap();
                        assert_eq!(&*id,"/song");
                        pos.store(time,Relaxed);
                    }
                    "PlayPause"=>{playing.fetch_xor(true,Relaxed);},
                    "Next"=>{track_no.fetch_add(1,Relaxed);},
                    "Previous"=>{track_no.fetch_sub(1,Relaxed);},
                    _=>unreachable!(),
                }
                request.return_value(None);
            },
            move |_,_,_,_,key| match key {
                "CanSeek"=>true.to_variant(),
                "Position"=>position.load(Relaxed).to_variant(),
                "PlaybackStatus"=>if play.load(Relaxed){"Playing"}else{"Paused"}.to_variant(),
                "Metadata"=> HashMap::from([
                    ("xesam:title",format!("Track {}",index.load(Relaxed)).to_variant()),
                    ("xesam:artist",vec!["Test"].to_variant()),
                    ("mpris:length",180_000_000i64.to_variant()),
                    ("mpris:trackid",ObjectPath::try_from("/song").unwrap().to_variant()),
                    ("mpris:artUrl",image.as_str().to_variant()),
                ]).to_variant(),
                _=>unreachable!()
            },|_,_,_,_,_,_|false).unwrap();
        let job=std::thread::spawn(||{
            let conn=bus().unwrap();
            let mut cache=Covers::default();
            let mut read=|action|current(&conn,action,&mut cache).unwrap();
            let t=read(Transport::Read);
            assert!(t.playing && t.seekable && t.cover.is_some());
            assert_eq!(t.artist,"Test");
            assert_eq!((t.elapsed,t.duration),(46,180));
            let sought=read(Transport::Seek{item:t.item,seconds:112});
            assert_eq!(sought.elapsed,112);
            assert!(t.cover==sought.cover);
            assert!(!read(Transport::Toggle).playing);
            assert_eq!(read(Transport::Next).title,"Track 1");
            assert_eq!(read(Transport::Prev).title,"Track 0");
            assert!(artwork("https://example.invalid/cover.jpg").is_none());
        });
        let start=Instant::now();
        while !job.is_finished() && start.elapsed().as_secs()<8 {
            while context.iteration(false){}
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(job.is_finished());
        connection.unregister_object(registration).unwrap();
        job.join().unwrap();
    }).unwrap();
}
