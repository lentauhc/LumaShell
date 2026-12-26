//! PulseAudio simple playback also works with the PipeWire Pulse server.
//! The UI sends a bounded event. No mixer or playback daemon is started here.
use super::{Act, Curves, FilesCmd};
#[cfg(test)]
use super::{Finder, Settings, Toggle};
use libloading::Library;
use std::{
    ffi::{c_char, c_int, c_void},
    ptr,
    sync::mpsc::{SyncSender, sync_channel},
};
fn sound(act: Act) -> Option<usize> {
    match act {
        Act::None
        | Act::Block
        | Act::Desktop
        | Act::Dismiss
        | Act::Scroll(_)
        | Act::Move(_)
        | Act::Resize(..)
        | Act::Focus(_)
        | Act::Widget(_)
        | Act::Field(_)
        | Act::Board
        | Act::Slide(_)
        | Act::File(FilesCmd::Desk(_) | FilesCmd::Library(_) | FilesCmd::Item(_)) => None,
        Act::Toggle(_)
        | Act::Mute
        | Act::Plugin(_)
        | Act::JellyStrength(_)
        | Act::Speed(_)
        | Act::ClickLevel(_) => Some(1),
        Act::Dock(_)
        | Act::Launch(_)
        | Act::Close(_)
        | Act::Fold(_)
        | Act::Max(_)
        | Act::Page(_) => Some(2),
        _ => Some(0),
    }
}

#[repr(C)]
struct Spec {
    format: c_int,
    rate: u32,
    channels: u8,
}
#[repr(C)]
struct Attr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}
type New = unsafe extern "C" fn(
    *const c_char,
    *const c_char,
    c_int,
    *const c_char,
    *const c_char,
    *const Spec,
    *const c_void,
    *const Attr,
    *mut c_int,
) -> *mut c_void;
type Write = unsafe extern "C" fn(*mut c_void, *const c_void, usize, *mut c_int) -> c_int;
type Drain = unsafe extern "C" fn(*mut c_void, *mut c_int) -> c_int;
type Free = unsafe extern "C" fn(*mut c_void);
struct Pulse {
    _library: Library,
    new: New,
    write: Write,
    drain: Drain,
    free: Free,
}
impl Pulse {
    fn open() -> Option<Self> {
        // SAFETY: libpulse-simple.so.0 has the stable C API in pulse/simple.h.
        // Keep the library loaded until the playback worker has exited.
        unsafe {
            let lib = Library::new("libpulse-simple.so.0").ok()?;
            Some(Self {
                new: *lib.get::<New>(b"pa_simple_new\0").ok()?,
                write: *lib.get::<Write>(b"pa_simple_write\0").ok()?,
                drain: *lib.get::<Drain>(b"pa_simple_drain\0").ok()?,
                free: *lib.get::<Free>(b"pa_simple_free\0").ok()?,
                _library: lib,
            })
        }
    }
    fn play(&self, data: &[i16]) {
        let spec = Spec {
            format: 3,
            rate: 24000,
            channels: 1,
        }; // PA_SAMPLE_S16LE
        let attr = Attr {
            maxlength: u32::MAX,
            tlength: 960,
            prebuf: 0,
            minreq: u32::MAX,
            fragsize: u32::MAX,
        };
        // SAFETY: all pointers stay valid through each synchronous operation;
        // use PA_STREAM_PLAYBACK and release exactly one successful allocation.
        unsafe {
            let stream = (self.new)(
                ptr::null(),
                c"Luma Shell".as_ptr(),
                1,
                ptr::null(),
                c"Button".as_ptr(),
                &spec,
                ptr::null(),
                &attr,
                ptr::null_mut(),
            );
            if !stream.is_null() {
                if (self.write)(
                    stream,
                    data.as_ptr().cast(),
                    std::mem::size_of_val(data),
                    ptr::null_mut(),
                ) == 0
                {
                    (self.drain)(stream, ptr::null_mut());
                }
                (self.free)(stream);
            }
        }
    }
}
pub(super) struct Player(SyncSender<usize>);
impl Player {
    pub fn new(curves: Curves) -> Option<Self> {
        let pulse = Pulse::open()?;
        let (tx, rx) = sync_channel::<usize>(1);
        let banks: Vec<_> = [0.105, 0.235, 0.46]
            .into_iter()
            .flat_map(|gain| {
                curves
                    .values
                    .chunks_exact(curves.samples)
                    .map(move |samples| {
                        samples
                            .iter()
                            .map(|v| ((v * gain * i16::MAX as f32) as i16).to_le())
                            .collect::<Vec<_>>()
                    })
            })
            .collect();
        std::thread::Builder::new()
            .name("luma-clicks".into())
            .spawn(move || {
                while let Ok(i) = rx.recv() {
                    pulse.play(&banks[i]);
                }
            })
            .ok()?;
        Some(Self(tx))
    }
    pub fn play(&self, act: Act, level: u8) {
        if let Some(kind) = sound(act) {
            let _ = self.0.try_send(level.min(2) as usize * 3 + kind);
        }
    }
}
#[test]
fn avoids_background_noise() {
    assert_eq!(sound(Act::Desktop), None);
    assert_eq!(sound(Act::Move(Finder)), None);
    assert_eq!(sound(Act::Toggle(Toggle::Motion)), Some(1));
    assert_eq!(sound(Act::Close(Settings)), Some(2));
    assert_eq!(sound(Act::Accept), Some(0));
}
