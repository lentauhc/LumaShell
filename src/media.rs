//! Read the active Windows media session only while the relevant UI is open.
//! WinRT calls run on their own MTA thread. No artwork or titles are persisted.
use crate::files::Reply;
use std::sync::mpsc::Receiver;
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playback,
    },
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
};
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
fn current(manager: &Manager, action: Transport) -> windows::core::Result<Track> {
    let session = manager.GetCurrentSession()?;
    match action {
        Transport::Read => (),
        Transport::Next => {
            let _ = session.TrySkipNextAsync()?.join()?;
        }
        Transport::Prev => {
            let _ = session.TrySkipPreviousAsync()?.join()?;
        }
        Transport::Toggle => {
            let _ = session.TryTogglePlayPauseAsync()?.join()?;
        }
    }
    let playing = session.GetPlaybackInfo()?.PlaybackStatus()? == Playback::Playing;
    let metadata = session.TryGetMediaPropertiesAsync()?.join()?;
    let title = metadata
        .Title()?
        .to_string_lossy()
        .replace(['\n', '\r'], " ");
    let artist = metadata
        .Artist()
        .unwrap_or_default()
        .to_string_lossy()
        .replace(['\n', '\r'], " ");
    Ok(Track {
        title,
        artist,
        playing,
        available: true,
    })
}
pub fn run(input: Receiver<Transport>, out: crate::files::Outbox) {
    let Ok(first) = input.recv() else { return };
    if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
        let _ = out.send(Reply::Track(Track::default()));
        return;
    }
    {
        let manager = Manager::RequestAsync().and_then(|q| q.join()).ok();
        for event in std::iter::once(first).chain(input) {
            let value = manager
                .as_ref()
                .and_then(|m| current(m, event).ok())
                .unwrap_or_default();
            if out.send(Reply::Track(value)).is_err() {
                break;
            }
        }
    }
    unsafe { RoUninitialize() }
}
