#[cfg(windows)]
mod ai;

#[cfg(windows)]
mod windows {
    use windows_sys::Win32::{
        Foundation::{POINT, RECT},
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
        UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow, GetWindowRect},
    };

    // Görev çubuğuna ek olarak ekranın üst/alt dock alanlarını da boş bırak.
    const DOCK_CLEARANCE: f32 = 72.0;

    fn vertical_position(top: f32, bottom: f32, height: f32, ratio: f32) -> f32 {
        let free_space = (bottom - top - height).max(0.0);
        let clearance = DOCK_CLEARANCE.min(free_space / 2.0);
        let min_y = top + clearance;
        let max_y = (bottom - height - clearance).max(min_y);
        min_y + (max_y - min_y) * ratio.clamp(0.0, 1.0)
    }

    // İmlecin bulunduğu monitörde yatayda ortala; dikeyde güvenli alanda kaydır.
    pub fn launcher_position(width: f32, height: f32, vertical_ratio: f32) -> (f32, f32) {
        unsafe {
            let mut cursor = POINT { x: 0, y: 0 };
            if GetCursorPos(&mut cursor) == 0 {
                return (200.0, 160.0);
            }
            let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                rcMonitor: RECT::default(),
                rcWork: RECT::default(),
                dwFlags: 0,
            };
            if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 {
                return (200.0, 160.0);
            }
            let work = info.rcWork;
            let w = (work.right - work.left) as f32;
            (
                (work.left as f32 + (w - width) / 2.0).max(work.left as f32),
                vertical_position(work.top as f32, work.bottom as f32, height, vertical_ratio),
            )
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn slider_goes_down_without_crossing_dock_limits() {
            let top = vertical_position(0.0, 1080.0, 440.0, 0.0);
            let middle = vertical_position(0.0, 1080.0, 440.0, 0.5);
            let bottom = vertical_position(0.0, 1080.0, 440.0, 1.0);
            assert_eq!(top, 72.0);
            assert_eq!(bottom, 1080.0 - 440.0 - 72.0);
            assert!(top < middle && middle < bottom);
        }

        #[test]
        fn short_screen_still_keeps_position_inside_work_area() {
            let y = vertical_position(40.0, 540.0, 440.0, 1.0);
            assert_eq!(y, 70.0);
            assert!(y + 440.0 <= 540.0);
        }
    }

    // Uygulama açıldığı anda başka programa odak geçerse egui viewport focus eventi yeterlidir.
    #[allow(dead_code)]
    pub fn foreground_window_bounds() -> Option<(i32, i32, i32, i32)> {
        unsafe {
            let window = GetForegroundWindow();
            if window.is_null() {
                return None;
            }
            let mut rect = RECT::default();
            if GetWindowRect(window, &mut rect) == 0 {
                return None;
            }
            Some((rect.left, rect.top, rect.right, rect.bottom))
        }
    }
}

#[cfg(windows)]
mod index {
    use std::{collections::HashSet, env, path::PathBuf};
    use walkdir::WalkDir;

    #[derive(Clone, Debug)]
    pub struct AppEntry {
        pub name: String,
        pub path: PathBuf,
    }

    pub fn scan() -> Vec<AppEntry> {
        let mut dirs = vec![PathBuf::from(
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs",
        )];
        if let Some(appdata) = env::var_os("APPDATA") {
            dirs.push(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"));
        }
        let mut unique = HashSet::new();
        let mut out = Vec::new();
        for dir in dirs {
            for item in WalkDir::new(dir)
                .max_depth(10)
                .into_iter()
                .filter_map(Result::ok)
            {
                let p = item.path();
                if !p.is_file()
                    || !p
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
                {
                    continue;
                }
                let name = p
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                if unique.insert((name.to_lowercase(), p.to_path_buf())) {
                    out.push(AppEntry {
                        name,
                        path: p.to_path_buf(),
                    });
                }
            }
        }
        out.sort_by_key(|app| app.name.to_lowercase());
        out
    }

    pub fn score(needle: &str, title: &str) -> Option<i32> {
        let needle = needle.to_lowercase();
        let title = title.to_lowercase();
        if needle.is_empty() {
            return Some(0);
        }
        if title.starts_with(&needle) {
            return Some(1000 - title.len() as i32);
        }
        if title.contains(&needle) {
            return Some(700 - title.len() as i32);
        }
        let mut chars = needle.chars();
        let mut current = chars.next()?;
        let mut score = 0;
        let mut previous = false;
        for ch in title.chars() {
            if ch == current {
                score += if previous { 13 } else { 7 };
                previous = true;
                if let Some(next) = chars.next() {
                    current = next;
                } else {
                    return Some(score - title.len() as i32);
                }
            } else {
                previous = false;
            }
        }
        None
    }
}

#[cfg(windows)]
mod actions {
    use std::{
        net::{IpAddr, UdpSocket},
        process::{Command, Stdio},
    };

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum SystemAction {
        Lock,
        Sleep,
        Restart,
        Shutdown,
        Ip,
        Trash,
    }

    impl SystemAction {
        pub fn all() -> [Self; 6] {
            [
                Self::Lock,
                Self::Sleep,
                Self::Restart,
                Self::Shutdown,
                Self::Ip,
                Self::Trash,
            ]
        }
        pub fn name(self) -> &'static str {
            match self {
                Self::Lock => "Bilgisayarı kilitle",
                Self::Sleep => "Uyku moduna al",
                Self::Restart => "Yeniden başlat",
                Self::Shutdown => "Bilgisayarı kapat",
                Self::Ip => "IP adresini göster ve kopyala",
                Self::Trash => "Geri Dönüşüm Kutusunu boşalt",
            }
        }
        pub fn keywords(self) -> &'static str {
            match self {
                Self::Lock => "kilitle lock",
                Self::Sleep => "uyku sleep",
                Self::Restart => "yeniden baslat yeniden başlat restart",
                Self::Shutdown => "kapat shutdown",
                Self::Ip => "ip internet adresi",
                Self::Trash => "çöp cop trash geri dönüşüm",
            }
        }
        pub fn needs_confirmation(self) -> bool {
            matches!(self, Self::Restart | Self::Shutdown | Self::Trash)
        }
    }

    pub fn local_ip() -> String {
        let Ok(socket) = UdpSocket::bind("0.0.0.0:0") else {
            return "Bulunamadı".into();
        };
        if socket.connect("1.1.1.1:80").is_err() {
            return "Bulunamadı".into();
        }
        socket
            .local_addr()
            .map(|v| v.ip().to_string())
            .unwrap_or_else(|_| "Bulunamadı".into())
    }

    pub fn public_ip() -> String {
        crate::http::Session::new()
            .and_then(|session| session.get("api.ipify.org", "/", 64))
            .and_then(|bytes| std::str::from_utf8(&bytes).ok()?.trim().parse::<IpAddr>().ok())
            .map(|ip| ip.to_string())
            .unwrap_or_else(|| "Erişilemedi".into())
    }

    pub fn run_system(action: SystemAction) -> Result<(), String> {
        let mut command = match action {
            SystemAction::Lock => {
                let mut c = Command::new("rundll32.exe");
                c.arg("user32.dll,LockWorkStation");
                c
            }
            SystemAction::Sleep => {
                let mut c = Command::new("rundll32.exe");
                c.arg("powrprof.dll,SetSuspendState").args(["0", "1", "0"]);
                c
            }
            SystemAction::Restart => {
                let mut c = Command::new("shutdown.exe");
                c.args(["/r", "/t", "0"]);
                c
            }
            SystemAction::Shutdown => {
                let mut c = Command::new("shutdown.exe");
                c.args(["/s", "/t", "0"]);
                c
            }
            SystemAction::Trash => {
                let mut c = Command::new("powershell.exe");
                c.args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "Clear-RecycleBin -Force -ErrorAction Stop",
                ]);
                c
            }
            SystemAction::Ip => return Ok(()),
        };
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command.spawn().map(|_| ()).map_err(|e| e.to_string())
    }

    pub fn open_url(url: &str) -> Result<(), String> {
        open::that(url).map_err(|e| e.to_string())
    }
    pub fn launch_link(path: &std::path::Path) -> Result<(), String> {
        // Windows ShellExecute yolun içindeki boşlukları doğrudan işler.
        open::that(path).map_err(|e| e.to_string())
    }
    pub fn shell(command: &str) -> Result<(), String> {
        Command::new("powershell.exe")
            .args(["-NoExit", "-Command", command])
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    pub fn copy(value: &str) -> Result<(), String> {
        let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        clipboard.set_text(value).map_err(|e| e.to_string())
    }
}

#[cfg(windows)]
mod settings {
    use serde::{Deserialize, Serialize};
    use std::{fs, path::PathBuf};

    #[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
    pub struct Quicklink {
        pub alias: String,
        pub title: String,
        pub url: String,
        // Gemini gibi URL ile metin kabul etmeyen siteler için.
        #[serde(default)]
        pub copy_query: bool,
    }

    fn default_quicklinks() -> Vec<Quicklink> {
        [
            (
                "gpt",
                "ChatGPT'ye Sor",
                "https://chatgpt.com/?q={query}",
                false,
            ),
            (
                "gem",
                "Gemini'ye Gönder",
                "https://gemini.google.com/app",
                true,
            ),
            (
                "pplx",
                "Perplexity'de Ara",
                "https://www.perplexity.ai/search?q={query}",
                false,
            ),
        ]
        .into_iter()
        .map(|(alias, title, url, copy_query)| Quicklink {
            alias: alias.into(),
            title: title.into(),
            url: url.into(),
            copy_query,
        })
        .collect()
    }

