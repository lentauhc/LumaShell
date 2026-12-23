//! Luma motion plugin ABI 1. No allocation, callbacks, I/O or global state.
#![crate_type = "cdylib"]
#[unsafe(no_mangle)]
pub extern "C" fn luma_curve_v1(kind: u32, t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    match kind {
        // Fast start, soft landing for horizontal transitions.
        0 => 1. - (1. - t).powi(4),
        // Small, damped overshoot for hover and launcher entry.
        1 => 1. + (t - 1.).powi(2) * (2.45 * (t - 1.) + 1.45),
        // Smooth deceleration when the pointer leaves an icon.
        _ => t * t * (3. - 2. * t),
    }
}
