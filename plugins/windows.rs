//! Window motion. Return normalized progress for the transform and opacity tracks.
#![crate_type = "cdylib"]
#[unsafe(no_mangle)]
pub extern "C" fn luma_curve_v1(track: u32, t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    let u = 1. - t;
    match track {
        // A small overshoot at the end of an opening motion.
        0 => 1. - u * u * (2.35 * u - 1.35),
        // Closing starts gently but does not stall just before disappearing.
        1 => t * t * (1.8 - 0.8 * t),
        // Dock transitions decelerate at both ends.
        2 => t * t * t * (10. + t * (6. * t - 15.)),
        // Reveal details first, let the last pixels settle at full opacity.
        _ => 1. - u.powi(4),
    }
}