    /// URL'ler hem kullanıcı tarafından girilir hem de open::that ile açılır:
    /// yalnızca tarayıcıda güvenle açılabilen HTTP(S) şablonlarını kabul et.
    pub fn validate_quicklink(link: &Quicklink) -> Result<(), &'static str> {
        let alias = link.alias.trim();
        if alias.is_empty() || alias.chars().any(char::is_whitespace) {
            return Err("Tetikleyici tek bir kelime olmalı.");
        }
        if matches!(alias.to_ascii_lowercase().as_str(), "g" | "yt")
            || alias.starts_with(['$', '>'])
        {
            return Err("g, yt, $ ve > sistem için ayrılmıştır.");
        }
        if [
            "kilitle", "lock", "uyku", "sleep", "yeniden", "restart", "kapat", "shutdown", "ip",
            "çöp", "cop", "trash",
        ]
        .contains(&alias.to_lowercase().as_str())
        {
            return Err("Bu kelime bir sistem komutuna ayrılmıştır.");
        }
        if link.title.trim().is_empty() {
            return Err("Açıklama / başlık boş olamaz.");
        }
        let target = link.url.trim();
        if !target.starts_with("https://") && !target.starts_with("http://") {
            return Err("Hedef http:// veya https:// ile başlamalı.");
        }
        let host = target
            .split_once("://")
            .map(|(_, part)| part.split(['/', '?', '#']).next().unwrap_or(""));
        if !host.is_some_and(|host| {
            !host.is_empty() && !host.contains(char::is_whitespace) && !host.contains('{')
        }) {
            return Err("Geçerli bir web adresi girin.");
        }
        Ok(())
    }

    /// Özel kısayolun ilk kelimesi tam eşleşmelidir; kalan tüm metin sorgudur.
    pub fn matching_quicklink<'a, 'b>(
        links: &'a [Quicklink],
        input: &'b str,
    ) -> Option<(&'a Quicklink, &'b str)> {
        let input = input.trim();
        let (alias, remaining) = input
            .split_once(char::is_whitespace)
            .map_or((input, ""), |(alias, rest)| (alias, rest.trim()));
        links
            .iter()
            .find(|link| link.alias.eq_ignore_ascii_case(alias))
            .map(|link| (link, remaining))
    }

    pub fn resolved_url(link: &Quicklink, query: &str) -> Option<String> {
        if link.url.contains("{query}") {
            if query.is_empty() {
                return None;
            }
            Some(link.url.replace("{query}", &urlencoding::encode(query)))
        } else if query.is_empty() || link.copy_query {
            Some(link.url.clone())
        } else {
            None
        }
    }

    #[derive(Clone, Serialize, Deserialize)]
    #[serde(default)]
    pub struct Config {
        pub theme: String,
        pub background: [u8; 4],
        pub text: [u8; 4],
        pub secondary: [u8; 4],
        pub accent: [u8; 4],
        pub image_path: Option<String>,
        pub dimming: f32,
        pub width: f32,
        pub vertical_position: f32,
        pub font_scale: f32,
        pub quick_access: bool,
        pub hotkey: String,
        pub quicklinks: Vec<Quicklink>,
    }

    pub struct Preset {
        pub name: &'static str,
        pub background: [u8; 4],
        pub text: [u8; 4],
        pub secondary: [u8; 4],
        pub accent: [u8; 4],
    }

    pub const PRESETS: &[Preset] = &[
        Preset {
            name: "Raycast Koyu",
            background: [24, 24, 27, 245],
            text: [244, 244, 245, 255],
            secondary: [161, 161, 170, 255],
            accent: [59, 130, 246, 255],
        },
        Preset {
            name: "Buzlu Cam",
            background: [30, 41, 59, 199],
            text: [248, 250, 252, 255],
            secondary: [186, 202, 219, 255],
            accent: [56, 189, 248, 255],
        },
        Preset {
            name: "Cyberpunk Neon",
            background: [9, 9, 11, 242],
            text: [250, 204, 21, 255],
            secondary: [211, 188, 139, 255],
            accent: [236, 72, 153, 255],
        },
        Preset {
            name: "Nord Ormanı",
            background: [46, 52, 64, 245],
            text: [236, 239, 244, 255],
            secondary: [180, 190, 204, 255],
            accent: [136, 192, 208, 255],
        },
        Preset {
            name: "Matrix Terminal",
            background: [5, 10, 5, 245],
            text: [34, 197, 94, 255],
            secondary: [103, 169, 117, 255],
            accent: [22, 163, 74, 255],
        },
    ];

    impl Default for Config {
        fn default() -> Self {
            let p = &PRESETS[0];
            Self {
                theme: p.name.into(),
                background: p.background,
                text: p.text,
                secondary: p.secondary,
                accent: p.accent,
                image_path: None,
                dimming: 0.40,
                width: 640.0,
                vertical_position: 0.25,
                font_scale: 1.0,
                quick_access: true,
                hotkey: "alt+Space".into(),
                quicklinks: default_quicklinks(),
            }
        }
    }

    impl Config {
        pub fn path() -> PathBuf {
            PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
                .join("KenarAlpha")
                .join("command-palette.json")
        }
        pub fn load() -> Self {
            let path = Self::path();
            // Eski bağımsız paletin ayarlarını ilk açılışta kaybetmeden içeri al.
            let data = fs::read(&path).ok().or_else(|| {
                let current = std::env::current_exe().ok()?;
                current.parent()?.ancestors().take(6).find_map(|directory| {
                    [
                        directory.join("config.json"),
                        directory.join("Hızlı Komut Paleti").join("config.json"),
                    ]
                    .iter()
                    .find_map(|candidate| fs::read(candidate).ok())
                })
            });
            let imported = !path.exists() && data.is_some();
            let needs_migration = data
                .as_ref()
                .and_then(|raw| serde_json::from_slice::<serde_json::Value>(raw).ok())
                .is_some_and(|value| value.get("quicklinks").is_none());
            let mut config = data
                .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
                .unwrap_or_default();
            config.width = config.width.clamp(500.0, 850.0);
            config.vertical_position = config.vertical_position.clamp(0.0, 1.0);
            config.font_scale = config.font_scale.clamp(0.85, 1.2);
            config.dimming = config.dimming.clamp(0.0, 0.9);
            if needs_migration || imported {
                let _ = config.save();
            }
            config
        }
        pub fn save(&self) -> Result<(), String> {
            let content = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
            let path = Self::path();
            if let Some(directory) = path.parent() {
                fs::create_dir_all(directory).map_err(|e| e.to_string())?;
            }
            fs::write(path, content).map_err(|e| e.to_string())
        }
        pub fn preset(&mut self, p: &Preset) {
            self.theme = p.name.to_owned();
            self.background = p.background;
            self.text = p.text;
            self.secondary = p.secondary;
            self.accent = p.accent;
            self.image_path = None;
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn legacy_config_preserves_existing_preferences_and_adds_defaults() {
            let legacy =
                r#"{"theme":"Özel Tema","width":645.0,"font_scale":1.03,"quick_access":false}"#;
            let parsed: Config = serde_json::from_str(legacy).unwrap();
            assert_eq!(parsed.theme, "Özel Tema");
            assert_eq!(parsed.width, 645.0);
            assert_eq!(parsed.vertical_position, 0.25);
            assert!(!parsed.quick_access);
            assert_eq!(
                parsed
                    .quicklinks
                    .iter()
                    .map(|link| link.alias.as_str())
                    .collect::<Vec<_>>(),
                vec!["gpt", "gem", "pplx"]
            );

            let mut cleared = parsed.clone();
            cleared.quicklinks.clear();
            let decoded: Config =
                serde_json::from_str(&serde_json::to_string(&cleared).unwrap()).unwrap();
            assert!(decoded.quicklinks.is_empty());
        }

        #[test]
        fn query_templates_encode_and_match_whole_aliases() {
            let links = default_quicklinks();
            assert!(matching_quicklink(&links, "gpt2 rust").is_none());
            let (link, query) = matching_quicklink(&links, "GPT  rust nedir + örnek").unwrap();
            assert_eq!(query, "rust nedir + örnek");
            assert_eq!(
                resolved_url(link, query).unwrap(),
                "https://chatgpt.com/?q=rust%20nedir%20%2B%20%C3%B6rnek"
            );
            assert!(resolved_url(link, "").is_none());
        }

        #[test]
        fn fixed_links_only_accept_query_if_clipboard_enabled() {
            let links = default_quicklinks();
            let gemini = links.iter().find(|link| link.alias == "gem").unwrap();
            assert_eq!(
                resolved_url(gemini, "rust nedir").as_deref(),
                Some("https://gemini.google.com/app")
            );
            let fixed = Quicklink {
                alias: "site".into(),
                title: "Site".into(),
                url: "https://example.com/home".into(),
                copy_query: false,
            };
            assert_eq!(
                resolved_url(&fixed, "").as_deref(),
                Some("https://example.com/home")
            );
            assert!(resolved_url(&fixed, "soru").is_none());
            assert!(
                validate_quicklink(&Quicklink {
                    alias: "g".into(),
                    ..fixed.clone()
                })
                .is_err()
            );
            assert!(
                validate_quicklink(&Quicklink {
                    url: "file:///C:/Windows".into(),
                    ..fixed
                })
                .is_err()
            );
        }
    }
}

#[cfg(windows)]
mod launcher {
    use super::{
        actions::{self, SystemAction},
        ai,
        index::{self, AppEntry},
        settings::{self, Config, Quicklink},
        windows,
    };
    use eframe::egui::{
        self, Align, Color32, FontData, FontDefinitions, FontFamily, FontId, Key, Layout, Margin,
        RichText, Stroke, TextEdit, ViewportCommand,
    };
    use global_hotkey::{
        GlobalHotKeyEvent, GlobalHotKeyManager,
        hotkey::{Code, HotKey, Modifiers},
    };
    use std::{
        path::{Path, PathBuf},
        sync::{
            Arc,
            atomic::{AtomicU32, Ordering},
            mpsc::{self, Receiver, Sender},
        },
        thread,
        time::{Duration, Instant},
    };

    const INITIAL_HEIGHT: f32 = 224.0;
    const MIN_HEIGHT: f32 = 160.0;
    const MAX_HEIGHT: f32 = 440.0;
    const RESULT_BASE_HEIGHT: f32 = 119.0;
    const RESULT_ROW_HEIGHT: f32 = 48.0;
    const BORDER: Color32 = Color32::from_rgb(56, 56, 66);
    const OUTER_BORDER: Color32 = Color32::from_rgb(63, 63, 70); // #3F3F46
    const GLASS_CARD: Color32 = Color32::from_rgba_unmultiplied_const(20, 20, 24, 175);
    const GLASS_HEADER: Color32 = Color32::from_rgba_unmultiplied_const(20, 20, 24, 190);
    const GLASS_EDGE: Color32 = Color32::from_rgba_unmultiplied_const(160, 162, 174, 90);

    enum Msg {
        Toggle,
        Indexed(Vec<AppEntry>),
        Ip(String),
        ImageReady(Result<(PathBuf, egui::ColorImage), String>),
        ImageCancelled,
        AiFinished(Result<ai::Outcome, String>),
    }

    #[derive(Clone)]
    enum Action {
        Bundled(crate::bundled_apps::App),
        App(std::path::PathBuf),
        Calc(String),
        System(SystemAction),
        LocalIp,
        Web(String),
        Quicklink(Quicklink, String),
        Shell(String),
    }

    #[derive(Clone)]
    struct ResultRow {
        kind: &'static str,
        title: String,
        detail: String,
        action: Action,
    }

    struct GuideEntry {
        syntax: &'static str,
        description: &'static str,
        example: &'static str,
    }

    struct GuideSection {
        title: &'static str,
        category: &'static str,
        entries: &'static [GuideEntry],
    }

