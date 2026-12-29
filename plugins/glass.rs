//! Build the data-only Liquid Glass pack with rustc --edition=2024 -O.
//! Its shared premultiplied BGRA lens works in Direct2D and Cairo.
const SIDE: usize = 128;

pub fn pack() -> Vec<u8> {
    let mut out = b"LGLS\x01".to_vec();
    // Transmission, frost, accent, rim strength, and refraction.
    out.extend([228, 90, 15, 225, 160]); // clear
    out.extend([133, 226, 12, 158, 75]); // satin
    out.extend([204, 132, 92, 250, 218]); // prism
    // Cross-section of the curved inner edge, from the rim to the plane.
    out.extend([244, 168, 96, 48, 18, 5]);
    // A two-pixel band through the centre provides straight samples for
    // nine-slice stretching. Falloff and light directions are baked once.
    for y in 0..SIDE {
        for x in 0..SIDE {
            let coord = |v: usize| {
                let d = v as f64 + 0.5 - 64.;
                d.signum() * (d.abs() - 1.).max(0.)
            };
            let (dx, dy) = (coord(x), coord(y));
            let r = (dx * dx + dy * dy).sqrt().max(0.01);
            let d = 63. - r;
            let light = (-0.56 * dx - 0.828 * dy) / r;
            let beam = light.abs().powi(6);
            let line =
                |center: f64, width: f64| (1. - ((d - center) / width).abs()).max(0.).powi(2);
            let sheen = (0.25 + beam * 0.70) * line(2.3, 3.8)
                + (0.04 + 0.17 * beam) * line(6., 11.)
                + 0.085 * line(15., 22.) * light.abs();
            let shade = (0.10 + 0.17 * (1. - beam)) * line(5.8, 6.);
            let a = ((sheen + shade).min(1.) * (d + 0.5).clamp(0., 1.) * 255.).round() as u8;
            let blue = if light > 0. { 1. } else { 0.91 };
            let red = if light > 0. { 0.93 } else { 1. };
            let ch = |t: f64| (t * a as f64 * sheen / (sheen + shade).max(0.001)).round() as u8;
            out.extend([ch(blue), ch(0.97), ch(red), a]);
        }
    }
    out
}
#[cfg(not(test))]
fn main() {
    std::fs::write(
        std::env::args_os().nth(1).expect("output .luma file"),
        pack(),
    )
    .unwrap();
}
