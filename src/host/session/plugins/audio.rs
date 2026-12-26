//! Button feedback uses a single optional worker, with a bounded queue so
//! double-clicks never block input and a burst cannot cause delayed sounds.
use super::*;
use std::sync::mpsc::{SyncSender, sync_channel};
use windows::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC};

const RATE: u32 = 24000;
const SAMPLES: u32 = RATE * 64 / 1000;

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
fn wave(lib: &EffectLib, kind: u32, gain: f32) -> Vec<u8> {
    let len = SAMPLES * 2;
    let mut out = Vec::with_capacity(44 + len as usize);
    out.extend(b"RIFF");
    out.extend((len + 36).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(RATE.to_le_bytes());
    out.extend((RATE * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(len.to_le_bytes());
    for i in 0..SAMPLES {
        let t = i as f32 / (SAMPLES - 1) as f32;
        let x = unsafe { (lib.1)(kind, t) }.clamp(-1., 1.);
        out.extend(((x * gain * i16::MAX as f32) as i16).to_le_bytes());
    }
    out
}
pub(super) struct Player(SyncSender<usize>);
impl Player {
    pub fn start(lib: &EffectLib) -> Option<Self> {
        let (tx, rx) = sync_channel::<usize>(1);
        let banks: Vec<_> = [0.105, 0.235, 0.46]
            .into_iter()
            .flat_map(|g| (0..3).map(move |k| wave(lib, k, g)))
            .collect();
        std::thread::Builder::new()
            .name("luma-clicks".into())
            .spawn(move || {
                while let Ok(i) = rx.recv() {
                    // Synchronous playback on this worker keeps the data valid until return.
                    let data = &banks[i];
                    unsafe {
                        let _ = PlaySoundW(
                            PCWSTR(data.as_ptr().cast()),
                            None,
                            SND_MEMORY | SND_NODEFAULT | SND_SYNC,
                        );
                    }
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
#[cfg(test)]
pub(super) fn test_waveforms(lib: &EffectLib) {
    for kind in 0..3 {
        let data = wave(lib, kind, 0.46);
        assert_eq!(data.len(), 44 + 2 * SAMPLES as usize);
        assert_eq!(&data[..4], b"RIFF");
        let pcm = data[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| i16::from_le_bytes(*p).unsigned_abs())
            .collect::<Vec<_>>();
        assert_eq!(pcm[0], 0);
        assert_eq!(pcm[pcm.len() - 1], 0);
        assert!((5000..16000).contains(pcm.iter().max().unwrap()));
    }
}
#[cfg(test)]
#[test]
fn avoids_background_noise() {
    assert_eq!(sound(Act::Desktop), None);
    assert_eq!(sound(Act::Move(Finder)), None);
    assert_eq!(sound(Act::Toggle(Toggle::Motion)), Some(1));
    assert_eq!(sound(Act::Close(Settings)), Some(2));
    assert_eq!(sound(Act::Accept), Some(0));
}
