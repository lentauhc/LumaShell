use super::*;
use crate::now_playing::{MUSIC_WIDGET, STYLES};
impl Ui<'_> {
    pub(super) fn widgets(&self) {
        let s = self.s;
        if !s.pref.widgets.contains(&true)
            && !s.pref.music_widget
            && !s.addons.on(crate::addons::WEATHER)
        {
            return;
        }
        let area = s.work_area().inset(12.);
        let size = 166.;
        let mut n = 0usize;
        for (i, &on) in s.pref.widgets.iter().enumerate() {
            if !on {
                continue;
            }
            let b = if let Some([x, y]) = s.pref.widget_pos[i] {
                area.sub(x * (area.w - size), y * (area.h - size), size, size)
            } else {
                area.sub(
                    (n % 2) as f32 * (size + 15.),
                    (n / 2) as f32 * (size + 15.),
                    size,
                    size,
                )
            };
            n += 1;
            self.widget(i, b, true);
            self.region(b, Act::Widget(i));
        }
        if s.addons.on(crate::addons::WEATHER) {
            let (width, height) = match s.pref.weather_look.layout {
                0 => (212., 104.),
                2 => (294., 198.),
                _ => (244., 158.),
            };
            let (w, h) = (area.w.min(width), area.h.min(height));
            let (x, y) = s
                .pref
                .weather_pos
                .map(|[a, b]| {
                    (
                        a.clamp(0., 1.) * (area.w - w),
                        b.clamp(0., 1.) * (area.h - h),
                    )
                })
                .unwrap_or_else(|| {
                    let below = n.div_ceil(2) as f32 * (size + 15.);
                    let music = if s.pref.music_widget {
                        STYLES[s.pref.music_style.min(STYLES.len() - 1)].3 + 15.
                    } else {
                        0.
                    };
                    if below + music + h <= area.h {
                        (0., below + music)
                    } else {
                        ((area.w - w).clamp(0., 416.), 0.)
                    }
                });
            let b = area.sub(x, y, w, h);
            self.weather(b);
            self.region(b, Act::Widget(crate::addons::WEATHER_WIDGET));
        }
        if s.pref.music_widget {
            let i = s.pref.music_style.min(STYLES.len() - 1);
            let (_, _, w, h) = STYLES[i];
            let k = (area.w / w).min(area.h / h).clamp(0.1, 1.);
            let (w, h) = (w * k, h * k);
            let (x, y) = if let Some([x, y]) = s.pref.music_pos {
                (x * (area.w - w), y * (area.h - h))
            } else {
                let below = n.div_ceil(2) as f32 * (size + 15.);
                if below + h > area.h && area.w >= 2. * (size + 15.) + w {
                    (2. * (size + 15.), 0.)
                } else {
                    (0., below.min(area.h - h))
                }
            };
            let b = area.sub(x, y, w, h);
            self.region(b, Act::Widget(MUSIC_WIDGET));
            self.music(b, i, true);
        }
    }
    pub(super) fn widget(&self, i: usize, b: Rect, desktop: bool) {
        let c = self.c;
        let p = &self.p;
        let s = self.s;
        let d = b.w;
        let rad = d * 0.155;
        c.shadow(b, rad, 16., 5., 0.19);
        let col = if i == 0 {
            rgb(0x16171b)
        } else {
            p.choose(0xf9f9fc, 0x212126)
        };
        if !self.liquid(Surface::Widget, s.screen, b, rad, i == 0 || self.p.dark) {
            if desktop {
                self.art
                    .glass(c, s.screen, b, rad, col.a(1. - s.pref.glass * 0.18), 0.88);
            } else {
                c.round(b, rad, col.a(0.88));
            }
            c.rim(b.inset(0.65), rad - 0.65, WHITE.a(0.25), 1.1);
        }
        if self.hot(Act::Widget(i)) && desktop {
            c.rim(b, rad, WHITE.a(0.65), 1.4);
        }
        match i {
            0 => {
                for n in 0..60 {
                    let (sin, cos) = (n as f32 / 60. * std::f32::consts::TAU).sin_cos();
                    let at = |radius: f32| pt(b.cx() + sin * radius * d, b.cy() - cos * radius * d);
                    if n % 5 == 0 {
                        let q = at(0.395);
                        c.ctr(
                            &(if n == 0 { 12 } else { n / 5 }).to_string(),
                            r(q.x - 12., q.y - 10., 24., 20.),
                            d * 0.098,
                            WHITE,
                        );
                    } else {
                        c.line(at(0.45), at(0.434), WHITE.a(0.48), 1.05);
                    }
                }
                let time = s.time;
                let m = time.m as f32;
                let h = time.h as f32 + m / 60.;
                for (v, len, w, col) in [
                    (h / 12., 0.22, 4.2, WHITE),
                    (m / 60., 0.32, 3.1, WHITE),
                    (time.s as f32 / 60., 0.435, 1.3, rgb(0xff9e0c)),
                ] {
                    let (sn, cs) = (v * std::f32::consts::TAU).sin_cos();
                    let end = pt(b.cx() + sn * d * len, b.cy() - cs * d * len);
                    c.line(pt(b.cx() - sn * 9., b.cy() + cs * 9.), end, col, w);
                    c.dot(end.x, end.y, w * 0.5, col);
                }
                c.dot(b.cx(), b.cy(), 3., rgb(0xff9e0c));
            }
            1 => {
                let day = s.time.day;
                let red = rgb(0xff414c);
                c.strong(
                    &day.mon(s.en()).to_uppercase(),
                    b.sub(13., d * 0.046, d - 27., d * 0.134),
                    d * 0.079,
                    red,
                );
                let grid = b.pad(10., 0.);
                let step = grid.w / 7.;
                let height = d * 0.110;
                for i in 0..7 {
                    let letter = days(s.en())[i].chars().next().unwrap().to_string();
                    c.ctr(
                        &letter,
                        grid.sub(i as f32 * step, d * 0.178, step, height),
                        d * 0.063,
                        p.sub,
                    );
                }
                for i in 0..42 {
                    let date = day.grid(i);
                    if date.m != day.m {
                        continue;
                    }
                    let z = grid.sub(
                        (i % 7) as f32 * step,
                        d * 0.284 + (i / 7) as f32 * height,
                        step,
                        height,
                    );
                    if date == day {
                        c.round(z.sq(height), height / 2., red);
                    }
                    c.ctr(
                        &date.d.to_string(),
                        z,
                        d * 0.072,
                        if date == day {
                            WHITE
                        } else if i % 7 > 4 {
                            p.sub
                        } else {
                            p.ink
                        },
                    );
                }
            }
            2 => {
                let count = s.pref.todos.iter().filter(|v| !v.done).count();
                c.strong(
                    &count.to_string(),
                    b.sub(15., 5., d - 30., d * 0.29),
                    d * 0.24,
                    p.tint,
                );
                c.sym("\u{e8fd}", b.sub(d - 49., 14., 34., 34.), 23., p.tint);
                c.strong(
                    Reminders.title(s.en()),
                    b.sub(15., d * 0.322, d - 28., 23.),
                    d * 0.087,
                    p.tint,
                );
                for (j, v) in s.pref.todos.iter().filter(|v| !v.done).take(3).enumerate() {
                    let z = b.sub(15., d * 0.502 + j as f32 * (d * 0.14), d - 28., d * 0.14);
                    c.rim(z.sub(0., z.h / 2. - 4., 8., 8.), 4., p.sub, 1.);
                    c.txt(&v.text, z.sub(15., 0., z.w - 15., z.h), d * 0.079, p.ink);
                }
                if count == 0 {
                    c.txt(
                        self.t("Нет задач", "All done"),
                        b.sub(15., d * 0.52, d - 28., 23.),
                        14.,
                        p.sub,
                    );
                }
            }
            _ => {
                let n = s.status.battery.unwrap_or(0);
                let level = s
                    .status
                    .battery
                    .map(|v| format!("{v}%"))
                    .unwrap_or_else(|| self.t("Сеть", "AC").into());
                let ring = b.sub(15., 13., d * 0.44, d * 0.44);
                c.rim(ring, d, p.inset, 6.);
                let at = |j: i32| {
                    let (sn, cs) = (j as f32 * std::f32::consts::TAU / 100.).sin_cos();
                    pt(ring.cx() + sn * ring.w / 2., ring.cy() - cs * ring.h / 2.)
                };
                let col = if n < 20 { rgb(0xff4b45) } else { rgb(0x2bd164) };
                for j in 0..n as i32 {
                    let a = at(j);
                    c.line(a, at(j + 1), col, 6.);
                    c.dot(a.x, a.y, 3., col);
                }
                c.sym("\u{e7f4}", ring, 29., p.ink);
                if s.status.ac {
                    c.sym("\u{e945}", b.sub(d - 49., 16., 32., 33.), 22., col);
                }
                c.strong(
                    &level,
                    b.sub(15., d * 0.565, d - 30., d * 0.255),
                    d * 0.19,
                    p.ink,
                );
                c.txt(
                    if s.status.battery.is_none() {
                        self.t("Без батареи", "No battery")
                    } else if s.status.ac {
                        self.t("От сети", "AC power")
                    } else {
                        self.t("От батареи", "On battery")
                    },
                    b.sub(16., d * 0.80, d - 30., d * 0.136),
                    d * 0.084,
                    p.sub,
                );
            }
        }
    }
}
