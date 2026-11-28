use super::*;
use crate::search_edit::encode_query_value as encode;
use std::{sync::mpsc, time::Duration};

pub const TAB: i32 = 11;
pub const CITY_BUTTON: i32 = 24;
pub const PICKER_WIDTH: f32 = 366.;
pub const PICKER_HEIGHT: f32 = 286.;
const ROW_TOP: f32 = 89.;
const ROW_HEIGHT: f32 = 42.;

#[derive(Clone, Deserialize, Serialize)]
pub struct City {
    pub name: String,
    #[serde(default)]
    pub admin1: String,
    #[serde(default)]
    pub country: String,
    latitude: f64,
    longitude: f64,
}

impl City {
    fn valid(&self) -> bool {
        !self.name.is_empty()
            && (-90. ..=90.).contains(&self.latitude)
            && (-180. ..=180.).contains(&self.longitude)
    }

    fn region(&self) -> String {
        [&self.admin1, &self.country]
            .into_iter()
            .filter(|text| !text.is_empty() && *text != &self.name)
            .cloned()
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

#[derive(Deserialize)]
struct Current {
    temperature_2m: f64,
    apparent_temperature: Option<f64>,
    weather_code: u8,
}

#[derive(Deserialize)]
struct Daily {
    time: Vec<String>,
    weather_code: Vec<Option<u8>>,
    temperature_2m_min: Vec<Option<f64>>,
    temperature_2m_max: Vec<Option<f64>>,
}

#[derive(Deserialize)]
struct Forecast {
    current: Current,
    daily: Daily,
}

fn search(query: &str) -> Option<Vec<City>> {
    #[derive(Deserialize)]
    struct Response {
        #[serde(default)]
        results: Vec<City>,
    }
    let path = format!("/v1/search?name={}&count=4&language=tr", encode(query));
    let bytes = http::Session::new()?.get("geocoding-api.open-meteo.com", &path, 64 * 1024)?;
    let response: Response = serde_json::from_slice(&bytes).ok()?;
    Some(
        response
            .results
            .into_iter()
            .filter(City::valid)
            .take(4)
            .collect(),
    )
}

fn forecast(city: &City) -> Option<Forecast> {
    if !city.valid() {
        return None;
    }
    let path = format!(
        "/v1/forecast?latitude={}&longitude={}&current=temperature_2m,apparent_temperature,weather_code&daily=weather_code,temperature_2m_min,temperature_2m_max&forecast_days=3&timezone=auto",
        city.latitude, city.longitude
    );
    let bytes = http::Session::new()?.get("api.open-meteo.com", &path, 64 * 1024)?;
    serde_json::from_slice(&bytes).ok()
}

fn worker<T: Send + 'static>(
    job: impl FnOnce() -> Option<T> + Send + 'static,
) -> Option<mpsc::Receiver<Option<T>>> {
    let (send, receive) = mpsc::channel();
    std::thread::Builder::new()
        .name("kenar-weather".into())
        .spawn(move || {
            let _ = send.send(job());
        })
        .ok()?;
    Some(receive)
}

fn completed<T>(pending: &mut Option<mpsc::Receiver<Option<T>>>) -> Option<Option<T>> {
    let result = match pending.as_ref()?.try_recv() {
        Ok(data) => data,
        Err(mpsc::TryRecvError::Empty) => return None,
        Err(mpsc::TryRecvError::Disconnected) => None,
    };
    *pending = None;
    Some(result)
}

#[derive(Default)]
pub struct State {
    forecast: Option<Forecast>,
    forecast_pending: Option<mpsc::Receiver<Option<Forecast>>>,
    refresh_at: Option<Instant>,
    forecast_error: bool,
    cities: Option<Vec<City>>,
    search_pending: Option<mpsc::Receiver<Option<Vec<City>>>>,
    search_error: bool,
}

impl State {
    pub fn reset_forecast(&mut self) {
        self.forecast = None;
        self.forecast_pending = None;
        self.refresh_at = None;
        self.forecast_error = false;
    }

    pub fn reset_search(&mut self) {
        self.cities = None;
        self.search_pending = None;
        self.search_error = false;
    }

    pub fn search(&mut self, query: &str) {
        let query = query.trim();
        if query.chars().count() < 2 || self.search_pending.is_some() {
            return;
        }
        self.cities = None;
        let query = query.to_owned();
        self.search_pending = worker(move || search(&query));
        self.search_error = self.search_pending.is_none();
    }

    pub fn city_at(&self, x: f32, y: f32) -> Option<City> {
        if !(18. ..PICKER_WIDTH - 18.).contains(&x) || y < ROW_TOP {
            return None;
        }
        let row = ((y - ROW_TOP) / ROW_HEIGHT) as usize;
        self.cities.as_ref()?.get(row).cloned()
    }

    pub fn poll_search(&mut self) -> bool {
        let Some(result) = completed(&mut self.search_pending) else {
            return false;
        };
        self.search_error = result.is_none();
        self.cities = result;
        true
    }

