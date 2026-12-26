//! Monitors are the source of truth. Only a released slider queues a write.
//! A slow DDC/CI bus must never block the message pump or receive every drag event.
use super::*;
use std::{collections::BTreeMap, thread::JoinHandle};
#[cfg_attr(target_os = "linux", path = "../../linux/monitors.rs")]
mod hardware;
type Requests = BTreeMap<String, u8>;

struct Scale {
    min: u32,
    current: u32,
    max: u32,
}
impl Scale {
    fn new(min: u32, current: u32, max: u32) -> Option<Self> {
        (min < max && max <= 65535 && (min..=max).contains(&current)).then_some(Self {
            min,
            current,
            max,
        })
    }
    fn pct(&self) -> u8 {
        let span = self.max - self.min;
        (((self.current - self.min) * 100 + span / 2) / span) as u8
    }
    fn raw(&self, pct: u8) -> u32 {
        self.min + ((self.max - self.min) * pct.min(100) as u32 + 50) / 100
    }
}

#[cfg(any(windows, test))]
fn matches_panel(key: &str, id: &str) -> bool {
    let id = id
        .rsplit_once('_')
        .filter(|(_, suffix)| suffix.parse::<u32>().is_ok())
        .map_or(id, |(name, _)| name);
    !key.is_empty() && id.eq_ignore_ascii_case(key)
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Reading {
    key: String,
    pub display: usize,
    pub value: Option<u8>,
    pub protocol: &'static str,
    pub failed: bool,
}

#[derive(Default)]
pub(crate) struct Brightness {
    pub monitors: Vec<Reading>,
    pending: Requests,
    job: Option<JoinHandle<Vec<Reading>>>,
    stale: bool,
    last: Option<Instant>,
    shown: bool,
}
impl Brightness {
    pub fn average(&self) -> Option<f32> {
        let mut sum = 0u32;
        let mut count = 0;
        for n in self.monitors.iter().filter_map(|r| r.value) {
            sum += n as u32;
            count += 1;
        }
        (count > 0).then(|| sum as f32 / (100 * count) as f32)
    }
    pub fn request(&mut self, slot: Option<usize>, v: f32) {
        let pct = (v.clamp(0., 1.) * 100.).round() as u8;
        for (i, r) in self.monitors.iter_mut().enumerate() {
            if r.value.is_some() && slot.is_none_or(|j| j == i) {
                self.pending.insert(r.key.clone(), pct);
                r.value = Some(pct);
                r.failed = false;
            }
        }
    }
    pub fn loading(&self) -> bool {
        self.last.is_none() || self.job.is_some()
    }
    pub fn reset(&mut self) {
        self.monitors.clear();
        self.stale = self.job.is_some();
        self.pending.clear();
        self.last = None;
        self.shown = false;
    }
    fn poll(&mut self, visible: bool, dragging: bool) -> bool {
        let mut changed = false;
        if !dragging && self.job.as_ref().is_some_and(|t| t.is_finished()) {
            let mut rows = self.job.take().unwrap().join().unwrap_or_default();
            if std::mem::take(&mut self.stale) {
                // A monitor was added or removed while this worker was running.
                // Do not reuse a previous display index or start concurrent I/O.
                return true;
            }
            for row in &mut rows {
                if let Some(&v) = self.pending.get(&row.key) {
                    row.value = Some(v);
                    row.failed = false;
                }
            }
            changed = self.monitors != rows || self.last.is_none();
            self.monitors = rows;
            self.last = Some(Instant::now());
        }
        let due = visible
            && !dragging
            && (!self.shown || self.last.is_none_or(|t| t.elapsed().as_secs() >= 5));
        self.shown = visible;
        if self.job.is_none() && (!self.pending.is_empty() || due) {
            let pending = std::mem::take(&mut self.pending);
            self.job = std::thread::Builder::new()
                .name("luma-brightness".into())
                .spawn(move || hardware::scan(&pending, false))
                .ok();
            if self.job.is_none() {
                self.last = Some(Instant::now());
                self.monitors.clear();
                changed = true;
            }
        }
        changed
    }
}
impl State {
    pub fn brightness_update(&mut self) -> bool {
        #[cfg(windows)]
        if TESTING.get() {
            return false;
        }
        if self.demo {
            return false;
        }
        let visible = self.panel == Panel::Center
            || (matches!(self.settings.page, Page::Display | Page::Access)
                && self.win(Settings).is_some_and(|v| !v.minimized));
        let dragging = self
            .pressed
            .as_ref()
            .is_some_and(|p| matches!(p.hit.act, Act::Slide(Slide::Brightness(_))));
        self.brightness.poll(visible, dragging)
    }
}
pub(crate) fn probe(state: &mut State) -> String {
    let mut report = String::new();
    let result = std::thread::spawn(|| hardware::scan(&Requests::new(), true))
        .join()
        .unwrap_or_default();
    state.brightness.monitors = result;
    state.brightness.last = Some(Instant::now());
    for m in &state.brightness.monitors {
        let value = m
            .value
            .map(|v| format!("{v}%"))
            .unwrap_or_else(|| "unavailable".into());
        report += &format!(
            "Display {}  {}  {}  {}\n",
            m.display + 1,
            m.protocol,
            value,
            if m.failed {
                "provider error"
            } else {
                "read only"
            }
        );
    }
    report
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn monitor_range_and_round_trip() {
        for (min, max) in [(0, 100), (15, 255), (2, 65535)] {
            for pct in 0..=100 {
                let raw = Scale::new(min, min, max).unwrap().raw(pct);
                assert_eq!(Scale::new(min, raw, max).unwrap().pct(), pct);
            }
        }
        assert!(Scale::new(0, 0, 0).is_none());
        assert!(Scale::new(0, 102, 100).is_none());
        assert!(Scale::new(15, 12, 255).is_none());
        assert!(Scale::new(0, 10, u32::MAX).is_none());
    }
    #[test]
    fn wmi_matches_instance_not_just_model() {
        assert!(matches_panel(r"DISPLAY\abc\panel", r"DISPLAY\ABC\PANEL_0"));
        assert!(!matches_panel(
            r"DISPLAY\abc\panel",
            r"DISPLAY\abc\panel2_0"
        ));
    }
    #[test]
    fn ignore_inflight_read_on_monitor_change() {
        let mut b = Brightness {
            job: Some(std::thread::spawn(|| {
                vec![Reading {
                    key: "removed".into(),
                    display: 0,
                    value: Some(50),
                    protocol: "test",
                    failed: false,
                }]
            })),
            ..Default::default()
        };
        b.reset();
        while !b.job.as_ref().unwrap().is_finished() {
            std::thread::yield_now();
        }
        assert!(b.poll(false, false));
        assert!(b.monitors.is_empty() && b.last.is_none());
    }

    #[test]
    fn settings_and_quick_panel_use_hardware_not_saved_dim() {
        let mut s = crate::showcase::fixture();
        s.pref = serde_json::from_str(r#"{"dim":0.35,"scale":1.2}"#).unwrap();
        assert_eq!(s.pref.scale, 1.2);
        assert!(s.brightness.pending.is_empty());
        s.brightness.monitors.push(Reading {
            display: 0,
            key: "display".into(),
            value: Some(84),
            protocol: "test",
            failed: false,
        });
        s.commit_slider(Slide::Brightness(Some(0)), 0.164);
        assert_eq!(s.brightness.pending.get("display"), Some(&16));
        s.panel = Panel::Center;
        s.commit_slider(Slide::Brightness(None), 0.30);
        assert_eq!(s.brightness.pending.get("display"), Some(&30));
        assert!(!serde_json::to_string(&s.pref).unwrap().contains("\"dim\""));
    }
    #[test]
    fn released_target_only_and_latest_value_wins() {
        let mut b = Brightness::default();
        for (i, value) in [Some(60), Some(80), None].into_iter().enumerate() {
            b.monitors.push(Reading {
                display: i,
                key: i.to_string(),
                value,
                protocol: "test",
                failed: false,
            });
        }
        assert_eq!(b.average(), Some(0.7));
        assert!(b.pending.is_empty());
        b.request(Some(1), 0.28);
        assert_eq!(b.pending, Requests::from([("1".into(), 28)]));
        b.request(None, 0.2);
        b.request(Some(1), 0.9);
        assert_eq!(
            b.pending,
            Requests::from([("0".into(), 20), ("1".into(), 90)])
        );
        b.reset();
        assert!(b.pending.is_empty());
    }
}