    const GUIDE: &[GuideSection] = &[
        GuideSection {
            title: "Web & Hızlı Arama",
            category: "WEB",
            entries: &[
                GuideEntry {
                    syntax: "g <aranacak kelime>",
                    description: "Google'da ara",
                    example: "g hava durumu",
                },
                GuideEntry {
                    syntax: "yt <video adı>",
                    description: "YouTube'da video ara",
                    example: "yt lo-fi hip hop",
                },
            ],
        },
        GuideSection {
            title: "Canlı Hesap Makinesi",
            category: "HESAP",
            entries: &[GuideEntry {
                syntax: "<matematik işlemi>",
                description: "Hesapla; Enter ile sonucu kopyala",
                example: "(1250 * 1.20) + 45",
            }],
        },
        GuideSection {
            title: "Sistem Güç & Araç Komutları",
            category: "SİSTEM",
            entries: &[
                GuideEntry {
                    syntax: "> kilitle",
                    description: "Bilgisayarı kilitle",
                    example: "> kilitle",
                },
                GuideEntry {
                    syntax: "> uyku",
                    description: "Uyku moduna geç",
                    example: "> uyku",
                },
                GuideEntry {
                    syntax: "> yeniden baslat",
                    description: "Yeniden başlat (onaylı)",
                    example: "> yeniden baslat",
                },
                GuideEntry {
                    syntax: "> kapat",
                    description: "Bilgisayarı kapat (onaylı)",
                    example: "> kapat",
                },
                GuideEntry {
                    syntax: "> ip",
                    description: "Yerel ve genel IP'yi kopyala",
                    example: "> ip",
                },
                GuideEntry {
                    syntax: "> çöp",
                    description: "Geri Dönüşüm Kutusunu boşalt (onaylı)",
                    example: "> çöp",
                },
            ],
        },
        GuideSection {
            title: "Terminal & Komut Çalıştırma",
            category: "CMD",
            entries: &[GuideEntry {
                syntax: "$ <komut>",
                description: "Komutu PowerShell'de çalıştır",
                example: "$ ping 8.8.8.8",
            }],
        },
        GuideSection {
            title: "Uygulama Başlatma",
            category: "APP",
            entries: &[
                GuideEntry {
                    syntax: "<uygulama adı>",
                    description: "Başlat menüsü uygulamalarında ara",
                    example: "steam",
                },
                GuideEntry {
                    syntax: "discord",
                    description: "Discord'u bul",
                    example: "discord",
                },
                GuideEntry {
                    syntax: "not defteri",
                    description: "Not Defteri'ni bul",
                    example: "not defteri",
                },
            ],
        },
    ];

    #[derive(Default)]
    struct FocusDismiss {
        was_focused: bool,
        blurred_at: Option<Instant>,
    }

    impl FocusDismiss {
        const DELAY: Duration = Duration::from_millis(180);

        fn delay(&mut self, now: Instant, focused: bool, can_dismiss: bool) -> Option<Duration> {
            self.was_focused |= focused;
            if focused || !can_dismiss || !self.was_focused {
                self.blurred_at = None;
                return None;
            }
            let blurred_at = *self.blurred_at.get_or_insert(now);
            Some(Self::DELAY.saturating_sub(now.duration_since(blurred_at)))
        }
    }

    #[cfg(test)]
    #[test]
    fn transient_focus_changes_keep_the_palette_open() {
        let mut state = FocusDismiss::default();
        let now = Instant::now();
        assert_eq!(state.delay(now, false, true), None);
        assert_eq!(state.delay(now, true, true), None);
        assert_eq!(state.delay(now, false, true), Some(FocusDismiss::DELAY));
        let regained = now + Duration::from_millis(120);
        assert_eq!(state.delay(regained, true, true), None);
        assert_eq!(state.delay(regained, false, true), Some(FocusDismiss::DELAY));
        assert_eq!(
            state.delay(regained + FocusDismiss::DELAY, false, true),
            Some(Duration::ZERO),
        );
    }

    pub struct Launcher {
        rx: Receiver<Msg>,
        query: String,
        apps: Vec<AppEntry>,
        results: Vec<ResultRow>,
        selected: usize,
        visible: bool,
        // Eframe'in ilk gizli karesi boyanmadan Win32 penceresini açma.
        // İlk açılışta görünen beyaz, henüz çizilmemiş GL yüzeyidir.
        startup_frame: u8,
        request_focus: bool,
        focus_dismiss: FocusDismiss,
        confirm: Option<SystemAction>,
        querying_ip: bool,
        status: Option<String>,
        window_height: f32,
        guide_open: bool,
        settings_open: bool,
        quicklinks_open: bool,
        editing_quicklink: Option<usize>,
        quicklink_alias: String,
        quicklink_title: String,
        quicklink_url: String,
        quicklink_copy_query: bool,
        config: Config,
        width_preview: f32,
        hotkey_manager: GlobalHotKeyManager,
        active_hotkey: HotKey,
        hotkey_id: Arc<AtomicU32>,
        hotkey_registered: bool,
        recording_key: bool,
        dialog_open: bool,
        tx: Sender<Msg>,
        background_texture: Option<egui::TextureHandle>,
        background_dimensions: egui::Vec2,
    }

