//! WinRT media sessions run on a separate MTA thread.
pub use crate::now_playing::{Track, Transport};
use crate::{
    files::Reply,
    now_playing::{Covers, MAX_COVER, SIDE},
};
use std::{
    sync::mpsc::Receiver,
    time::{SystemTime, UNIX_EPOCH},
};
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playback,
    },
    Storage::Streams::{DataReader, IRandomAccessStreamReference},
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::Result,
};

const TICKS: i64 = 10_000_000;
fn cover(art: &IRandomAccessStreamReference) -> Result<crate::assets::Pixels> {
    let image = art.OpenReadAsync()?.join()?;
    let size = image.Size()?;
    if !(1..=MAX_COVER).contains(&size) {
        return Err(windows::Win32::Foundation::E_INVALIDARG.into());
    }
    let reader = DataReader::CreateDataReader(&image.GetInputStreamAt(0)?)?;
    let loaded = reader.LoadAsync(size as u32)?.join()?;
    let mut bytes = vec![0; loaded as usize];
    reader.ReadBytes(&mut bytes)?;
    crate::assets::decode_bytes(&bytes, SIDE)
}

fn elapsed_since(update: i64, rate: f64) -> i64 {
    // Windows timestamps count 100 ns intervals since 1601. Many players
    // update the timeline only on pause/seek, even during playback.
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let ticks = (now.as_nanos() / 100) as i64 + 11_644_473_600 * TICKS;
    if update <= 0 || update > ticks || !rate.is_finite() {
        return 0;
    }
    ((ticks - update) as f64 * rate.clamp(0., 16.)) as i64
}

fn current(manager: &Manager, action: Transport, cache: &mut Covers) -> Result<Track> {
    let session = manager.GetCurrentSession()?;
    let command = match action {
        Transport::Read | Transport::Seek { .. } => None,
        Transport::Next => Some(session.TrySkipNextAsync()),
        Transport::Prev => Some(session.TrySkipPreviousAsync()),
        Transport::Toggle => {
            let info = session.GetPlaybackInfo()?;
            let toggle = info
                .Controls()
                .and_then(|v| v.IsPlayPauseToggleEnabled())
                .unwrap_or(true);
            Some(if toggle {
                session.TryTogglePlayPauseAsync()
            } else if info.PlaybackStatus()? == Playback::Playing {
                session.TryPauseAsync()
            } else {
                session.TryPlayAsync()
            })
        }
    };
    if let Some(Ok(op)) = command {
        let _ = op.join();
    }
    let playback = session.GetPlaybackInfo()?;
    let controls = playback.Controls().ok();
    let playing = playback.PlaybackStatus()? == Playback::Playing;
    let metadata = session.TryGetMediaPropertiesAsync()?.join()?;
    let mut t = Track {
        title: metadata.Title().unwrap_or_default().to_string_lossy(),
        artist: metadata.Artist().unwrap_or_default().to_string_lossy(),
        playing,
        can_previous: controls
            .as_ref()
            .is_none_or(|v| v.IsPreviousEnabled().unwrap_or(true)),
        can_next: controls
            .as_ref()
            .is_none_or(|v| v.IsNextEnabled().unwrap_or(true)),
        can_toggle: controls.as_ref().is_none_or(|v| {
            v.IsPlayPauseToggleEnabled().unwrap_or(true)
                || if playing {
                    v.IsPauseEnabled()
                } else {
                    v.IsPlayEnabled()
                }
                .unwrap_or(true)
        }),
        available: true,
        ..Default::default()
    };
    t.identify(
        &session
            .SourceAppUserModelId()
            .unwrap_or_default()
            .to_string_lossy(),
        &metadata.AlbumTitle().unwrap_or_default().to_string_lossy(),
    );
    if let Ok(timeline) = session.GetTimelineProperties() {
        let start = timeline.StartTime().unwrap_or_default().Duration;
        let end = timeline.EndTime().unwrap_or_default().Duration;
        let mut position = timeline
            .Position()
            .unwrap_or_default()
            .Duration
            .saturating_sub(start);
        if t.playing
            && let Ok(time) = timeline.LastUpdatedTime()
        {
            let rate = playback
                .PlaybackRate()
                .and_then(|v| v.Value())
                .unwrap_or(1.);
            position = position.saturating_add(elapsed_since(time.UniversalTime, rate));
        }
        t.timeline(
            position,
            end.saturating_sub(start),
            TICKS,
            controls.is_some_and(|v| v.IsPlaybackPositionEnabled().unwrap_or(false)),
        );
        if let Transport::Seek { item, seconds } = action
            && let Some(pos) = t.target(item, seconds)
            && session
                .TryChangePlaybackPositionAsync(start.saturating_add(pos * TICKS))
                .and_then(|op| op.join())
                .unwrap_or(false)
        {
            t.elapsed = pos as u64;
        }
    }
    t.cover = cache.get(t.item, || cover(&metadata.Thumbnail().ok()?).ok());
    Ok(t)
}

pub fn run(input: Receiver<Transport>, out: crate::files::Outbox) {
    let Ok(first) = input.recv() else { return };
    if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
        let _ = out.send(Reply::Track(Track::default()));
        return;
    }
    {
        let mut cache = Covers::default();
        let manager = Manager::RequestAsync().and_then(|q| q.join()).ok();
        for event in std::iter::once(first).chain(input) {
            let value = manager
                .as_ref()
                .and_then(|m| current(m, event, &mut cache).ok())
                .unwrap_or_default();
            if !value.available {
                cache = Covers::default();
            }
            if out.send(Reply::Track(value)).is_err() {
                break;
            }
        }
    }
    unsafe { RoUninitialize() }
}

#[test]
fn winrt_reads_bounded_artwork_without_opening_a_player() -> Result<()> {
    use windows::Storage::Streams::{
        DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference,
    };
    use windows::core::Interface;
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let result = (|| -> Result<()> {
        let data = std::fs::read("assets/reference.png").unwrap();
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
        writer.WriteBytes(&data)?;
        writer.StoreAsync()?.join()?;
        stream.Seek(0)?;
        let source = RandomAccessStreamReference::CreateFromStream(&stream)?;
        let pixels = cover(&source.cast()?)?;
        assert_eq!(pixels.w.max(pixels.h), SIDE);
        assert_eq!(pixels.bgra.len(), (pixels.w * pixels.h * 4) as usize);
        Ok(())
    })();
    unsafe {
        RoUninitialize();
    }
    result
}
