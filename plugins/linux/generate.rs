//! Sample the same Rust functions as the Windows libraries. Linux plugins are
//! data-only so no architecture-dependent downloaded code is loaded by Luma.
use std::{fs, path::PathBuf};

fn main() {
    let out = PathBuf::from(std::env::args_os().nth(1).expect("output directory"));
    fs::create_dir_all(&out).unwrap();
    let curves: [(&str, u8, u16, extern "C" fn(u32, f32) -> f32); 4] = [
        ("Animations", 3, 513, animations::luma_curve_v1),
        ("Windows", 4, 513, windows::luma_curve_v1),
        ("Jelly", 5, 1025, jelly::luma_curve_v1),
        ("Clicks", 3, 1536, clicks::luma_curve_v1),
    ];
    for (i, (name, tracks, samples, curve)) in curves.into_iter().enumerate() {
        let mut buf = b"LUMA\x01".to_vec();
        buf.extend([i as u8 + 1, tracks]);
        buf.extend(samples.to_le_bytes());
        for track in 0..tracks {
            for j in 0..samples {
                let v = curve(track as u32, j as f32 / (samples - 1) as f32);
                assert!(v.is_finite() && v.abs() < 2.);
                buf.extend(v.to_le_bytes());
            }
        }
        fs::write(out.join(format!("Luma{name}.luma")), buf).unwrap();
    }
}