    fn load_fonts(ctx: &egui::Context) {
        let mut fonts = FontDefinitions::default();
        // Birincil Segoe UI, ardından sembol ve emoji fontları; sistemde
        // bulunmayan fontlar için egui'nin varsayılan fontları korunur.
        for (name, path) in [
            ("segoe-ui", r"C:\Windows\Fonts\segoeui.ttf"),
            ("segoe-symbol", r"C:\Windows\Fonts\seguisym.ttf"),
            ("segoe-emoji", r"C:\Windows\Fonts\seguiemj.ttf"),
        ] {
            if let Ok(bytes) = std::fs::read(path) {
                fonts.font_data.insert(
                    name.into(),
                    std::sync::Arc::new(FontData::from_owned(bytes)),
                );
            }
        }
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            let stack = fonts.families.entry(family).or_default();
            // Fallback sırası: Segoe UI -> Segoe UI Symbol -> Segoe UI Emoji.
            for name in ["segoe-emoji", "segoe-symbol", "segoe-ui"] {
                if fonts.font_data.contains_key(name) {
                    stack.insert(0, name.into());
                }
            }
        }
        ctx.set_fonts(fonts);
    }

    fn badge_colors(kind: &str) -> (Color32, Color32) {
        match kind {
            "APP" => (
                Color32::from_rgb(147, 197, 253),
                Color32::from_rgb(30, 58, 100),
            ),
            "HESAP" => (
                Color32::from_rgb(134, 239, 172),
                Color32::from_rgb(25, 70, 46),
            ),
            "SİSTEM" => (
                Color32::from_rgb(253, 186, 116),
                Color32::from_rgb(95, 53, 25),
            ),
            "WEB" => (
                Color32::from_rgb(216, 180, 254),
                Color32::from_rgb(75, 46, 110),
            ),
            _ => (
                Color32::from_rgb(203, 213, 225),
                Color32::from_rgb(63, 63, 70),
            ),
        }
    }

    fn apply_font_scale(ctx: &egui::Context, scale: f32) {
        let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
        for (name, size) in [
            (egui::TextStyle::Body, 14.0),
            (egui::TextStyle::Button, 14.0),
            (egui::TextStyle::Small, 10.0),
            (egui::TextStyle::Heading, 20.0),
        ] {
            style
                .text_styles
                .insert(name, FontId::proportional(size * scale));
        }
        style
            .text_styles
            .insert(egui::TextStyle::Monospace, FontId::monospace(13.0 * scale));
        ctx.set_style_of(egui::Theme::Dark, style);
    }

    /// Aspect-fill UV: yatayda ortalı, dikeyde üstten %25 odaklı kırpma.
    fn cover_uv(source: egui::Vec2, target: egui::Vec2) -> egui::Rect {
        if source.x <= 0.0 || source.y <= 0.0 || target.x <= 0.0 || target.y <= 0.0 {
            return egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        }
        let source_ratio = source.x / source.y;
        let target_ratio = target.x / target.y;
        if source_ratio > target_ratio {
            let span = target_ratio / source_ratio;
            let left = (1.0 - span) * 0.5;
            egui::Rect::from_min_max(egui::pos2(left, 0.0), egui::pos2(left + span, 1.0))
        } else {
            let span = source_ratio / target_ratio;
            let top = (1.0 - span) * 0.25;
            egui::Rect::from_min_max(egui::pos2(0.0, top), egui::pos2(1.0, top + span))
        }
    }

    #[cfg(test)]
    mod background_tests {
        use super::*;

        #[test]
        fn portrait_crop_keeps_upper_part_of_image() {
            let uv = cover_uv(egui::vec2(800.0, 1200.0), egui::vec2(640.0, 420.0));
            let visible_height = (800.0 / 1200.0) / (640.0 / 420.0);
            assert!((uv.min.y - (1.0 - visible_height) * 0.25).abs() < 0.0001);
            assert!(uv.min.y < (1.0 - visible_height) * 0.5);
            assert!((uv.max.y - uv.min.y - visible_height).abs() < 0.0001);
        }

        #[test]
        fn landscape_crop_stays_centered_and_in_bounds() {
            let uv = cover_uv(egui::vec2(1920.0, 1080.0), egui::vec2(640.0, 420.0));
            assert!((uv.min.x - (1.0 - uv.max.x)).abs() < 0.0001);
            assert_eq!(uv.min.y, 0.0);
            assert_eq!(uv.max.y, 1.0);
            assert!(uv.min.x >= 0.0 && uv.max.x <= 1.0);
        }
    }

    /// Kısa başlıklara çok hafif alt gölge: önce gölge, sonra metin boyanır.
    fn shadowed_heading(ui: &mut egui::Ui, title: &str, size: f32, color: Color32) {
        let font = FontId::proportional(size);
        let galley = ui
            .painter()
            .layout_no_wrap(title.to_owned(), font.clone(), color);
        let (rect, _) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
        ui.painter().text(
            rect.left_top() + egui::vec2(0.8, 1.0),
            egui::Align2::LEFT_TOP,
            title,
            font,
            Color32::from_black_alpha(130),
        );
        ui.painter().galley(rect.left_top(), galley, color);
    }

    fn badge(ui: &mut egui::Ui, kind: &str) {
        let (fg, bg) = badge_colors(kind);
        egui::Frame::new()
            .fill(bg)
            .corner_radius(egui::CornerRadius::same(7))
            .inner_margin(Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.label(RichText::new(kind).size(10.0).strong().color(fg));
            });
    }

    fn decode_background(path: &Path) -> Result<egui::ColorImage, String> {
        if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > 32 * 1024 * 1024 {
            return Err("Resim 32 MB sınırını aşıyor".into());
        }
        let image = image::open(path).map_err(|e| e.to_string())?;
        let image = image.thumbnail(2560, 2560).to_rgba8();
        let (width, height) = image.dimensions();
        Ok(egui::ColorImage::from_rgba_unmultiplied(
            [width as usize, height as usize],
            image.as_raw(),
        ))
    }

    pub(super) fn parse_hotkey(value: &str) -> Option<HotKey> {
        let key = value.parse::<HotKey>().ok()?;
        let supported = Modifiers::ALT | Modifiers::CONTROL | Modifiers::SHIFT;
        let modifiers = key.mods & supported;
        let count = [Modifiers::ALT, Modifiers::CONTROL, Modifiers::SHIFT]
            .iter()
            .filter(|flag| modifiers.contains(**flag))
            .count();
        if count == 0 || count > 2 || key.mods != modifiers {
            return None;
        }
        Some(key)
    }

    fn recorder_key(key: egui::Key) -> Option<Code> {
        let name = format!("{key:?}");
        let physical = if name.len() == 1 && name.as_bytes()[0].is_ascii_uppercase() {
            format!("Key{name}")
        } else if name.starts_with("Num") && name.len() == 4 {
            format!("Digit{}", &name[3..])
        } else {
            name
        };
        physical.parse::<Code>().ok()
    }

    fn pretty_hotkey(key: HotKey) -> String {
        let mut names = Vec::new();
        if key.mods.contains(Modifiers::CONTROL) {
            names.push("Ctrl".to_owned());
        }
        if key.mods.contains(Modifiers::ALT) {
            names.push("Alt".to_owned());
        }
        if key.mods.contains(Modifiers::SHIFT) {
            names.push("Shift".to_owned());
        }
        let name = format!("{:?}", key.key);
        names.push(name.strip_prefix("Key").unwrap_or(&name).to_owned());
        names.join(" + ")
    }

    impl Launcher {
        fn new(
            cc: &eframe::CreationContext<'_>,
            rx: Receiver<Msg>,
            tx: Sender<Msg>,
            config: Config,
            hotkey_manager: GlobalHotKeyManager,
            active_hotkey: HotKey,
            hotkey_id: Arc<AtomicU32>,
            hotkey_registered: bool,
        ) -> Self {
            load_fonts(&cc.egui_ctx);
            let mut style = (*cc.egui_ctx.style_of(egui::Theme::Dark)).clone();
            style.visuals.dark_mode = true;
            style.visuals.window_fill = Color32::TRANSPARENT;
            style.visuals.panel_fill = Color32::TRANSPARENT;
            style.visuals.widgets.inactive.bg_fill = Color32::TRANSPARENT;
            style.visuals.widgets.active.bg_fill = Color32::from_rgb(39, 39, 42);
            style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(39, 39, 42);
            style.visuals.selection.bg_fill = Color32::from_rgb(78, 78, 99);
            cc.egui_ctx.set_style_of(egui::Theme::Dark, style);
            apply_font_scale(&cc.egui_ctx, config.font_scale);
            let width_preview = config.width;
            let app = Self {
                rx,
                tx,
                query: String::new(),
                apps: Vec::new(),
                results: Vec::new(),
                selected: 0,
                visible: false,
                startup_frame: 0,
                request_focus: false,
                focus_dismiss: FocusDismiss::default(),
                confirm: None,
                querying_ip: false,
                status: None,
                window_height: INITIAL_HEIGHT,
                guide_open: false,
                settings_open: false,
                quicklinks_open: false,
                editing_quicklink: None,
                quicklink_alias: String::new(),
                quicklink_title: String::new(),
                quicklink_url: String::new(),
                quicklink_copy_query: false,
                config,
                width_preview,
                hotkey_manager,
                active_hotkey,
                hotkey_id,
                hotkey_registered,
                recording_key: false,
                dialog_open: false,
                background_texture: None,
                background_dimensions: egui::Vec2::ZERO,
            };
            if let Some(path) = app.config.image_path.clone() {
                app.load_image(PathBuf::from(path), cc.egui_ctx.clone());
            }
            app
        }

        fn bg(&self) -> Color32 {
            Color32::from_rgba_unmultiplied(
                self.config.background[0],
                self.config.background[1],
                self.config.background[2],
                self.config.background[3],
            )
        }
        fn text(&self) -> Color32 {
            Color32::from_rgba_unmultiplied(
                self.config.text[0],
                self.config.text[1],
                self.config.text[2],
                self.config.text[3],
            )
        }
        fn secondary(&self) -> Color32 {
            Color32::from_rgba_unmultiplied(
                self.config.secondary[0],
                self.config.secondary[1],
                self.config.secondary[2],
                self.config.secondary[3],
            )
        }
        fn accent(&self) -> Color32 {
            Color32::from_rgba_unmultiplied(
                self.config.accent[0],
                self.config.accent[1],
                self.config.accent[2],
                self.config.accent[3],
            )
        }
        fn panel(&self) -> Color32 {
            let b = self.config.background;
            Color32::from_rgba_unmultiplied(
                b[0].saturating_add(19),
                b[1].saturating_add(19),
                b[2].saturating_add(20),
                236,
            )
        }
        fn scale(&self, value: f32) -> f32 {
            value * self.config.font_scale
        }
        fn save_config(&mut self) {
            if let Err(e) = self.config.save() {
                self.status = Some(format!("Ayarlar kaydedilemedi: {e}"));
            }
        }
        fn load_image(&self, path: PathBuf, ctx: egui::Context) {
            let tx = self.tx.clone();
            thread::spawn(move || {
                let result = decode_background(&path).map(|img| (path, img));
                let _ = tx.send(Msg::ImageReady(result));
                ctx.request_repaint();
            });
        }
        fn select_background(&mut self, ctx: egui::Context) {
            if self.dialog_open {
                return;
            }
            self.dialog_open = true;
            let tx = self.tx.clone();
            thread::spawn(move || {
                let result = rfd::FileDialog::new()
                    .add_filter("Resimler", &["png", "jpg", "jpeg", "webp"])
                    .pick_file();
                if let Some(path) = result {
                    let image = decode_background(&path).map(|img| (path, img));
                    let _ = tx.send(Msg::ImageReady(image));
                } else {
                    let _ = tx.send(Msg::ImageCancelled);
                }
                ctx.request_repaint();
            });
        }
        fn record_hotkey(&mut self, ctx: &egui::Context) {
            if !self.recording_key {
                return;
            }
            let event = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => Some((*key, *modifiers)),
                    _ => None,
                })
            });
            let Some((key, modifiers)) = event else {
                return;
            };
            if key == egui::Key::Escape {
                self.recording_key = false;
                return;
            }
            let Some(code) = recorder_key(key) else {
                return;
            };
            let mut mods = Modifiers::empty();
            if modifiers.ctrl {
                mods |= Modifiers::CONTROL;
            }
            if modifiers.alt {
                mods |= Modifiers::ALT;
            }
            if modifiers.shift {
                mods |= Modifiers::SHIFT;
            }
            let count = [Modifiers::CONTROL, Modifiers::ALT, Modifiers::SHIFT]
                .iter()
                .filter(|m| mods.contains(**m))
                .count();
            if !(1..=2).contains(&count) {
                return;
            }
            let candidate = HotKey::new(Some(mods), code);
            self.recording_key = false;
            if candidate == self.active_hotkey && self.hotkey_registered {
                return;
            }
            match self.hotkey_manager.register(candidate) {
                Ok(()) => {
                    if self.hotkey_registered {
                        let _ = self.hotkey_manager.unregister(self.active_hotkey);
                    }
                    self.hotkey_registered = true;
                    self.active_hotkey = candidate;
                    self.hotkey_id.store(candidate.id(), Ordering::SeqCst);
                    self.config.hotkey = candidate.to_string();
                    self.save_config();
                }
                Err(error) => {
                    self.status = Some(format!("Kısayol kullanılamıyor: {error}"));
                }
            }
        }
        fn quick_access(&self) -> bool {
            self.query.trim().is_empty() && self.config.quick_access
        }

        fn desired_height(&self) -> f32 {
            if self.guide_open || self.settings_open || self.quicklinks_open {
                MAX_HEIGHT
            } else if self.query.trim().is_empty() && !self.config.quick_access {
                75.0
            } else if self.quick_access() {
                let base = if self.config.width < 600.0 {
                    340.0
                } else {
                    INITIAL_HEIGHT
                };
                (base * self.config.font_scale).min(MAX_HEIGHT)
            } else {
                let rows = self.results.len().min(7).max(1) as f32;
                (RESULT_BASE_HEIGHT + rows * RESULT_ROW_HEIGHT * self.config.font_scale)
                    .clamp(MIN_HEIGHT, MAX_HEIGHT)
            }
        }

        fn update_height(&mut self, ctx: &egui::Context) {
            let new_height = self.desired_height();
            if (new_height - self.window_height).abs() > 0.5 {
                self.window_height = new_height;
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(egui::vec2(
                    self.config.width,
                    new_height,
                )));
                self.reposition(ctx);
            }
        }

        fn reposition(&self, ctx: &egui::Context) {
            let (x, y) = windows::launcher_position(
                self.config.width,
                self.window_height,
                self.config.vertical_position,
            );
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(egui::pos2(x, y)));
        }

        fn show(&mut self, ctx: &egui::Context) {
            self.visible = true;
            self.guide_open = false;
            self.settings_open = false;
            self.quicklinks_open = false;
            self.request_focus = true;
            self.query.clear();
            self.selected = 0;
            self.confirm = None;
            self.rebuild();
            self.update_height(ctx);
            self.reposition(ctx);
            // Pencere, ilk tam kare ekrana çizildikten sonra ui() içinde
            // görünür yapılacak. CreationContext'te göstermek beyaz flaş yaratıyor.
            ctx.request_repaint();
        }

        fn hide(&mut self, ctx: &egui::Context) {
            self.visible = false;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }

        fn toggle_guide(&mut self, ctx: &egui::Context) {
            self.guide_open = !self.guide_open;
            if self.guide_open {
                self.settings_open = false;
                self.quicklinks_open = false;
                self.recording_key = false;
            }
            if !self.guide_open {
                self.request_focus = true;
            }
            self.update_height(ctx);
            ctx.request_repaint();
        }

        fn toggle_settings(&mut self, ctx: &egui::Context) {
            self.settings_open = !self.settings_open;
            if self.settings_open {
                self.width_preview = self.config.width;
                self.guide_open = false;
                self.quicklinks_open = false;
            } else {
                self.recording_key = false;
                self.request_focus = true;
            }
            self.update_height(ctx);
            ctx.request_repaint();
        }

        fn toggle_quicklinks(&mut self, ctx: &egui::Context) {
            self.quicklinks_open = !self.quicklinks_open;
            if self.quicklinks_open {
                self.guide_open = false;
                self.settings_open = false;
                self.recording_key = false;
            } else {
                self.request_focus = true;
            }
            self.update_height(ctx);
            ctx.request_repaint();
        }

        fn clear_quicklink_form(&mut self) {
            self.editing_quicklink = None;
            self.quicklink_alias.clear();
            self.quicklink_title.clear();
            self.quicklink_url.clear();
            self.quicklink_copy_query = false;
        }

        fn save_quicklink_form(&mut self) {
            let link = Quicklink {
                alias: self.quicklink_alias.trim().to_lowercase(),
                title: self.quicklink_title.trim().into(),
                url: self.quicklink_url.trim().into(),
                copy_query: self.quicklink_copy_query,
            };
            if let Err(reason) = settings::validate_quicklink(&link) {
                self.status = Some(reason.into());
                return;
            }
            if self.config.quicklinks.iter().enumerate().any(|(i, old)| {
                Some(i) != self.editing_quicklink && old.alias.eq_ignore_ascii_case(&link.alias)
            }) {
                self.status = Some("Bu tetikleyici zaten kayıtlı.".into());
                return;
            }
            if let Some(index) = self.editing_quicklink {
                if let Some(old) = self.config.quicklinks.get_mut(index) {
                    *old = link;
                }
            } else {
                self.config.quicklinks.push(link);
            }
            self.clear_quicklink_form();
            self.status = Some("Özel kısayol kaydedildi.".into());
            self.save_config();
            self.rebuild();
        }

        fn notify_copy_message(&self, message: String) {
            thread::spawn(move || {
                let _ = rfd::MessageDialog::new()
                    .set_title("Hızlı Komut Paleti")
                    .set_description(message)
                    .set_buttons(rfd::MessageButtons::Ok)
                    .show();
            });
        }

        fn use_guide_example(&mut self, example: &str, ctx: &egui::Context) {
            self.guide_open = false;
            self.query = example.to_owned();
            self.selected = 0;
            self.confirm = None;
            self.status = None;
            self.request_focus = true;
            self.rebuild();
            self.update_height(ctx);
            ctx.request_repaint();
        }

        fn rebuild(&mut self) {
            self.results.clear();
            let raw = self.query.trim();
            if raw.is_empty() {
                if !self.config.quick_access {
                    return;
                }
                for (title, detail, action) in [
                    (
                        "Bilgisayarı Kilitle",
                        "Ekranı kilitle",
                        Action::System(SystemAction::Lock),
                    ),
                    (
                        "Uyku Modu",
                        "Bilgisayarı uyut",
                        Action::System(SystemAction::Sleep),
                    ),
                    (
                        "Yerel IP Adresini Kopyala",
                        "Panoya kopyala",
                        Action::LocalIp,
                    ),
                    (
                        "Geri Dönüşüm Kutusunu Boşalt",
                        "Onay gerektirir",
                        Action::System(SystemAction::Trash),
                    ),
                ] {
                    self.results.push(ResultRow {
                        kind: "SİSTEM",
                        title: title.into(),
                        detail: detail.into(),
                        action,
                    });
                }
                return;
            }
            if let Some((link, query)) = settings::matching_quicklink(&self.config.quicklinks, raw)
            {
                let link = link.clone();
                let query = query.to_owned();
                let requires_query = link.url.contains("{query}");
                self.results.push(ResultRow {
                    kind: "WEB",
                    title: link.title.clone(),
                    detail: if requires_query && query.is_empty() {
                        format!("{} için sorgu yazın", link.alias)
                    } else if link.copy_query && !query.is_empty() {
                        "Sorguyu panoya kopyala ve siteyi aç".into()
                    } else if !requires_query && !query.is_empty() {
                        format!("Sabit bağlantı: yalnızca '{}' yazın", link.alias)
                    } else {
                        format!("{} · {}", link.alias, link.url)
                    },
                    action: Action::Quicklink(link, query),
                });
                return;
            }
            if let Some(q) = raw.strip_prefix("g ").filter(|s| !s.trim().is_empty()) {
                self.results.push(ResultRow {
                    kind: "WEB",
                    title: format!("Google: {q}"),
                    detail: "Tarayıcıda ara".into(),
                    action: Action::Web(format!(
                        "https://www.google.com/search?q={}",
                        urlencoding::encode(q)
                    )),
                });
            } else if let Some(q) = raw.strip_prefix("yt ").filter(|s| !s.trim().is_empty()) {
                self.results.push(ResultRow {
                    kind: "WEB",
                    title: format!("YouTube: {q}"),
                    detail: "YouTube'da ara".into(),
                    action: Action::Web(format!(
                        "https://www.youtube.com/results?search_query={}",
                        urlencoding::encode(q)
                    )),
                });
            } else if let Some(cmd) = raw.strip_prefix("$ ").filter(|s| !s.trim().is_empty()) {
                self.results.push(ResultRow {
                    kind: "CMD",
                    title: cmd.into(),
                    detail: "PowerShell'de çalıştır".into(),
                    action: Action::Shell(cmd.into()),
                });
            } else {
                let is_explicit = raw.starts_with("> ");
                let term = raw.strip_prefix("> ").unwrap_or(raw).trim();
                for system in SystemAction::all() {
                    if term.is_empty() {
                        continue;
                    }
                    if system
                        .keywords()
                        .split_whitespace()
                        .any(|word| index::score(term, word).is_some())
                        || index::score(term, system.name()).is_some()
                    {
                        self.results.push(ResultRow {
                            kind: "SİSTEM",
                            title: system.name().into(),
                            detail: if system.needs_confirmation() {
                                "Onay gerektirir".into()
                            } else {
                                "Windows sistem komutu".into()
                            },
                            action: Action::System(system),
                        });
                    }
                }
                if is_explicit && self.results.is_empty() && !term.is_empty() {
                    self.results.push(ResultRow {
                        kind: "CMD",
                        title: term.into(),
                        detail: "PowerShell'de çalıştır".into(),
                        action: Action::Shell(term.into()),
                    });
                }
                if !is_explicit {
                    if let Some(query) = crate::start_search::Query::new(term) {
                        for app in crate::bundled_apps::App::ALL {
                            if query.score(app.name(), app.aliases()).is_some() {
                                self.results.push(ResultRow {
                                    kind: "APP",
                                    title: app.name().into(),
                                    detail: "Umay Dock uygulaması".into(),
                                    action: Action::Bundled(app),
                                });
                            }
                        }
                    }
                    if raw.chars().any(|c| "+-*/^()".contains(c))
                        && raw.chars().any(|c| c.is_ascii_digit())
                    {
                        if let Ok(value) = meval::eval_str(raw) {
                            if value.is_finite() {
                                let value = format!("{value}");
                                self.results.insert(
                                    0,
                                    ResultRow {
                                        kind: "HESAP",
                                        title: format!("= {value}"),
                                        detail: "Enter ile panoya kopyala".into(),
                                        action: Action::Calc(value),
                                    },
                                );
                            }
                        }
                    }
                    let mut found: Vec<(i32, &AppEntry)> = self
                        .apps
                        .iter()
                        .filter_map(|app| index::score(raw, &app.name).map(|score| (score, app)))
                        .collect();
                    found.sort_by(|a, b| b.0.cmp(&a.0));
                    for (_, app) in found.into_iter().take(12) {
                        self.results.push(ResultRow {
                            kind: "APP",
                            title: app.name.clone(),
                            detail: "Başlat menüsü uygulaması".into(),
                            action: Action::App(app.path.clone()),
                        });
                    }
                }
            }
            self.selected = self.selected.min(self.results.len().saturating_sub(1));
        }

        fn execute(&mut self, ctx: &egui::Context) {
            if self.query.trim().is_empty() && !self.config.quick_access {
                return;
            }
            let Some(row) = self.results.get(self.selected).cloned() else {
                return;
            };
            if matches!(&row.action, Action::LocalIp) {
                match actions::copy(&actions::local_ip()) {
                    Ok(()) => self.hide(ctx),
                    Err(error) => self.status = Some(format!("Pano hatası: {error}")),
                }
                return;
            }
            if let Action::System(system) = row.action {
                if system.needs_confirmation() && self.confirm != Some(system) {
                    self.confirm = Some(system);
                    self.status = Some(format!("{}: tekrar Enter ile onaylayın", system.name()));
                    return;
                }
                if system == SystemAction::Ip {
                    if !self.querying_ip {
                        self.querying_ip = true;
                        self.status = Some("IP adresi sorgulanıyor…".into());
                        let tx = self.tx.clone();
                        let ctx = ctx.clone();
                        thread::spawn(move || {
                            let local = actions::local_ip();
                            let ip = actions::public_ip();
                            let _ = tx.send(Msg::Ip(format!("Yerel IP: {local}\nGenel IP: {ip}")));
                            ctx.request_repaint();
                        });
                    }
                } else {
                    match actions::run_system(system) {
                        Ok(()) => self.hide(ctx),
                        Err(e) => self.status = Some(e),
                    }
                }
                return;
            }
            let result = match row.action {
                Action::Bundled(app) => app.launch().map_err(|error| error.to_string()),
                Action::App(path) => actions::launch_link(Path::new(&path)),
                Action::Calc(value) => actions::copy(&value),
                Action::Web(url) => actions::open_url(&url),
                Action::Quicklink(link, query) => {
                    if !query.is_empty() {
                        if let Some(provider) = ai::Provider::for_link(&link.alias, &link.url) {
                            let tx = self.tx.clone();
                            let ctx = ctx.clone();
                            self.hide(&ctx);
                            thread::spawn(move || {
                                let outcome = ai::run(provider, query);
                                let _ = tx.send(Msg::AiFinished(outcome));
                                ctx.request_repaint();
                            });
                            return;
                        }
                    }
                    let Some(url) = settings::resolved_url(&link, &query) else {
                        self.status = Some(if link.url.contains("{query}") {
                            "Bu kısayol için sorgu yazın.".into()
                        } else {
                            format!("Sabit bağlantı için yalnızca '{}' yazın.", link.alias)
                        });
                        return;
                    };
                    if link.copy_query && !query.is_empty() {
                        if let Err(error) = actions::copy(&query) {
                            self.status = Some(format!("Panoya kopyalanamadı: {error}"));
                            return;
                        }
                    }
                    let opened = actions::open_url(&url);
                    if opened.is_ok() && link.copy_query && !query.is_empty() {
                        self.hide(ctx);
                        let message = if link.alias == "gem" {
                            "Soru panoya kopyalandı, Gemini açılıyor (Ctrl+V ile yapıştırın)"
                        } else {
                            "Soru panoya kopyalandı; site açılıyor (Ctrl+V ile yapıştırın)"
                        };
                        self.notify_copy_message(message.into());
                        return;
                    }
                    opened
                }
                Action::Shell(command) => actions::shell(&command),
                Action::LocalIp => unreachable!(),
                Action::System(_) => unreachable!(),
            };
            match result {
                Ok(()) => self.hide(ctx),
                Err(error) => self.status = Some(error),
            }
        }

        fn row_ui(&mut self, ui: &mut egui::Ui, row: &ResultRow, index: usize) {
            let active = index == self.selected;
            let image_active = self.background_texture.is_some();
            let frame = egui::Frame::new()
                .fill(if image_active {
                    GLASS_CARD
                } else if active {
                    self.panel()
                } else {
                    Color32::from_black_alpha(50)
                })
                .stroke(if image_active {
                    Stroke::new(1.0, if active { self.accent() } else { GLASS_EDGE })
                } else {
                    Stroke::NONE
                })
                .corner_radius(egui::CornerRadius::same(10))
                .inner_margin(Margin::symmetric(10, 5));
            let response = frame
                .show(ui, |ui| {
                    ui.set_min_height(self.scale(35.0));
                    ui.horizontal(|ui| {
                        let (line_rect, _) =
                            ui.allocate_exact_size(egui::vec2(3.0, 26.0), egui::Sense::hover());
                        if active {
                            ui.painter().rect_filled(line_rect, 2.0, self.accent());
                        }
                        ui.scope(|ui| {
                            ui.set_min_width(72.0);
                            badge(ui, row.kind);
                        });
                        ui.vertical(|ui| {
                            let title_size =
                                self.scale(if row.kind == "HESAP" { 19.0 } else { 14.0 });
                            if image_active && row.title.chars().count() <= 19 {
                                shadowed_heading(ui, &row.title, title_size, self.text());
                            } else {
                                ui.label(
                                    RichText::new(&row.title)
                                        .color(self.text())
                                        .size(title_size)
                                        .strong(),
                                );
                            }
                            ui.label(
                                RichText::new(&row.detail)
                                    .color(self.secondary())
                                    .size(self.scale(11.0)),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new("Enter")
                                    .color(self.secondary())
                                    .size(self.scale(11.0)),
                            );
                        });
                    });
                })
                .response
                .interact(egui::Sense::click());
            if response.clicked() {
                self.selected = index;
                ui.ctx().request_repaint();
                self.execute(ui.ctx());
            } else if response.hovered() {
                self.selected = index;
            }
        }

        fn quick_tile(&mut self, ui: &mut egui::Ui, row: &ResultRow, index: usize) {
            let active = self.selected == index;
            let image_active = self.background_texture.is_some();
            let fill = if image_active {
                GLASS_CARD
            } else if active {
                self.panel()
            } else {
                Color32::from_rgb(30, 30, 35)
            };
            let response = egui::Frame::new()
                .fill(fill)
                .stroke(Stroke::new(
                    1.0,
                    if active {
                        self.accent()
                    } else if image_active {
                        GLASS_EDGE
                    } else {
                        BORDER
                    },
                ))
                .corner_radius(egui::CornerRadius::same(10))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_min_size(egui::vec2(
                        if self.config.width < 600.0 {
                            self.config.width - 60.0
                        } else {
                            ((self.config.width - 100.0) / 2.0).max(200.0)
                        },
                        self.scale(38.0),
                    ));
                    ui.horizontal(|ui| {
                        badge(ui, row.kind);
                        ui.vertical(|ui| {
                            if image_active && row.title.chars().count() <= 15 {
                                shadowed_heading(ui, &row.title, self.scale(12.0), self.text());
                            } else {
                                ui.label(
                                    RichText::new(&row.title)
                                        .size(self.scale(12.0))
                                        .color(self.text())
                                        .strong(),
                                );
                            }
                            ui.label(
                                RichText::new(&row.detail)
                                    .size(self.scale(10.0))
                                    .color(self.secondary()),
                            );
                        });
                    });
                })
                .response
                .interact(egui::Sense::click());
            if response.clicked() {
                self.selected = index;
                self.execute(ui.ctx());
            } else if response.hovered() {
                self.selected = index;
            }
        }

        fn guide_ui(&mut self, ui: &mut egui::Ui) {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Hızlı Komut Rehberi")
                        .size(self.scale(16.0))
                        .strong()
                        .color(self.text()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("Tıkla ve dene")
                            .size(self.scale(11.0))
                            .color(self.secondary()),
                    );
                });
            });
            ui.add_space(4.0);

            let mut chosen: Option<String> = None;
            egui::ScrollArea::vertical()
                .id_salt("guide-scroll")
                .max_height(297.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for section in GUIDE {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(section.title)
                                .color(self.secondary())
                                .size(self.scale(11.0))
                                .strong(),
                        );
                        ui.add_space(3.0);
                        for entry in section.entries {
                            let response = egui::Frame::new()
                                .fill(Color32::from_rgb(31, 31, 36))
                                .corner_radius(egui::CornerRadius::same(9))
                                .inner_margin(Margin::symmetric(10, 6))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        badge(ui, section.category);
                                        ui.add_space(8.0);
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new(entry.syntax)
                                                    .size(self.scale(12.0))
                                                    .color(self.text())
                                                    .strong(),
                                            );
                                            ui.label(
                                                RichText::new(entry.description)
                                                    .size(self.scale(11.0))
                                                    .color(self.secondary()),
                                            );
                                        });
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new("Dene")
                                                        .size(11.0)
                                                        .color(self.accent()),
                                                );
                                            },
                                        );
                                    });
                                })
                                .response
                                .interact(egui::Sense::click());
                            if response.clicked() {
                                chosen = Some(entry.example.into());
                            }
                            ui.add_space(3.0);
                        }
                    }
                    if !self.config.quicklinks.is_empty() {
                        ui.add_space(7.0);
                        ui.label(
                            RichText::new("Özel Kısayollar")
                                .color(self.secondary())
                                .size(self.scale(11.0))
                                .strong(),
                        );
                        for link in &self.config.quicklinks {
                            let example = if link.url.contains("{query}") || link.copy_query {
                                format!("{} rust nedir", link.alias)
                            } else {
                                link.alias.clone()
                            };
                            let row = egui::Frame::new()
                                .fill(Color32::from_black_alpha(50))
                                .corner_radius(egui::CornerRadius::same(9))
                                .inner_margin(Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        badge(ui, "WEB");
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new(&example)
                                                    .size(self.scale(12.0))
                                                    .color(self.text())
                                                    .strong(),
                                            );
                                            ui.label(
                                                RichText::new(&link.title)
                                                    .size(self.scale(11.0))
                                                    .color(self.secondary()),
                                            );
                                        });
                                    });
                                })
                                .response
                                .interact(egui::Sense::click());
                            if row.clicked() {
                                chosen = Some(example);
                            }
                            ui.add_space(3.0);
                        }
                    }
                });
            if let Some(example) = chosen {
                self.use_guide_example(&example, ui.ctx());
            }
        }

        fn quicklinks_ui(&mut self, ui: &mut egui::Ui) {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Özel Kısayollar")
                        .color(self.text())
                        .size(self.scale(16.0))
                        .strong(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{} kayıt", self.config.quicklinks.len()))
                            .color(self.secondary())
                            .size(self.scale(11.0)),
                    );
                });
            });
            ui.add_space(5.0);
            let mut submit = false;
            let mut remove = None;
            let mut edit = None;
            let mut reset = false;
            egui::ScrollArea::vertical().id_salt("quicklinks-editor")
                .max_height(298.0).auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Frame::new().fill(Color32::from_black_alpha(50))
                        .corner_radius(10.0).inner_margin(Margin::same(10)).show(ui, |ui| {
                            ui.label(RichText::new(if self.editing_quicklink.is_some() {
                                "Kısayolu Düzenle"
                            } else {
                                "Yeni Kısayol Oluştur"
                            }).color(self.text()).strong());
                            ui.horizontal(|ui| {
                                ui.label("Tetikleyici");
                                ui.add(egui::TextEdit::singleline(&mut self.quicklink_alias)
                                    .hint_text("ins").desired_width(160.0));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Başlık");
                                ui.add(egui::TextEdit::singleline(&mut self.quicklink_title)
                                    .hint_text("Instagram").desired_width(260.0));
                            });
                            ui.label("Hedef URL / şablon");
                            ui.add(egui::TextEdit::singleline(&mut self.quicklink_url)
                                .hint_text("https://ornek.com/?q={query}")
                                .desired_width(ui.available_width()));
                            ui.checkbox(&mut self.quicklink_copy_query,
                                "Sorguyu panoya kopyala (sabit URL için)");
                            ui.horizontal(|ui| {
                                submit = ui.button(if self.editing_quicklink.is_some() {
                                    "Kaydet"
                                } else { "Ekle" }).clicked();
                                if self.editing_quicklink.is_some() {
                                    reset = ui.button("Vazgeç").clicked();
                                }
                            });
                            ui.label(RichText::new("{query} sorguyla değiştirilir; sabit bağlantılar yalnızca tetikleyiciyle açılır.")
                                .color(self.secondary()).size(10.0));
                        });
                    ui.add_space(9.0);
                    ui.label(RichText::new("KAYITLI KISAYOLLAR")
                        .color(self.secondary()).size(self.scale(11.0)).strong());
                    if self.config.quicklinks.is_empty() {
                        ui.label(RichText::new("Henüz özel kısayol yok.").color(self.secondary()));
                    }
                    for (i, link) in self.config.quicklinks.iter().enumerate() {
                        egui::Frame::new().fill(Color32::from_black_alpha(45))
                            .corner_radius(9.0).inner_margin(Margin::symmetric(8, 7))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    badge(ui, "WEB");
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new(format!("{} · {}", link.alias, link.title))
                                            .size(self.scale(11.0)).strong().color(self.text()));
                                        ui.label(RichText::new(&link.url)
                                            .size(self.scale(10.0)).color(self.secondary()));
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.button("Sil").clicked() { remove = Some(i); }
                                        if ui.button("Düzenle").clicked() { edit = Some(i); }
                                    });
                                });
                            });
                        ui.add_space(4.0);
                    }
                });
            if reset {
                self.clear_quicklink_form();
            }
            if let Some(i) = edit {
                if let Some(link) = self.config.quicklinks.get(i).cloned() {
                    self.editing_quicklink = Some(i);
                    self.quicklink_alias = link.alias;
                    self.quicklink_title = link.title;
                    self.quicklink_url = link.url;
                    self.quicklink_copy_query = link.copy_query;
                    self.status = None;
                }
            }
            if let Some(i) = remove {
                self.config.quicklinks.remove(i);
                self.clear_quicklink_form();
                self.status = Some("Özel kısayol silindi.".into());
                self.save_config();
                self.rebuild();
            }
            if submit {
                self.save_quicklink_form();
            }
        }

        fn paint_background(&self, ui: &mut egui::Ui) {
            let rect = ui.max_rect();
            // Pencerenin tamamı: kenarda ekstra çerçeve/margin yok.
            ui.painter().rect_filled(rect, 16.0, self.bg());
            let Some(texture) = &self.background_texture else {
                return;
            };
            let dest = rect.size();
            let src = self.background_dimensions;
            if dest.x < 1.0 || dest.y < 1.0 || src.x < 1.0 || src.y < 1.0 {
                return;
            }
            let uv = cover_uv(src, dest);
            egui::Image::from_texture(texture)
                .uv(uv)
                .corner_radius(16.0)
                .paint_at(ui, rect);
            let shade = (self.config.dimming.clamp(0.0, 0.9) * 255.0).round() as u8;
            // Nötr, hafif mavi tonlu karartma resmi tamamen siyaha gömmez.
            ui.painter().rect_filled(
                rect,
                16.0,
                Color32::from_rgba_unmultiplied(9, 11, 16, shade),
            );
        }

        fn color_control(ui: &mut egui::Ui, name: &str, rgba: &mut [u8; 4]) -> bool {
            ui.horizontal(|ui| {
                ui.label(name);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // Color32 internally stores premultiplied channels; edit raw RGBA directly.
                    ui.color_edit_button_srgba_unmultiplied(rgba).changed()
                })
                .inner
            })
            .inner
        }

        fn settings_ui(&mut self, ui: &mut egui::Ui) {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Özelleştirme ve Temalar")
                        .color(self.text())
                        .size(self.scale(16.0))
                        .strong(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("Otomatik kaydedilir")
                            .color(self.secondary())
                            .size(10.0),
                    );
                });
            });
            ui.add_space(6.0);
            let mut dirty = false;
            let mut manually_changed = false;
            let mut layout_changed = false;
            let mut font_changed = false;
            egui::ScrollArea::vertical().id_salt("settings-scroll").max_height(301.0)
                .auto_shrink([false,false]).show(ui, |ui| {
                ui.label(RichText::new("HAZIR TEMALAR").color(self.secondary()).size(self.scale(11.0)).strong());
                ui.add_space(5.0);
                ui.horizontal_wrapped(|ui| {
                    for preset in settings::PRESETS {
                        let selected = self.config.theme == preset.name;
                        let button = egui::Button::new(RichText::new(preset.name).size(self.scale(11.0)))
                            .fill(if selected { self.accent() } else { self.panel() })
                            .corner_radius(egui::CornerRadius::same(8));
                        if ui.add(button).clicked() {
                            self.config.preset(preset);
                            self.background_texture = None;
                            dirty = true;
                        }
                    }
                });
                ui.add_space(9.0);
                egui::Frame::new().fill(Color32::from_black_alpha(45))
                    .corner_radius(10.0).inner_margin(Margin::same(10)).show(ui, |ui| {
                    ui.label(RichText::new("Kısayol Tuşu").strong().color(self.text()));
                    ui.horizontal(|ui| {
                        let label = if self.recording_key {
                            "Tuşlara basın... (Ctrl + Alt + Space)"
                        } else { "" };
                        if self.recording_key {
                            ui.label(RichText::new(label).color(self.accent()).size(12.0));
                        } else if ui.button(pretty_hotkey(self.active_hotkey)).clicked() {
                            self.recording_key = true;
                        }
                        if self.recording_key && ui.button("İptal").clicked() {
                            self.recording_key = false;
                        }
                    });
                    ui.label(RichText::new("Ctrl, Alt veya Shift + bir tuş. İki değiştirici de kullanılabilir.").color(self.secondary()).size(10.0));
                });
                ui.add_space(8.0);
                egui::Frame::new().fill(Color32::from_black_alpha(45))
                    .corner_radius(10.0).inner_margin(Margin::same(10)).show(ui, |ui| {
                    ui.label(RichText::new("Arka Plan ve Renkler").strong().color(self.text()));
                    manually_changed |= Self::color_control(ui, "Arka plan ve opaklık", &mut self.config.background);
                    manually_changed |= Self::color_control(ui, "Ana metin", &mut self.config.text);
                    manually_changed |= Self::color_control(ui, "İkincil metin", &mut self.config.secondary);
                    manually_changed |= Self::color_control(ui, "Vurgu rengi", &mut self.config.accent);
                    ui.horizontal(|ui| {
                        if ui.button("Arka plan resmi seç").clicked() {
                            self.select_background(ui.ctx().clone());
                        }
                        if self.config.image_path.is_some() && ui.button("Resmi kaldır").clicked() {
                            self.background_texture = None;
                            self.config.image_path = None;
                            manually_changed = true;
                        }
                    });
                    if let Some(path) = &self.config.image_path {
                        ui.label(RichText::new(path).color(self.secondary()).size(10.0));
                    }
                    if self.dialog_open { ui.spinner(); ui.label("Resim seçiliyor / yükleniyor..."); }
                    ui.horizontal(|ui| {
                        ui.label("Karartma");
                        manually_changed |= ui.add(egui::Slider::new(&mut self.config.dimming, 0.0..=0.90).show_value(true)).changed();
                    });
                });
                ui.add_space(8.0);
                egui::Frame::new().fill(Color32::from_black_alpha(45))
                    .corner_radius(10.0).inner_margin(Margin::same(10)).show(ui, |ui| {
                    ui.label(RichText::new("Boyut ve Düzen").strong().color(self.text()));
                    ui.horizontal(|ui| {
                        ui.label("Pencere genişliği");
                        // Sürüklerken viewport genişliği/konumu değişirse farenin
                        // slider üzerindeki koordinatı kayar ve değer 500/850'ye
                        // sıçrar. Önizlemeyi sürükle, bırakınca bir kez uygula.
                        ui.add(
                            egui::Slider::new(&mut self.width_preview, 500.0..=850.0)
                                .suffix(" px")
                        ).on_hover_text("İstediğin genişliği seç; fareyi bırakınca uygulanır.");
                    });
                    ui.horizontal(|ui| {
                        ui.label("Pencere konumu");
                        layout_changed |= ui.add(
                            egui::Slider::new(&mut self.config.vertical_position, 0.0..=1.0)
                                .custom_formatter(|x, _| format!("{:.0}%", x * 100.0))
                        ).on_hover_text("0%: yukarı · 100%: aşağı (üst ve alt dock alanları korunur)").changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Yazı ölçeği");
                        font_changed = ui.add(egui::Slider::new(&mut self.config.font_scale, 0.85..=1.20)
                            .custom_formatter(|x, _| format!("{:.0}%",x*100.0))).changed();
                        layout_changed |= font_changed;
                    });
                    layout_changed |= ui.checkbox(&mut self.config.quick_access, "Açılışta hızlı erişimleri göster").changed();
                });
                ui.add_space(6.0);
            });
            if (self.width_preview - self.config.width).abs() > 0.5
                && !ui.ctx().input(|i| i.pointer.any_down())
            {
                self.config.width = self.width_preview.round().clamp(500.0, 850.0);
                ui.ctx()
                    .send_viewport_cmd(ViewportCommand::InnerSize(egui::vec2(
                        self.config.width,
                        self.window_height,
                    )));
                layout_changed = true;
            }
            if dirty || manually_changed || layout_changed {
                if font_changed {
                    apply_font_scale(ui.ctx(), self.config.font_scale);
                }
                if manually_changed {
                    self.config.theme = "Özel Tema".into();
                }
                self.save_config();
                self.rebuild();
                self.update_height(ui.ctx());
                if layout_changed {
                    self.reposition(ui.ctx());
                }
            }
        }
    }

    impl eframe::App for Launcher {
        fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
            let ctx = ui.ctx().clone();
            match self.startup_frame {
                0 => {
                    // İlk kare gizliyken tüm palet içeriğini GPU'ya boya.
                    self.startup_frame = 1;
                    ctx.request_repaint();
                }
                1 => {
                    // Önceki kare artık hazır: aynı konumdaki pencereyi göster.
                    self.startup_frame = 2;
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                _ => {}
            }
            while let Ok(message) = self.rx.try_recv() {
                match message {
                    Msg::Toggle => {
                        self.hide(&ctx);
                        return;
                    }
                    Msg::Indexed(apps) => {
                        self.apps = apps;
                        self.rebuild();
                    }
                    Msg::Ip(text) => {
                        self.querying_ip = false;
                        match actions::copy(&text) {
                            Ok(()) => {
                                self.hide(&ctx);
                                return;
                            }
                            Err(error) => self.status = Some(format!("Pano hatası: {error}")),
                        }
                    }
                    Msg::ImageReady(result) => {
                        self.dialog_open = false;
                        match result {
                            Ok((path, image)) => {
                                self.background_dimensions =
                                    egui::vec2(image.size[0] as f32, image.size[1] as f32);
                                self.background_texture = Some(ctx.load_texture(
                                    "wallpaper",
                                    image,
                                    egui::TextureOptions::LINEAR,
                                ));
                                self.config.image_path = Some(path.to_string_lossy().to_string());
                                self.save_config();
                            }
                            Err(error) => self.status = Some(format!("Resim yüklenemedi: {error}")),
                        }
                    }
                    Msg::ImageCancelled => self.dialog_open = false,
                    Msg::AiFinished(result) => {
                        let notice = match result {
                            Ok(ai::Outcome::SubmittedDesktop) => "Soru masaüstü uygulamasına gönderildi.".to_owned(),
                            Ok(ai::Outcome::SubmittedBrowser) => "Soru tarayıcıya gönderildi.".to_owned(),
                            Ok(ai::Outcome::ManualPaste) => "Soru panoda hazır. Açılan uygulamadaki sohbet kutusuna Ctrl+V yapıştırıp Enter'a basın.".to_owned(),
                            Err(error) => format!("AI uygulaması açılamadı: {error}"),
                        };
                        self.notify_copy_message(notice);
                    }
                }
            }
            if !self.visible {
                return;
            }

            let focused = ctx.input(|i| i.viewport().focused.unwrap_or(false));
            let can_dismiss = !self.settings_open && !self.quicklinks_open && !self.dialog_open;
            if let Some(delay) = self.focus_dismiss.delay(Instant::now(), focused, can_dismiss) {
                if delay.is_zero() {
                    self.hide(&ctx);
                    return;
                }
                ctx.request_repaint_after(delay);
            }
            let was_recording = self.recording_key;
            if was_recording {
                self.record_hotkey(&ctx);
            }
            if ctx.input(|i| i.key_pressed(Key::F1)) && !was_recording {
                self.toggle_guide(&ctx);
            }
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                if was_recording {
                    self.recording_key = false;
                } else if self.quicklinks_open {
                    self.toggle_quicklinks(&ctx);
                } else if self.settings_open {
                    self.toggle_settings(&ctx);
                } else if self.guide_open {
                    self.toggle_guide(&ctx);
                } else {
                    self.hide(&ctx);
                }
                return;
            }
            self.update_height(&ctx);
            let down = ctx.input(|i| i.key_pressed(Key::ArrowDown));
            let up = ctx.input(|i| i.key_pressed(Key::ArrowUp));
            let enter = ctx.input(|i| i.key_pressed(Key::Enter));

            // eframe 0.37 root Ui zaten tüm viewport'u kapsar. Dışta sıfır
            // marginli tek katman; yalnızca içerik 14px içeri alınır.
            egui::Frame::NONE
                .inner_margin(Margin::ZERO)
                .outer_margin(Margin::ZERO)
                .show(ui, |ui| {
                    let outer_rect = ui.max_rect();
                    self.paint_background(ui);
                    egui::Frame::NONE
                        .inner_margin(Margin::same(14))
                        .show(ui, |ui| {
                            egui::Frame::NONE
                                .fill(if self.background_texture.is_some() {
                                    GLASS_HEADER
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .stroke(if self.background_texture.is_some() {
                                    Stroke::new(1.0, GLASS_EDGE)
                                } else {
                                    Stroke::NONE
                                })
                                .corner_radius(12.0)
                                .inner_margin(Margin::symmetric(7, 3))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (icon_rect, _) = ui.allocate_exact_size(
                                            egui::vec2(27.0, 40.0),
                                            egui::Sense::hover(),
                                        );
                                        let icon_center =
                                            icon_rect.center() + egui::vec2(-2.0, -1.5);
                                        let icon_color = Color32::from_rgb(175, 175, 185);
                                        ui.painter().circle_stroke(
                                            icon_center,
                                            7.0,
                                            Stroke::new(1.8, icon_color),
                                        );
                                        ui.painter().line_segment(
                                            [
                                                icon_center + egui::vec2(5.0, 5.0),
                                                icon_center + egui::vec2(11.0, 11.0),
                                            ],
                                            Stroke::new(1.8, icon_color),
                                        );
                                        let search_width = (self.config.width - 338.0).max(155.0);
                                        let search_font_size = self.scale(17.0);
                                        let text = TextEdit::singleline(&mut self.query)
                                            .hint_text("Uygulama ara, hesapla veya komut yaz...")
                                            .font(FontId::proportional(search_font_size))
                                            .frame(egui::Frame::NONE)
                                            .interactive(
                                                !self.guide_open
                                                    && !self.settings_open
                                                    && !self.quicklinks_open,
                                            )
                                            .desired_width(search_width);
                                        let response = ui.add_sized([search_width, 40.0], text);
                                        if self.request_focus {
                                            response.request_focus();
                                            self.request_focus = false;
                                        }
                                        if response.changed() {
                                            self.selected = 0;
                                            self.confirm = None;
                                            self.status = None;
                                            self.rebuild();
                                            self.update_height(&ctx);
                                        }
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                let (gear_rect, gear_response) = ui
                                                    .allocate_exact_size(
                                                        egui::vec2(28.0, 28.0),
                                                        egui::Sense::click(),
                                                    );
                                                let gear_center = gear_rect.center();
                                                let gear_color = if self.settings_open {
                                                    self.accent()
                                                } else {
                                                    self.text()
                                                };
                                                ui.painter().rect_filled(
                                                    gear_rect,
                                                    12.0,
                                                    if self.settings_open {
                                                        self.accent().gamma_multiply(0.22)
                                                    } else {
                                                        self.panel()
                                                    },
                                                );
                                                ui.painter().circle_stroke(
                                                    gear_center,
                                                    5.5,
                                                    Stroke::new(1.6, gear_color),
                                                );
                                                ui.painter().circle_stroke(
                                                    gear_center,
                                                    2.0,
                                                    Stroke::new(1.4, gear_color),
                                                );
                                                for n in 0..8 {
                                                    let angle =
                                                        n as f32 * std::f32::consts::TAU / 8.0;
                                                    let direction =
                                                        egui::vec2(angle.cos(), angle.sin());
                                                    ui.painter().line_segment(
                                                        [
                                                            gear_center + direction * 7.5,
                                                            gear_center + direction * 10.0,
                                                        ],
                                                        Stroke::new(2.0, gear_color),
                                                    );
                                                }
                                                if gear_response
                                                    .on_hover_text("Özelleştir ve Ayarlar")
                                                    .clicked()
                                                {
                                                    self.toggle_settings(&ctx);
                                                }
                                                ui.add_space(3.0);
                                                let help = egui::Button::new(
                                                    RichText::new("?")
                                                        .color(self.text())
                                                        .size(self.scale(15.0))
                                                        .strong(),
                                                )
                                                .fill(if self.guide_open {
                                                    self.accent().gamma_multiply(0.3)
                                                } else {
                                                    self.panel()
                                                })
                                                .stroke(Stroke::new(1.0, BORDER))
                                                .corner_radius(egui::CornerRadius::same(12))
                                                .min_size(egui::vec2(27.0, 27.0));
                                                if ui
                                                    .add(help)
                                                    .on_hover_text("Komut rehberi (F1)")
                                                    .clicked()
                                                {
                                                    self.toggle_guide(&ctx);
                                                }
                                                ui.add_space(3.0);
                                                let add = egui::Button::new(
                                                    RichText::new("+")
                                                        .color(if self.quicklinks_open {
                                                            self.accent()
                                                        } else {
                                                            self.text()
                                                        })
                                                        .size(self.scale(19.0))
                                                        .strong(),
                                                )
                                                .fill(if self.quicklinks_open {
                                                    self.accent().gamma_multiply(0.25)
                                                } else {
                                                    self.panel()
                                                })
                                                .stroke(Stroke::new(1.0, BORDER))
                                                .corner_radius(egui::CornerRadius::same(12))
                                                .min_size(egui::vec2(27.0, 27.0));
                                                if ui
                                                    .add(add)
                                                    .on_hover_text("Özel Kısayol Ekle / Yönet")
                                                    .clicked()
                                                {
                                                    self.toggle_quicklinks(&ctx);
                                                }
                                                ui.add_space(3.0);
                                                ui.label(
                                                    RichText::new(pretty_hotkey(
                                                        self.active_hotkey,
                                                    ))
                                                    .color(self.secondary())
                                                    .size(self.scale(11.0)),
                                                );
                                            },
                                        );
                                    });
                                }); // Yarı saydam arama şeridi
                            if self.query.trim().is_empty()
                                && !self.config.quick_access
                                && !self.settings_open
                                && !self.quicklinks_open
                                && !self.guide_open
                            {
                                return;
                            }
                            ui.add_space(4.0);
                            ui.separator();
                            ui.add_space(5.0);
                            if self.quicklinks_open {
                                self.quicklinks_ui(ui);
                            } else if self.settings_open {
                                self.settings_ui(ui);
                            } else if self.guide_open {
                                self.guide_ui(ui);
                            } else if self.quick_access() {
                                if self.background_texture.is_some() {
                                    shadowed_heading(
                                        ui,
                                        "HIZLI ERİŞİM",
                                        self.scale(10.0),
                                        self.secondary(),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new("HIZLI ERİŞİM")
                                            .color(self.secondary())
                                            .size(10.0)
                                            .strong(),
                                    );
                                }
                                ui.add_space(4.0);
                                egui::Grid::new("quick-access-grid")
                                    .num_columns(if self.config.width < 600.0 { 1 } else { 2 })
                                    .spacing([8.0, 6.0])
                                    .show(ui, |ui| {
                                        for i in 0..4 {
                                            let row = self.results[i].clone();
                                            self.quick_tile(ui, &row, i);
                                            if self.config.width < 600.0 || i % 2 == 1 {
                                                ui.end_row();
                                            }
                                        }
                                    });
                            } else {
                                let visible_rows = self.results.len().min(7).max(1);
                                let list_height =
                                    (visible_rows as f32 * RESULT_ROW_HEIGHT).min(315.0);
                                egui::ScrollArea::vertical()
                                    .max_height(list_height)
                                    .auto_shrink([false; 2])
                                    .show(ui, |ui| {
                                        if self.results.is_empty() {
                                            ui.label(
                                                RichText::new("Sonuç bulunamadı")
                                                    .color(self.secondary()),
                                            );
                                        }
                                        for i in 0..self.results.len().min(7) {
                                            let row = self.results[i].clone();
                                            self.row_ui(ui, &row, i);
                                            ui.add_space(2.0);
                                        }
                                    });
                            }
                            if self.query.trim().is_empty()
                                && !self.config.quick_access
                                && !self.settings_open
                                && !self.quicklinks_open
                                && !self.guide_open
                            {
                                return;
                            }
                            ui.add_space(5.0);
                            ui.separator();
                            ui.horizontal(|ui| {
                                if let Some(status) = &self.status {
                                    ui.label(
                                        RichText::new(status)
                                            .color(Color32::from_rgb(249, 188, 120))
                                            .size(11.0),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} uygulama indekslendi",
                                            self.apps.len()
                                        ))
                                        .color(self.secondary())
                                        .size(11.0),
                                    );
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let hint = if self.quicklinks_open {
                                        "Esc  ·  Özel kısayollardan çık"
                                    } else if self.settings_open {
                                        "Esc  ·  Ayarlardan çık"
                                    } else if self.guide_open {
                                        "F1 / Esc  ·  Rehberi kapat"
                                    } else {
                                        "Yön tuşları  ·  Enter  ·  Esc  ·  F1 Yardım"
                                    };
                                    ui.label(
                                        RichText::new(hint)
                                            .color(self.secondary())
                                            .size(self.scale(11.0)),
                                    );
                                });
                            });
                        }); // 14px içerik payı; dış arka plana uygulanmaz
                    ui.painter().rect_stroke(
                        outer_rect.shrink(0.5),
                        16.0,
                        Stroke::new(1.0, OUTER_BORDER),
                        egui::StrokeKind::Inside,
                    );
                });
            if !self.guide_open
                && !self.settings_open
                && !self.quicklinks_open
                && down
                && !self.results.is_empty()
            {
                self.selected = (self.selected + 1) % self.results.len().min(7);
            }
            if !self.guide_open
                && !self.settings_open
                && !self.quicklinks_open
                && up
                && !self.results.is_empty()
            {
                self.selected =
                    (self.selected + self.results.len().min(7) - 1) % self.results.len().min(7);
            }
            if !self.guide_open && !self.settings_open && !self.quicklinks_open && enter {
                self.execute(&ctx);
            }
        }
    }

    pub fn run() -> eframe::Result {
        let config = Config::load();
        if !Config::path().exists() {
            let _ = config.save();
        }
        let manager = GlobalHotKeyManager::new().expect("Global hotkey manager oluşturulamadı");
        let default = super::default_hotkey();
        let preferred = parse_hotkey(&config.hotkey).unwrap_or(default);
        let registered = [preferred, default]
            .into_iter()
            .find(|key| manager.register(*key).is_ok());
        let hotkey = registered.unwrap_or(preferred);
        let hotkey_id = Arc::new(AtomicU32::new(registered.map_or(0, |key| key.id())));

        // EXE ikonuna ek olarak Windows görev çubuğu / Alt+Tab penceresine de uygula.
        let icon_bytes = include_bytes!("../../assets/command-palette.png");
        let icon = image::load_from_memory(icon_bytes)
            .expect("Gömülü uygulama ikonu okunamadı")
            .into_rgba8();
        let (icon_width, icon_height) = icon.dimensions();
        let icon_data = egui::IconData {
            rgba: icon.into_raw(),
            width: icon_width,
            height: icon_height,
        };
        // Win32 ilk pencereyi (0, 0)'da kurmasın. Dış konumu pencere
        // oluşturulurken ayarlamak ilk karedeki yer değiştirmeyi de önler.
        let (initial_x, initial_y) = windows::launcher_position(
            config.width,
            INITIAL_HEIGHT,
            config.vertical_position,
        );
        let viewport = egui::ViewportBuilder::default()
            .with_icon(icon_data)
            .with_position(egui::pos2(initial_x, initial_y))
            .with_inner_size(egui::vec2(config.width, INITIAL_HEIGHT))
            .with_min_inner_size(egui::vec2(500.0, 75.0))
            .with_max_inner_size(egui::vec2(850.0, MAX_HEIGHT))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_title("Umay Dock · Hızlı Komut Paleti");
        let options = eframe::NativeOptions {
            viewport,
            ..Default::default()
        };
        let (tx, rx) = mpsc::channel();
        let listener_id = hotkey_id.clone();
        eframe::run_native(
            "Umay Dock · Hızlı Komut Paleti",
            options,
            Box::new(move |cc| {
                let ctx = cc.egui_ctx.clone();
                let send_toggle = tx.clone();
                let event_ctx = cc.egui_ctx.clone();
                thread::spawn(move || {
                    use windows_sys::Win32::System::Threading::{OpenEventW, WaitForSingleObject};
                    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
                    let name: Vec<u16> = "Local\\UmayDock.CommandPalette.Toggle\0".encode_utf16().collect();
                    // Olay nesnesi üst süreç tarafından, palet açılmadan önce oluşturulur.
                    let event = unsafe { OpenEventW(0x0010_0000, 0, name.as_ptr()) };
                    if !event.is_null() {
                        loop {
                            if unsafe { WaitForSingleObject(event, 1000) } == WAIT_OBJECT_0 {
                                if send_toggle.send(Msg::Toggle).is_err() { break; }
                                event_ctx.request_repaint();
                            }
                        }
                        unsafe { CloseHandle(event); }
                    }
                });
                let send_hotkey = tx.clone();
                thread::spawn(move || {
                    let receiver = GlobalHotKeyEvent::receiver();
                    while let Ok(event) = receiver.recv() {
                        if event.id == listener_id.load(Ordering::SeqCst)
                            && event.state == global_hotkey::HotKeyState::Pressed
                        {
                            if send_hotkey.send(Msg::Toggle).is_err() {
                                break;
                            }
                            ctx.request_repaint();
                        }
                    }
                });
                let send_apps = tx.clone();
                let ctx_apps = cc.egui_ctx.clone();
                thread::spawn(move || {
                    let _ = send_apps.send(Msg::Indexed(index::scan()));
                    ctx_apps.request_repaint();
                });
                let mut launcher = Launcher::new(
                    cc,
                    rx,
                    tx.clone(),
                    config,
                    manager,
                    hotkey,
                    hotkey_id,
                    registered.is_some(),
                );
                launcher.show(&cc.egui_ctx);
                Ok(Box::new(launcher))
            }),
        )
    }
}

#[cfg(windows)]
pub fn run() -> eframe::Result {
    launcher::run()
}

pub(crate) fn default_hotkey() -> global_hotkey::hotkey::HotKey {
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    HotKey::new(Some(Modifiers::ALT), Code::Space)
}

pub(crate) fn configured_hotkey() -> global_hotkey::hotkey::HotKey {
    launcher::parse_hotkey(&settings::Config::load().hotkey).unwrap_or_else(default_hotkey)
}
