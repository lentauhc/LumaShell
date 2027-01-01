//! Requests are made only for an explicitly submitted place. No IP location.
use super::*;
use serde::Deserialize;
use std::thread::JoinHandle;
#[derive(Default)]
pub struct Forecast {
    pub report: Option<Report>,
    pub failure: Option<Failure>,
    pub requested: String,
    last: Option<Instant>,
    job: Option<JoinHandle<Result<Report, Failure>>>,
}
#[derive(PartialEq, Debug, Copy, Clone)]
pub enum Failure {
    Unknown,
    Offline,
}
#[derive(Deserialize)]
struct Location {
    name: String,
    country_code: Option<String>,
    latitude: f64,
    longitude: f64,
}
#[derive(Deserialize)]
struct Places {
    #[serde(default)]
    results: Vec<Location>,
}
#[derive(Deserialize)]
struct Conditions {
    current: Current,
}
#[derive(Deserialize)]
pub struct Current {
    pub temperature_2m: f32,
    pub apparent_temperature: f32,
    pub weather_code: u8,
    pub wind_speed_10m: f32,
    pub relative_humidity_2m: u8,
    pub wind_gusts_10m: f32,
    pub is_day: u8,
}
pub struct Report {
    pub place: String,
    pub now: Current,
}
fn encode(city: &str) -> String {
    let mut query = String::new();
    for b in city.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
            query.push(b as char)
        } else {
            use std::fmt::Write;
            let _ = write!(query, "%{b:02X}");
        }
    }
    query
}
fn get(host: &str, path: &str) -> Result<Vec<u8>, Failure> {
    #[cfg(windows)]
    {
        crate::host::session::updates::get(host, path, 65536).ok_or(Failure::Offline)
    }
    #[cfg(target_os = "linux")]
    {
        let output = std::process::Command::new("/usr/bin/curl")
            .args([
                "--disable",
                "--fail",
                "--silent",
                "--max-time",
                "12",
                "--max-filesize",
                "65536",
                "--proto",
                "=https",
                &format!("https://{host}{path}"),
            ])
            .output()
            .map_err(|_| Failure::Offline)?;
        output
            .status
            .success()
            .then_some(output.stdout)
            .ok_or(Failure::Offline)
    }
}
fn fetch(city: &str, en: bool) -> Result<Report, Failure> {
    let url = format!(
        "/v1/search?name={}&count=1&language={}&format=json",
        encode(city),
        if en { "en" } else { "ru" }
    );
    let places: Places = serde_json::from_slice(&get("geocoding-api.open-meteo.com", &url)?)
        .map_err(|_| Failure::Offline)?;
    let loc = places.results.into_iter().next().ok_or(Failure::Unknown)?;
    if loc.latitude.abs() > 90. || loc.longitude.abs() > 180. {
        return Err(Failure::Unknown);
    }
    let query = format!(
        "/v1/forecast?latitude={:.4}&longitude={:.4}&current=temperature_2m,apparent_temperature,weather_code,wind_speed_10m,relative_humidity_2m,wind_gusts_10m,is_day&wind_speed_unit=ms",
        loc.latitude, loc.longitude
    );
    let out: Conditions = serde_json::from_slice(&get("api.open-meteo.com", &query)?)
        .map_err(|_| Failure::Offline)?;
    let place = match loc.country_code {
        Some(country) => format!("{}, {}", loc.name, country),
        None => loc.name,
    };
    Ok(Report {
        place,
        now: out.current,
    })
}
impl Forecast {
    pub fn tick(&mut self, city: &str, en: bool, minutes: u64) -> bool {
        let mut changed = false;
        if self.job.as_ref().is_some_and(|j| j.is_finished()) {
            let job = self.job.take().unwrap();
            if self.requested == city {
                match job.join().unwrap_or(Err(Failure::Offline)) {
                    Ok(report) => {
                        self.report = Some(report);
                        self.failure = None;
                    }
                    Err(error) => self.failure = Some(error),
                }
                self.last = Some(Instant::now());
            }
            changed = true;
        }
        if self.requested != city {
            self.report = None;
            self.failure = None;
            self.last = None;
        }
        let retry = if self.failure == Some(Failure::Offline) {
            300
        } else {
            minutes * 60
        };
        if self.job.is_none()
            && !city.trim().is_empty()
            && self.last.is_none_or(|t| t.elapsed().as_secs() >= retry)
        {
            self.requested = city.to_owned();
            let q = self.requested.clone();
            self.job = std::thread::Builder::new()
                .name("luma-weather".into())
                .spawn(move || fetch(&q, en))
                .ok();
            if self.job.is_none() {
                self.failure = Some(Failure::Offline);
                self.last = Some(Instant::now())
            }
            changed = true;
        }
        changed
    }
}
impl State {
    pub fn set_city(&mut self) {
        if !self.addons.on(WEATHER) {
            return;
        }
        let q = self.addons.city.trim().to_owned();
        if !q.is_empty() && q.chars().count() < 2 {
            self.notify(self.t("Введите название города", "Enter a city name"), None);
            return;
        }
        if q != self.pref.weather_city {
            self.addons.weather.report = None;
            self.addons.weather.failure = None;
        }
        self.pref.weather_city = q;
        self.addons.weather.last = None;
        self.work.editor = Default::default();
        self.mark();
        self.effects.push(Effect::DesktopChanged);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn city_is_one_query_parameter() {
        assert_eq!(encode("Я &é#"), "%D0%AF%20%26%C3%A9%23");
        assert!(!Forecast::default().tick("", false, 30));
    }
    #[test]
    #[ignore = "calls the public forecast and geocoding APIs"]
    fn live_weather() {
        for (q, en) in [("Helsinki", true), ("Берлин", false)] {
            let r = fetch(q, en).unwrap();
            assert!(r.place.starts_with(q));
            assert!((-100.0..80.).contains(&r.now.temperature_2m));
            assert!(r.now.wind_speed_10m >= 0.);
        }
    }
}