    pub fn poll_forecast(&mut self, city: Option<&City>, visible: bool) -> bool {
        let now = Instant::now();
        let mut changed = false;
        if let Some(result) = completed(&mut self.forecast_pending) {
            self.forecast_error = result.is_none();
            let minutes = if let Some(data) = result {
                self.forecast = Some(data);
                20
            } else {
                2
            };
            self.refresh_at = Some(now + Duration::from_secs(60 * minutes));
            changed = true;
        }
        if let Some(city) = city.filter(|_| {
            visible && self.forecast_pending.is_none() && self.refresh_at.is_none_or(|at| at <= now)
        }) {
            let city = city.clone();
            self.forecast_pending = worker(move || forecast(&city));
            self.forecast_error = self.forecast_pending.is_none();
            if self.forecast_error {
                self.refresh_at = Some(now + Duration::from_secs(120));
            }
            changed = true;
        }
        changed
    }

    pub unsafe fn draw(
        &self,
        c: &Canvas,
        city: Option<&City>,
        fg: u32,
        muted: u32,
        _accent: u32,
        hover: bool,
    ) {
        c.text_line(
            city.map_or("Hava durumu", |city| city.name.as_str()),
            26.,
            53.,
            350.,
            23.,
            fg,
            true,
        );
        c.rect(
            389.,
            49.,
            125.,
            33.,
            8.,
            theme::alpha(fg, if hover { 42 } else { 20 }),
        );
        c.centered_text_line(
            if city.is_some() {
                "Şehir değiştir"
            } else {
                "Şehir seç"
            },
            389.,
            56.,
            125.,
            13.,
            fg,
            true,
        );

        if let Some(data) = &self.forecast {
            symbol(c, data.current.weather_code, 28., 108., 42., fg);
            c.text_line(
                &format!("{:.0}°C", data.current.temperature_2m),
                80.,
                98.,
                145.,
                42.,
                fg,
                true,
            );
            c.text_line(
                condition(data.current.weather_code),
                29.,
                153.,
                220.,
                15.,
                fg,
                true,
            );
            if let Some(feels) = data.current.apparent_temperature {
                c.text_line(
                    &format!("Hissedilen {:.0}°C", feels),
                    29.,
                    178.,
                    220.,
                    13.,
                    muted,
                    false,
                );
            }
            c.line(252., 100., 252., 193., 1., theme::alpha(fg, 36));
            for (index, (((date, code), low), high)) in data
                .daily
                .time
                .iter()
                .zip(&data.daily.weather_code)
                .zip(&data.daily.temperature_2m_min)
                .zip(&data.daily.temperature_2m_max)
                .take(3)
                .enumerate()
            {
                let y = 97. + index as f32 * 32.;
                c.text_line(
                    &day_label(index, date),
                    271.,
                    y + 4.,
                    82.,
                    13.,
                    muted,
                    false,
                );
                symbol(c, code.unwrap_or(255), 356., y + 5., 16., fg);
                if let (Some(low), Some(high)) = (low, high) {
                    c.text_line(
                        &format!("{low:.0}° / {high:.0}°"),
                        392.,
                        y + 4.,
                        114.,
                        13.,
                        fg,
                        true,
                    );
                }
            }
            if self.forecast_error {
                c.text_line("Son alınan tahmin", 29., 204., 227., 11., muted, false);
            }
        } else {
            symbol(c, 2, 29., 111., 44., fg);
            let hint = if city.is_none() {
                "Tahmini görmek için bir şehir seç."
            } else if self.forecast_error {
                "Hava verisi alınamadı. Birazdan tekrar denenecek."
            } else {
                "Hava durumu yükleniyor…"
            };
            c.text_line(hint, 91., 120., 420., 15., muted, false);
        }
        c.text_line("Veri: Open-Meteo", 413., 204., 104., 10., muted, false);
    }

