//! Short synthetic button impulses. No sound files, Win32 calls or global state.
#![crate_type = "cdylib"]
#[unsafe(no_mangle)]
pub extern "C" fn luma_curve_v1(kind: u32, t: f32) -> f32 {
    let (body, tap, tail) = match kind {
        1 => (780., 2090., 510.),
        2 => (490., 1490., 320.),
        _ => (630., 1720., 410.),
    };
    let t = t.clamp(0., 1.);
    let seconds = t * 0.064;
    let phase = std::f32::consts::TAU * seconds;
    let attack = 1. - (-seconds * 4200.).exp();
    let contact = 0.37 * (tap * phase).sin() * (-seconds * 630.).exp();
    let wood = 0.66 * (body * phase * (1. - 0.22 * t)).sin() * (-seconds * 165.).exp();
    let release = (seconds - 0.006).max(0.);
    let rebound = 0.21 * (tail * std::f32::consts::TAU * release).sin() * (-release * 145.).exp();
    (contact + wood + rebound) * attack * (1. - t)
}
