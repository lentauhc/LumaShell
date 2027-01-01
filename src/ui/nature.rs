use super::*;
use crate::addons::{weather::Failure, *};

impl State {
    pub fn weather_label(&self) -> String {
        let w = &self.addons.weather;
        if self.pref.weather_city.is_empty() {
            return self
                .t(
                    "Введите город и нажмите «Обновить».",
                    "Enter a city and select Refresh.",
                )
                .into();
        }
        match w.failure {
            Some(Failure::Unknown) => self.t("Город не найден", "City not found").into(),
            Some(Failure::Offline) if w.report.is_some() => {
                self.t("Данные устарели", "Out of date").into()
            }
            Some(Failure::Offline) => self.t("Погода недоступна", "Weather unavailable").into(),
            None => w
                .report
                .as_ref()
                .map(|r| format!("{} · {:.0} °C · Open-Meteo", r.place, r.now.temperature_2m))
                .unwrap_or_else(|| self.t("Обновление…", "Updating…").into()),
        }
    }
}
impl Ui<'_> {
    pub(super) fn weather(&self, b: Rect) {
        let s = self.s;
        let c = self.c;
        let Some(Pack::WeatherDesktop { sky, .. }) = s.addons.packs[WEATHER] else {
            return;
        };
        let w = &s.addons.weather;
        let now = w.report.as_ref().map(|v| &v.now);
        let code = now.map_or(1, |v| v.weather_code);
        let night = now.is_some_and(|v| v.is_day == 0);
        let palette = if night {
            1
        } else if code >= 51 {
            3
        } else if code >= 3 {
            2
        } else {
            0
        };
        let look = s.pref.weather_look;
        let base = sky[palette].map(rgb);
        let [_, bot] = look.colors(base);
        let alpha = 1. - look.transparency;
        let rad = 24. * look.rounding;
        if alpha > 0. {
            c.shadow(b, rad, 14., 5., 0.19 * alpha);
        }
        self.accessory_fill(b, rad, look, base, true);
        let shadow = c.text_shadow.replace(look.shadow());
        c.mask(b, rad, 1.);
        c.dot(b.end() - 28., b.y + 16., 89., WHITE.a(0.05 * alpha));
        c.dot(b.end() - 32., b.y + 24., 68., WHITE.a(0.06 * alpha));
        if night {
            for (x, y) in [
                (106., 18.),
                (163., 83.),
                (104., 48.),
                (220., 99.),
                (142., 22.),
                (122., 65.),
            ] {
                c.dot(b.x + x, b.y + y, 1.15, WHITE.a(0.63 * alpha))
            }
        }
        let mini = look.layout == 0;
        let mid = pt(b.end() - 47., b.y + if mini { 37. } else { 47. });
        if code < 3 {
            c.dot(mid.x, mid.y, 29., WHITE.a(0.09));
            c.dot(
                mid.x,
                mid.y,
                22.,
                if night { rgb(0xf7f5ec) } else { rgb(0xffdf7b) },
            );
            if night {
                c.dot(mid.x + 9., mid.y - 7., 18., bot)
            }
        }
        if code != 0 {
            let cloud = rgb(0xeff6ff);
            let y = mid.y + 9.;
            c.round(r(mid.x - 41., y - 4., 67., 23.), 11.5, cloud);
            c.dot(mid.x - 13., y - 2., 17., cloud);
            c.dot(mid.x + 6., y + 2., 13., cloud);
            if code >= 51 {
                for j in 0..4 {
                    let x = mid.x - 25. + j as f32 * 12.;
                    if matches!(code, 71..=77 | 85 | 86) {
                        c.dot(x, y + 26., 2., WHITE)
                    } else {
                        c.line(pt(x, y + 23.), pt(x - 3., y + 30.), rgb(0xbdeaff), 2.1)
                    }
                }
            }
        }
        let z = b.pad(17., 0.);
        if let Some(report) = &w.report {
            let data = &report.now;
            c.strong(&report.place, z.sub(0., 12., z.w - 67., 22.), 15., WHITE);
            c.txt(
                &format!("{}°", data.temperature_2m.round() as i32),
                z.row(29., if mini { 48. } else { 62. }),
                if mini { 38. } else { 48. },
                WHITE,
            );
            let label = match code {
                0 => self.t("Ясно", "Clear"),
                1 | 2 => self.t("Малооблачно", "Partly cloudy"),
                3 => self.t("Пасмурно", "Overcast"),
                45 | 48 => self.t("Туман", "Fog"),
                51..=57 => self.t("Морось", "Drizzle"),
                61..=67 | 80..=82 => self.t("Дождь", "Rain"),
                71..=77 | 85 | 86 => self.t("Снег", "Snow"),
                95..=99 => self.t("Гроза", "Thunderstorms"),
                _ => self.t("Облачно", "Cloudy"),
            };
            if !mini {
                c.strong(label, z.row(89., 20.), 14., WHITE);
                c.txt(
                    &format!(
                        "{} {}°  ·  {:.1} {}",
                        self.t("Ощущается", "Feels like"),
                        data.apparent_temperature.round() as i32,
                        data.wind_speed_10m,
                        self.t("м/с", "m/s")
                    ),
                    z.row(110., 18.),
                    12.5,
                    WHITE.a(0.92),
                );
            }
            if look.layout == 2 {
                let band = z.row(135., 33.);
                let metric = |cell: Rect, name: &str, value: String| {
                    c.round(cell, 9., BLACK.a(0.13 * alpha));
                    c.txt(name, cell.pad(9., 0.), 11., WHITE.a(0.85));
                    c.right(&value, cell.pad(9., 0.), 12., WHITE);
                };
                let width = (z.w - 7.) / 2.;
                metric(
                    band.sub(0., 0., width, band.h),
                    self.t("Влажность", "Humidity"),
                    format!("{}%", data.relative_humidity_2m),
                );
                metric(
                    band.sub(width + 7., 0., width, band.h),
                    self.t("Порывы", "Gusts"),
                    format!("{:.1} {}", data.wind_gusts_10m, self.t("м/с", "m/s")),
                );
            }
        } else if mini {
            c.strong(self.t("Погода", "Weather"), z.row(11., 23.), 16., WHITE);
            c.para(
                &s.weather_label(),
                z.sub(0., 33., z.w - 68., 45.),
                11.,
                WHITE,
            );
        } else {
            c.strong(self.t("Погода", "Weather"), z.row(17., 28.), 19., WHITE);
            c.txt(&s.pref.weather_city, z.sub(0., 48., 118., 22.), 14., WHITE);
            c.para(&s.weather_label(), z.row(86., 45.), 13., WHITE);
        }
        let footer = z.row(b.h - 26., 17.);
        if w.failure.is_some() && now.is_some() {
            c.txt(
                &s.weather_label(),
                footer.sub(0., 0., footer.w - 68., 17.),
                10.5,
                WHITE,
            )
        }
        c.right("Open-Meteo", footer, 10.5, WHITE.a(0.84));
        c.unmask();
        c.text_shadow.set(shadow);
    }
    fn glow(&self, pos: Point, hue: Color, halo: Color, pulse: f32) {
        let c = self.c;
        for j in (1..=10).rev() {
            c.dot(pos.x, pos.y, j as f32 * (2.1 + pulse * 0.31), halo.a(0.066))
        }
        for dir in [-1., 1.] {
            c.line(
                pt(pos.x + dir * 2., pos.y - 2.),
                pt(pos.x + dir * (6. + 2. * pulse), pos.y - 6.),
                WHITE.a(0.89),
                3.,
            );
        }
        c.dot(pos.x, pos.y + 1., 4.7, hue);
        c.dot(pos.x, pos.y + 1., 2.6, WHITE);
    }
    pub(super) fn firefly(&self) {
        let a = &self.s.addons;
        let t = a.sprites.time;
        if let Some(Pack::CursorCompanion {
            hue, halo, tail, ..
        }) = a.packs[LIGHT]
        {
            for (j, &point) in a.sprites.trail.iter().enumerate().rev() {
                self.c
                    .dot(point.x, point.y, tail[j] * 4., rgb(hue).a(tail[j] * 0.55))
            }
            self.glow(a.sprites.trail[0], rgb(hue), rgb(halo), (t * 6.).cos());
        }
    }
    pub(super) fn addon_icon(&self, b: Rect, i: usize, glyph: &str) {
        let c = self.c;
        match i {
            DYNAMIC => {
                c.round(b.centered(30., 15.), 7.5, BLACK);
                c.dot(b.cx() - 8., b.cy(), 3., rgb(0x8ce8c2));
                for (j, h) in [4., 8., 5.].into_iter().enumerate() {
                    c.round(
                        r(b.cx() + j as f32 * 3., b.cy() - h / 2., 1.8, h),
                        1.,
                        WHITE,
                    )
                }
            }
            LIGHT => self.glow(b.mid(), rgb(0xffdf6f), rgb(0xffce6f), 0.),
            GRAVITY => {
                c.dot(b.cx() - 6., b.cy() - 6., 5.2, WHITE);
                c.dot(b.cx() + 5., b.cy() + 2., 5.2, WHITE.a(0.72));
                c.round(b.sub(7., 27., 22., 2.), 1., WHITE);
            }
            _ => c.sym(glyph, b, 19., WHITE),
        }
    }
}
