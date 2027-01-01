use super::*;
use crate::addons::{CLIP, Command as Cmd, DYNAMIC, IslandEvent as Event, PER_PAGE, Pack};
use crate::now_playing::Transport;

impl Ui<'_> {
    fn island_button(&self, b: Rect, text: &str, cmd: Cmd, color: Color) {
        let a = Act::Island(cmd);
        let c = self.c;
        c.round(
            b,
            b.h * 0.5,
            WHITE.a(if self.over(b, a) { 0.19 } else { 0.09 }),
        );
        c.ctr(text, b, 12.5, color);
        self.region(b, a);
    }
    fn island_history(&self, b: Rect) {
        let i = &self.s.addons.island;
        let Some(Pack::ClipboardIsland { accent, .. }) = self.s.addons.packs[CLIP] else {
            return;
        };
        let c = self.c;
        let ink = rgb(accent);
        c.strong(
            self.t("Буфер обмена", "Clipboard"),
            b.sub(20., 10., b.w - 162., 32.),
            15.,
            WHITE,
        );
        self.island_button(
            b.sub(b.w - 135., 13., 81., 26.),
            self.t("Очистить", "Clear"),
            Cmd::Clear,
            ink,
        );
        self.island_button(b.sub(b.w - 45., 13., 26., 26.), "×", Cmd::Toggle, WHITE);
        let start = i.page * PER_PAGE;
        let total = i.entries.len();
        if total == 0 {
            c.ctr(
                self.t("Скопируйте текст", "Copy some text"),
                b.row(65., 26.),
                16.,
                WHITE,
            );
            c.ctr(
                self.t(
                    "История хранится до выхода из Luma",
                    "History lasts until you quit Luma",
                ),
                b.row(96., 22.),
                13.,
                WHITE.a(0.63),
            );
        }
        for (row, (id, text)) in i.entries.iter().skip(start).take(PER_PAGE).enumerate() {
            let z = b.sub(12., 49. + row as f32 * 42., b.w - 24., 38.);
            let a = Act::Island(Cmd::Copy(*id));
            c.round(z, 12., WHITE.a(if self.over(z, a) { 0.16 } else { 0.07 }));
            c.ctr(
                &(start + row + 1).to_string(),
                z.sub(0., 0., 36., z.h),
                12.,
                ink,
            );
            let line: String = text
                .chars()
                .take(110)
                .map(|ch| if ch.is_control() { ' ' } else { ch })
                .collect();
            c.private_txt(&line, z.sub(37., 0., z.w - 80., z.h), 13., WHITE);
            self.region(z, a);
            self.island_button(
                z.sub(z.w - 31., 7., 24., 24.),
                "×",
                Cmd::Remove(*id),
                WHITE.a(0.7),
            );
        }
        let footer = 54. + 42. * total.saturating_sub(start).clamp(2, PER_PAGE) as f32;
        self.island_button(
            b.sub(16., footer, 101., 28.),
            self.t("К плееру", "Player"),
            Cmd::History,
            ink,
        );
        c.ctr(
            &format!("{} / {}", i.page + 1, total.div_ceil(PER_PAGE).max(1)),
            b.row(footer, 28.),
            12.,
            WHITE.a(0.67),
        );
        if start > 0 {
            self.island_button(b.sub(b.w - 84., footer, 28., 28.), "‹", Cmd::Prev, WHITE)
        }
        if start + PER_PAGE < total {
            self.island_button(b.sub(b.w - 50., footer, 28., 28.), "›", Cmd::Next, WHITE)
        }
    }
    fn island_player(&self, b: Rect, accent: Color) {
        let c = self.c;
        let s = self.s;
        let t = &s.track;
        self.cover_art(b.sub(16., 15., 55., 55.), 12.);
        let title = if t.available {
            &t.title
        } else {
            self.t("Музыка", "Music")
        };
        c.strong(title, b.sub(85., 19., b.w - 168., 22.), 15., WHITE);
        c.txt(
            if t.available {
                &t.artist
            } else {
                self.t("Открыть плеер", "Open player")
            },
            b.sub(85., 42., b.w - 168., 19.),
            12.5,
            WHITE.a(0.63),
        );
        self.region(b.sub(16., 14., b.w - 96., 56.), Act::App(Music));
        let gear = b.sub(b.w - 75., 14., 26., 26.);
        let look = Act::Page(Page::PluginLook(Accessory::Island));
        c.round(
            gear,
            13.,
            WHITE.a(if self.over(gear, look) { 0.19 } else { 0.09 }),
        );
        c.sym("\u{e713}", gear, 14., WHITE.a(0.9));
        self.region(gear, look);
        self.island_button(
            b.sub(b.w - 42., 14., 26., 26.),
            "×",
            Cmd::Toggle,
            WHITE.a(0.85),
        );
        let rail = b.sub(20., 85., b.w - 40., 4.);
        c.round(rail, 2., WHITE.a(0.2));
        if t.duration > 0 {
            let fraction = (t.elapsed as f32 / t.duration as f32).clamp(0., 1.);
            c.round(rail.sub(0., 0., rail.w * fraction, 4.), 2., accent);
            if t.seekable {
                c.dot(rail.x + rail.w * fraction, rail.cy(), 4., WHITE);
                self.region(rail.pad(0., -8.), Act::Slide(Slide::Seek(t.item)));
            }
        }
        let origin = if s.addons.on(CLIP) { 0.31 } else { 0.5 };
        for (ix, (icon, verb)) in [
            ("\u{e892}", Transport::Prev),
            (
                if t.playing { "\u{e769}" } else { "\u{e768}" },
                Transport::Toggle,
            ),
            ("\u{e893}", Transport::Next),
        ]
        .into_iter()
        .enumerate()
        {
            let a = Act::Media(verb);
            let z = b.sub(b.w * origin + (ix as f32 - 1.) * 50. - 21., 103., 42., 42.);
            let enabled = t.supports(verb);
            if enabled {
                self.region(z, a)
            }
            if ix == 1 || self.over(z, a) {
                c.round(z, 21., WHITE.a(if self.over(z, a) { 0.24 } else { 0.13 }))
            }
            c.sym(
                icon,
                z,
                if ix == 1 { 19. } else { 15. },
                if enabled { WHITE } else { WHITE.a(0.29) },
            );
        }
        if s.addons.on(CLIP) {
            self.island_button(
                b.sub(b.w - 140., 107., 122., 34.),
                self.t("Буфер обмена", "Clipboard"),
                Cmd::History,
                rgb(0xbfcafa),
            );
        }
    }
    fn island_event(&self, b: Rect, event: Event, accent: Color) {
        let c = self.c;
        let st = &self.s.status;
        let (glyph, label, value) = match event {
            Event::Power => (
                "\u{e83f}",
                if st.ac {
                    self.t("От сети", "AC power")
                } else {
                    self.t("От батареи", "On battery")
                },
                st.battery.map(|n| format!("{n}%")).unwrap_or_default(),
            ),
            Event::Network => (
                "\u{e701}",
                self.t("Сеть", "Network"),
                if st.online {
                    self.t("В сети", "Online")
                } else {
                    self.t("Нет сети", "Offline")
                }
                .into(),
            ),
            Event::Volume => (
                "\u{e767}",
                self.t("Громкость", "Volume"),
                if st.muted {
                    self.t("Без звука", "Muted").into()
                } else {
                    format!("{:.0}%", st.sound * 100.)
                },
            ),
            Event::Attention(id, pid) => {
                let Some(task) = self.s.tasks.iter().find(|t| t.hwnd == id && t.pid == pid) else {
                    c.ctr(self.t("Уведомление", "Notification"), b, 14., WHITE);
                    return;
                };
                let name = self
                    .s
                    .task_link(id)
                    .map(|i| self.s.programs[i].name.as_str())
                    .or_else(|| std::path::Path::new(&task.file).file_stem()?.to_str())
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| self.t("Приложение", "Application"));
                c.sym("\u{e91c}", b.sub(12., 0., 32., b.h), 18., accent);
                c.strong(name, b.sub(52., 8., b.w - 73., 20.), 14., WHITE);
                c.txt(
                    self.t("Требует внимания", "Needs attention"),
                    b.sub(52., 28., b.w - 73., 18.),
                    12.,
                    WHITE.a(0.7),
                );
                self.region(b, Act::Task(id));
                return;
            }
            Event::Song => {
                self.cover_art(b.sub(12., 9., 38., 38.), 9.);
                c.strong(
                    &self.s.track.title,
                    b.sub(62., 8., b.w - 85., 20.),
                    14.,
                    WHITE,
                );
                c.txt(
                    &self.s.track.artist,
                    b.sub(62., 28., b.w - 85., 18.),
                    12.,
                    WHITE.a(0.67),
                );
                return;
            }
        };
        if matches!(event, Event::Power) {
            let battery = b.sub(19., b.h * 0.5 - 5., 18., 10.);
            c.rim(battery, 3., accent, 1.4);
            let width = 14. * st.battery.unwrap_or(100) as f32 / 100.;
            c.round(battery.sub(2., 2., width, 6.), 1., accent);
            c.round(battery.sub(19., 3., 1.5, 4.), 0.7, accent);
        } else {
            c.sym(glyph, b.sub(12., 0., 32., b.h), 18., accent);
        }
        c.strong(label, b.sub(49., 0., 130., b.h), 14., WHITE);
        c.right(&value, b.sub(b.w - 124., 0., 100., b.h), 14., accent);
    }
    pub(super) fn island(&self) {
        let s = self.s;
        let Some(Pack::DynamicIsland { accent, bars, .. }) = s.addons.packs[DYNAMIC] else {
            return;
        };
        let look = s.pref.island_look;
        let ink = look.accent(rgb(accent));
        let c = self.c;
        let i = &s.addons.island;
        let w = i.size.x.min(s.screen.w - 8.);
        let y = if s.island_below_menu() { 38. } else { 3. };
        let b = r(s.screen.cx() - w / 2., y, w, i.size.y);
        let radius = 0.5 * b.h.min(56.) * look.rounding;
        // On a layered Windows surface a zero-alpha pixel passes clicks through.
        #[cfg(windows)]
        if look.transparency >= 1. {
            c.round(b, radius, BLACK.a(1. / 255.));
        }
        self.accessory_fill(b, radius, look, [rgb(0x131419), rgb(0x030305)], false);
        let shadow = c.text_shadow.replace(look.shadow());
        self.region(b, Act::Island(Cmd::Toggle));
        c.mask(b, radius, 1.);
        self.clipped(b, || {
            if i.history && b.w > 300. && b.h > 55. {
                self.island_history(b);
            } else if let Some(toast) = &s.toast
                && !i.history
                && b.w > 200.
            {
                self.badge(
                    b.sub(16., 17., 42., 42.),
                    if s.restore.is_some() {
                        "\u{e7a7}"
                    } else {
                        "\u{e91c}"
                    },
                    rgb(0x7561e3),
                );
                let label = if s.restore.is_some() {
                    self.t("Вернуть удалённое", "Restore deleted item")
                } else {
                    toast.app.map(|a| a.title(s.en())).unwrap_or("Luma")
                };
                c.strong(label, b.sub(70., 13., b.w - 90., 22.), 14., WHITE);
                c.txt(
                    &toast.text,
                    b.sub(70., 34., b.w - 89., 26.),
                    13.,
                    WHITE.a(0.73),
                );
                self.region(b, Act::Notice);
            } else if i.open && b.w > 285. && b.h > 54. {
                self.island_player(b, ink);
            } else if let Some(e) = i.event
                && !i.open
                && b.w > 225.
            {
                self.island_event(b, e, ink);
            } else {
                let z = b.centered(b.w, 29.);
                let mini = look.layout == 0;
                let detailed = look.layout == 2;
                if s.track.available {
                    self.cover_art(z.sub(6., 4., 21., 21.), 5.);
                    let right = if s.addons.on(CLIP) { 76. } else { 47. };
                    if !mini {
                        let area = z.sub(35., 0., (b.w - right - 38.).max(1.), 29.);
                        if detailed && !s.track.artist.is_empty() {
                            c.strong(&s.track.title, area.row(0., 15.), 11.5, WHITE);
                            c.txt(&s.track.artist, area.row(14., 13.), 10., WHITE.a(0.8));
                        } else {
                            c.strong(&s.track.title, area, 12., WHITE);
                        }
                    }
                    for (n, amp) in bars.iter().enumerate() {
                        let pulse = if s.track.playing {
                            0.65 + (i.phase * 1.4 + n as f32 * 1.78).cos() * 0.34
                        } else {
                            0.17
                        };
                        let h = 2. + amp * pulse * 16.;
                        c.round(
                            z.sub(z.w - right + 5. + n as f32 * 4., (29. - h) * 0.5, 2.4, h),
                            1.2,
                            ink,
                        );
                    }
                } else {
                    if !mini {
                        let p = pt(z.x + 17., z.cy());
                        c.dot(p.x, p.y, 6., ink.a(0.14));
                        c.dot(p.x, p.y, 3.1, ink);
                    }
                    c.ctr(
                        &s.time.clock(s.pref.time24, false),
                        z.sub(
                            if mini { 4. } else { 23. },
                            0.,
                            if mini { 57. } else { 63. },
                            29.,
                        ),
                        if s.pref.time24 { 13. } else { 11. },
                        WHITE,
                    );
                    if detailed {
                        c.ctr(
                            &s.time.day.short(s.en()),
                            z.sub(84., 0., 88., 29.),
                            12.,
                            ink,
                        );
                    }
                    if !mini && !s.addons.on(CLIP) {
                        let a = z.end() - 16.;
                        c.line(
                            pt(a - 4., z.cy() - 2.),
                            pt(a, z.cy() + 2.),
                            WHITE.a(0.58),
                            1.4,
                        );
                        c.line(
                            pt(a, z.cy() + 2.),
                            pt(a + 4., z.cy() - 2.),
                            WHITE.a(0.58),
                            1.4,
                        );
                    }
                }
                if s.addons.on(CLIP) {
                    let tap = z.sub(z.w - 39., 1., 34., 27.);
                    c.round(tap, 13., WHITE.a(0.13));
                    c.sym("\u{e8c8}", tap, 14., rgb(0xc4cffa));
                    self.region(tap, Act::Island(Cmd::History));
                }
            }
        });
        c.unmask();
        c.text_shadow.set(shadow);
    }
}