    pub unsafe fn draw_picker(
        &self,
        c: &Canvas,
        query: &str,
        bg: u32,
        fg: u32,
        accent: u32,
        radius: f32,
        caret: Option<(&search_edit::Edit, bool)>,
    ) {
        let muted = theme::mix(bg | 0xff000000, fg, 0.7);
        c.rect(0., 0., PICKER_WIDTH, PICKER_HEIGHT, radius, bg);
        c.text_line("Şehir seç", 18., 13., 290., 17., fg, true);
        c.rect(18., 43., 252., 36., 8., theme::alpha(fg, 24));
        if let Some((edit, visible)) = caret {
            c.focus_outline(18., 43., 252., 36., 8., muted);
            edit.paint(c, query, 30., 49., 227., fg, visible);
        }
        c.text_line(
            if query.is_empty() {
                "Şehir adı yaz"
            } else {
                query
            },
            30.,
            50.,
            227.,
            14.,
            if query.is_empty() { muted } else { fg },
            false,
        );
        c.rect(
            279.,
            43.,
            69.,
            36.,
            8.,
            theme::alpha(
                accent,
                if c.pressed(279., 43., 69., 36.) {
                    24
                } else {
                    75
                },
            ),
        );
        c.centered_text_line("Ara", 279., 51., 69., 13., fg, true);
        if let Some(list) = self.cities.as_ref().filter(|list| !list.is_empty()) {
            for (index, city) in list.iter().enumerate() {
                let y = ROW_TOP + index as f32 * ROW_HEIGHT;
                if !c.pressed(18., y, 330., 38.) {
                    c.rect(18., y, 330., 38., 7., theme::alpha(fg, 17));
                }
                c.text_line(&city.name, 29., y + 2., 304., 13., fg, true);
                c.text_line(&city.region(), 29., y + 19., 304., 11., muted, false);
            }
        } else {
            let status = if self.search_pending.is_some() {
                "Şehir aranıyor…"
            } else if self.search_error {
                "Arama yapılamadı. Tekrar dene."
            } else if self.cities.is_some() {
                "Şehir bulunamadı."
            } else {
                "Aramak için Enter’a bas."
            };
            c.text_line(status, 19., 101., 325., 13., muted, false);
        }
    }
}

pub fn city_button(x: f32, y: f32) -> i32 {
    if (389. ..514.).contains(&x) && (49. ..82.).contains(&y) {
        CITY_BUTTON
    } else {
        -1
    }
}

fn day_label(index: usize, date: &str) -> String {
    match index {
        0 => "Bugün".into(),
        1 => "Yarın".into(),
        _ => {
            let mut parts = date.split('-').skip(1);
            let month = parts
                .next()
                .and_then(|n| n.parse::<usize>().ok())
                .unwrap_or(0);
            let day = parts.next().unwrap_or("").trim_start_matches('0');
            let months = [
                "", "Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas",
                "Ara",
            ];
            format!("{day} {}", months.get(month).unwrap_or(&""))
        }
    }
}

fn condition(code: u8) -> &'static str {
    match code {
        0 | 1 => "Açık",
        2 => "Parçalı bulutlu",
        3 => "Bulutlu",
        45 | 48 => "Sisli",
        51..=57 => "Çiseleme",
        61..=67 | 80..=82 => "Yağmurlu",
        71..=77 | 85..=86 => "Karlı",
        95..=99 => "Gök gürültülü",
        _ => "Durum bilgisi yok",
    }
}

pub unsafe fn symbol(c: &Canvas, code: u8, x: f32, y: f32, size: f32, contrast: u32) {
    let unit = size / 24.;
    let light_ink = theme::bright(contrast);
    let sun = if light_ink { 0xffe9c486 } else { 0xffa77739 };
    let cloud = if light_ink { 0xffe3e8ed } else { 0xff697789 };
    let rain = if light_ink { 0xff92b9d4 } else { 0xff467b9f };
    let line = |x1: f32, y1: f32, x2: f32, y2: f32, color: u32| {
        c.line(
            x + x1 * unit,
            y + y1 * unit,
            x + x2 * unit,
            y + y2 * unit,
            1.5 * unit,
            color,
        )
    };
    let dot = |px: f32, py: f32, d: f32, color: u32| {
        c.circle(x + px * unit, y + py * unit, d * unit, color)
    };
    if code <= 2 {
        let mid = if code == 2 { 8. } else { 12. };
        dot(mid - 4., mid - 4., 8., sun);
        for n in 0..8 {
            let (dy, dx) = (n as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            let ray = if code == 2 { 7. } else { 9. };
            line(
                mid + dx * 5.5,
                mid + dy * 5.5,
                mid + dx * ray,
                mid + dy * ray,
                sun,
            );
        }
    }
    if code >= 2 {
        dot(3., 10., 9., cloud);
        dot(8., 6., 12., cloud);
        dot(15., 10., 8., cloud);
        c.rect(
            x + 6. * unit,
            y + 13. * unit,
            14. * unit,
            6. * unit,
            2. * unit,
            cloud,
        );
        for px in [7., 12., 17.] {
            match code {
                51..=67 | 80..=82 | 95..=99 => line(px, 20.5, px - 1.5, 23.5, rain),
                71..=77 | 85..=86 => dot(px, 21., 2., cloud),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn city_query_encodes_unicode_and_parameter_separators() {
        assert_eq!(encode("İzmir & TR"), "%C4%B0zmir%20%26%20TR");
    }

    #[test]
    fn weather_city_hit_tracks_expanded_notch_scale() {
        for scale in [0.7, 0.89, 1.5] {
            let layout = hover::ExpandedNotch::new(1920., 1080., 36., scale, false);
            let x = (1920. - layout.width) / 2. + 440. * layout.scale;
            let (body_x, body_y) =
                layout.point(1920., 36., x, layout.body_top(36.) + 30. * layout.scale);
            assert_eq!(city_button(body_x, body_y), CITY_BUTTON);
            let (body_x, body_y) = layout.point(1920., 36., x, 29.);
            assert_eq!(city_button(body_x, body_y), -1);
        }
    }
}
