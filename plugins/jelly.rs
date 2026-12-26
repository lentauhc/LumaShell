//! A soft sheet pulled along its top edge. Row weights and step response
//! for three underdamped springs, sampled independently of the frame rate.
#![crate_type = "cdylib"]
#[unsafe(no_mangle)]
pub extern "C" fn luma_curve_v1(track: u32, t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    match track {
        0 => t * t * (2.65 - 1.65 * t),
        1 => t * (0.48 + 0.52 * t),
        _ => {
            let (decay, frequency) = match track {
                2 => (18., 20.),
                3 => (12., 18.),
                _ => (8.8, 16.),
            };
            let (sin, cos) = (frequency * t).sin_cos();
            (-decay * t).exp() * (cos + decay / frequency * sin)
        }
    }
}
