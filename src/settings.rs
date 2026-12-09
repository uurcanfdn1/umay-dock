use super::*;
pub const PAGE_COUNT: usize = 14;
pub const fn default_wallpaper_choice() -> u8 { 0 }
pub const QUICK: usize = 8;
const DOCK: usize = 9;
const TOP: usize = 10;
const APPEARANCE: usize = 11;
const CLOCK: usize = 12;
const PANELS: usize = 13;
const SECTIONS: [(usize, &str, &str); 7] = [
    (QUICK, "Genel Bakış", "\u{E80F}"),
    (APPEARANCE, "Görünüm", "\u{E790}"),
    (DOCK, "Alt Dock", "\u{E71D}"),
    (TOP, "Üst Çubuk", "\u{ECAA}"),
    (5, "Başlat ve Paneller", "\u{E8A7}"),
    (0, "Ekranlar", "\u{E7F4}"),
    (6, "Sistem", "\u{E713}"),
];
const PAGE_NAMES: [&str; PAGE_COUNT] = [
    "Ekranlar",
    "Müzik",
    "Dock ölçüleri",
    "Sabit uygulamalar",
    "Gelişmiş dock",
    "Başlat ve Paneller",
    "Sistem",
    "Çubuk bileşenleri",
    "Genel Bakış",
    "Alt Dock",
    "Üst Çubuk",
    "Görünüm",
    "Saat ve tarih",
    "Panel stilleri",
];
const DOCK_TABS: &[(usize, &str)] = &[
    (DOCK, "Temel"),
    (3, "Sabit uygulamalar"),
    (2, "Ölçüler"),
    (4, "Gelişmiş"),
];
const TOP_TABS: &[(usize, &str)] = &[
    (TOP, "Yerleşim"),
    (CLOCK, "Saat ve tarih"),
    (1, "Müzik"),
    (7, "Bileşenler"),
];
const START_TABS: &[(usize, &str)] = &[(5, "Başlat"), (PANELS, "Panel stilleri")];
const DESCRIPTIONS: [&str; PAGE_COUNT] = [
    "Her ekranda hangi Umay Dock yüzeylerinin görüneceğini seç.",
    "Medya kaynağını, renkleri ve oynatma göstergesini kişiselleştir.",
    "Simge aralığını ve alt dock’un boyutlarını ayarla.",
    "Dock’taki sabit uygulamaları ekle, kaldır ve sırala.",
    "Kenarlığı ve fareyle açılma alanını ayarla.",
    "Başlat menüsündeki kısayolları ve sık kullanılanları yönet.",
    "Başlangıç, güncellemeler ve ayarları sıfırlama seçenekleri.",
    "Uyumlu Windows bileşenlerini üst çubuğa taşı.",
    "Ekranlarına ve sık değiştirdiğin ayarlara buradan ulaş.",
    "Alt dock’un görünümünü ve pencere davranışını ayarla.",
    "Üst çubuğun boyutunu, görünümünü ve hava durumunu ayarla.",
    "Renkleri, ayarlar temasını ve animasyonları kişiselleştir.",
    "Ortadaki saatte gösterilen bilgileri seç.",
    "Başlat, tepsi ve ses panelinin arka planını ayrı ayrı ayarla.",
];
const SEARCH: (f32, f32, f32, f32) = (18., 74., 216., 37.);
const SEARCH_TEXT_X: f32 = 54.;
const QUICK_LINKS: [(usize, &str, &str, &str); 6] = [
    (APPEARANCE, "Görünüm", "Tema ve renkler", "\u{E790}"),
    (DOCK, "Alt Dock", "Simgeler ve düzen", "\u{E71D}"),
    (TOP, "Üst Çubuk", "Saat, notch, hava", "\u{ECAA}"),
    (5, "Başlat", "Arama ve paneller", "\u{E8A7}"),
    (CLOCK, "Saat ve tarih", "Biçim ve bilgiler", "\u{E787}"),
    (6, "Sistem", "Başlangıç, güncelleme", "\u{E713}"),
];
fn quick_link(index: usize) -> Region {
    (245. + (index % 3) as f32 * 170., 497. + (index / 3) as f32 * 74., 166., 68.)
}
const SEARCH_ROWS: usize = 9;
const SEARCH_TOP: f32 = 113.;
const SEARCH_STEP: f32 = 57.;
const SIDEBAR_TOP: f32 = 136.;
const SIDEBAR_GROUP_HEIGHT: f32 = 44.;
const SIDEBAR_CHILD_HEIGHT: f32 = 29.;
type Region = (f32, f32, f32, f32);

#[derive(Clone, Copy)]
struct SidebarItem {
    page: usize,
    y: f32,
    child: bool,
}

// Keep the detailed pages discoverable in the left rail. Only the currently
// selected group expands, so all seven main categories remain visible at once.
fn sidebar_items(page: usize) -> Vec<SidebarItem> {
    let mut y = SIDEBAR_TOP;
    let mut items = Vec::with_capacity(11);
    for &(root, _, _) in &SECTIONS {
        items.push(SidebarItem {
            page: root,
            y,
            child: false,
        });
        y += SIDEBAR_GROUP_HEIGHT;
        if section(page) == root {
            for &(subpage, _) in tabs(root) {
                items.push(SidebarItem {
                    page: subpage,
                    y,
                    child: true,
                });
                y += SIDEBAR_CHILD_HEIGHT;
            }
        }
    }
    items
}

fn sidebar_label(page: usize) -> &'static str {
    tabs(page)
        .iter()
        .find_map(|&(id, label)| (id == page).then_some(label))
        .unwrap_or(PAGE_NAMES[page])
}
#[derive(Default)]
pub struct Navigation {
    query: String,
    edit: search_edit::Edit,
    focused: bool,
    row: usize,
    spotlight: Option<Region>,
    scroll: f32,
    // Wheel input can arrive much faster than a layered-window GDI+ present.
    // Aggregate pending input and draw once from the normal message queue.
    scroll_redraw_pending: bool,
    spotlight_label: Option<String>,
    hovered: Option<usize>,
    expanded_pages: [bool; PAGE_COUNT],
    sidebar_expanded: bool,
    info_label: Option<String>,
    screen_drag: Option<DisplayDrag>,
    screen_layout: Option<Vec<DisplayPlacement>>,
    screen_layout_expanded: bool,
    screen_layout_zoom: f32,
    screen_layout_pan: (f32, f32),
    screen_layout_pan_drag: Option<(f32, f32, f32, f32)>,
    screen_choice: Option<DisplayChoice>,
    display_modal_last_seconds: Option<u64>,
}
fn section(page: usize) -> usize {
    if DOCK_TABS.iter().any(|&(id, _)| id == page) {
        DOCK
    } else if TOP_TABS.iter().any(|&(id, _)| id == page) {
        TOP
    } else if START_TABS.iter().any(|&(id, _)| id == page) {
        5
    } else {
        page
    }
}
fn tabs(page: usize) -> &'static [(usize, &'static str)] {
    match section(page) {
        DOCK => DOCK_TABS,
        TOP => TOP_TABS,
        5 => START_TABS,
        _ => &[],
    }
}
fn within(x: f32, y: f32, (left, top, width, height): Region) -> bool {
    (left..left + width).contains(&x) && (top..top + height).contains(&y)
}

#[derive(Clone, Copy)]
struct Setting {
    page: usize,
    label: &'static str,
    terms: &'static str,
    y: f32,
    h: f32,
}
const fn entry(page: usize, label: &'static str, terms: &'static str, y: f32, h: f32) -> Setting {
    Setting {
        page,
        label,
        terms,
        y,
        h,
    }
}
const INDEX: &[Setting] = &[
    entry(0, "Ekran seçimi", "monitör ikinci ekran ana", 119., 82.),
    entry(6, "Hızlı Komut Paleti", "komut paleti arama launcher alt space etkin", 361., 43.),
    entry(6, "WinSS ekran görüntüsü", "screenshot snipping printscreen ekran yakalama", 415., 43.),
    entry(6, "Windows etkinleştirme", "lisans dijital lisans microsoft hesabı ürün anahtarı aktivasyon windows etkinleştir", 0., 0.),
    entry(
        0,
        "Bu ekranda Umay Dock’u kullan",
        "monitör ikinci ekran kapat etkinleştir",
        229.,
        45.,
    ),
    entry(0, "Bu ekranda üst çubuk", "monitör etkin kapalı", 291., 44.),
    entry(0, "Bu ekranda notch", "monitör etkin kapalı", 344., 44.),
    entry(0, "Bu ekranda dock", "monitör etkin kapalı", 397., 44.),
    entry(
        DOCK,
        "Dock simge boyutu",
        "ikon icon büyüt küçült",
        113.,
        46.,
    ),
    entry(
        DOCK,
        "Dock sürekli açık",
        "otomatik gizle görünür hep",
        169.,
        42.,
    ),
    entry(
        DOCK,
        "Açık pencere önizlemeleri",
        "dock hover thumbnail",
        221.,
        42.,
    ),
    entry(
        DOCK,
        "Windows görev çubuğunu gizle",
        "taskbar dock görünür",
        273.,
        42.,
    ),
    entry(
        DOCK,
        "Dock görünümü ve rengi",
        "tema cam buzlu koyu",
        335.,
        42.,
    ),
    entry(DOCK, "Dock saydamlığı", "şeffaflık opacity blur", 390., 48.),
    entry(
        DOCK,
        "Dock köşe yuvarlaklığı",
        "oval keskin kare kenar ovallik radius",
        453.,
        48.,
    ),
    entry(
        3,
        "Dock’a uygulama ekle",
        "sabit kısayol ikon pin",
        110.,
        38.,
    ),
    entry(
        3,
        "Windows sabitlenenlerini yeniden al",
        "görev çubuğu taskbar uygulama içe aktar",
        550.,
        42.,
    ),
    entry(2, "Simge aralığı", "dock ikon boşluk ölçü", 120., 46.),
    entry(2, "Dock iç boşluğu", "kenar padding", 192., 46.),
    entry(2, "Dock yüksekliği", "kalınlık ölçü", 264., 46.),
    entry(2, "Dock gizlenme gecikmesi", "süre bekleme", 336., 46.),
    entry(2, "Dock açılma gecikmesi", "süre bekleme", 408., 46.),
    entry(4, "Dock kenarlığı", "dış sınır border aç kapat", 106., 42.),
    entry(4, "Kenarlık rengi", "dock renk", 162., 38.),
    entry(4, "Kenarlık kalınlığı", "çerçeve genişlik", 225., 46.),
    entry(4, "Dock’un alt kenara uzaklığı", "mesafe ofset", 305., 46.),
    entry(
        4,
        "Dock açılma alanı genişliği",
        "kenar fare tetikleme",
        455.,
        46.,
    ),
    entry(
        4,
        "Dock açılma alanı yüksekliği",
        "kenar fare tetikleme",
        525.,
        46.,
    ),
    entry(TOP, "Üst çubuk yüksekliği", "kalınlık boyut", 113., 46.),
    entry(
        TOP,
        "Üst çubuk sürekli açık",
        "otomatik gizle görünür hep",
        169.,
        42.,
    ),
    entry(
        TOP,
        "Üst çubuk ve notch görünümü",
        "tema cam buzlu koyu renk",
        231.,
        42.,
    ),
    entry(
        TOP,
        "Üst çubuk ve notch saydamlığı",
        "şeffaflık opacity blur",
        286.,
        48.,
    ),
    entry(
        TOP,
        "Kapalı müzik alanı boyutu",
        "notch genişlik",
        351.,
        46.,
    ),
    entry(TOP, "Açık notch boyutu", "genişlik", 417., 46.),
    entry(
        TOP,
        "Hava durumu şehri",
        "şehir konum tahmin weather",
        494.,
        38.,
    ),
    entry(1, "Albüm rengi", "parlama glow notch", 125., 43.),
    entry(1, "Parlama yoğunluğu", "albüm renk glow", 182., 46.),
    entry(1, "Müzik göstergesi", "gif animasyon dans", 250., 43.),
    entry(1, "Medya kaynağı önceliği", "spotify youtube", 319., 69.),
    entry(
        7,
        "Üst çubuk bileşenleri",
        "pil battery hub taskbar",
        110.,
        38.,
    ),
    entry(
        5,
        "Win tuşuyla Umay Dock Başlat’ı aç",
        "windows başlat menüsü klavye orijinal",
        110.,
        45.,
    ),
    entry(5, "Başlat’ta İndirilenler", "klasör kısayol", 164., 42.),
    entry(5, "Başlat’ta Belgeler", "klasör kısayol", 214., 42.),
    entry(
        PANELS,
        "Başlat görünümü ve saydamlığı",
        "buzlu cam blur",
        210.,
        62.,
    ),
    entry(
        PANELS,
        "Sistem tepsisi saydamlığı",
        "tray simge buzlu cam blur",
        287.,
        62.,
    ),
    entry(
        PANELS,
        "Sistem tepsisi simge boyutu",
        "okla açılan tepsi ikon boyutu büyüt küçült",
        555.,
        46.,
    ),
    entry(
        PANELS,
        "Bir satırda en fazla ikon",
        "sistem tepsisi yan yana ikon sütun sayısı maksimum grid",
        611.,
        45.,
    ),
    entry(
        PANELS,
        "Ses paneli saydamlığı",
        "karıştırıcı mixer buzlu cam blur",
        364.,
        62.,
    ),
    entry(
        PANELS,
        "Panel köşe yuvarlaklığı",
        "notch başlat tepsi önizleme oval keskin kare ovallik radius",
        465.,
        48.,
    ),
    entry(
        DOCK,
        "Büyütülmüş pencerede dock’u genişlet",
        "tam ekran alt arka plan",
        520.,
        40.,
    ),
    entry(6, "Otomatik güncelle", "sürüm update", 107., 43.),
    entry(
        6,
        "Güncellemeleri denetle",
        "sürüm indir yükle github",
        218.,
        38.,
    ),
    entry(
        6,
        "Windows ile başlat",
        "açılış otomatik başlangıç",
        282.,
        43.,
    ),
    entry(
        APPEARANCE,
        "Windows temasını izle",
        "renk sistem açık koyu",
        224.,
        43.,
    ),
    entry(APPEARANCE, "Animasyonlar", "geçiş hareket", 434., 43.),
    entry(
        APPEARANCE,
        "Ayarlar penceresinde buzlu cam",
        "saydamlık şeffaflık blur",
        381.,
        43.,
    ),
    entry(6, "Varsayılana dön", "sıfırla fabrika ayarları", 617., 34.),
    entry(
        APPEARANCE,
        "Ayarlar teması",
        "görünüm sistem açık koyu karanlık tema",
        125.,
        75.,
    ),
    entry(
        APPEARANCE,
        "Vurgu rengi",
        "renk palet özel renk accent",
        280.,
        82.,
    ),
    entry(CLOCK, "Tarihi göster", "saat gün ay takvim", 220., 41.),
    entry(CLOCK, "Saniyeleri göster", "saat saniye", 273., 41.),
    entry(CLOCK, "24 saat biçimi", "12 saat format öö ös", 326., 41.),
    entry(
        CLOCK,
        "Medya göstergesi",
        "saat simge müzik oynatma",
        379.,
        41.,
    ),
    entry(
        5,
        "Sık kullanılan uygulamalar",
        "başlat öneriler geçmiş",
        264.,
        41.,
    ),
];
fn search(query: &str) -> Vec<&'static Setting> {
    let query = search_edit::fold_search(query);
    let parts: Vec<_> = query.split_whitespace().collect();
    if parts.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<_> = INDEX
        .iter()
        .filter_map(|item| {
            let name = search_edit::fold_search(item.label);
            let terms = search_edit::fold_search(&format!(
                "{} {} {}",
                item.label,
                item.terms,
                PAGE_NAMES[section(item.page)]
            ));
            if !parts.iter().all(|part| terms.contains(part)) {
                return None;
            }
            let rank = if name == query
                || name
                    .strip_prefix(&query)
                    .is_some_and(|suffix| suffix.starts_with(' '))
            {
                0
            } else if name.starts_with(&query) {
                1
            } else if name.contains(&query) {
                2
            } else {
                3
            };
            Some((rank, item))
        })
        .collect();
    hits.sort_by_key(|(rank, _)| *rank);
    hits.into_iter().map(|(_, item)| item).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_first_run_task_finds_its_control() {
        let icon = search("ikon boyutu");
        assert_eq!((icon[0].page, icon[0].y), (DOCK, 113.));
        assert_eq!(search("ikinci ekran")[0].page, 0);
        let win = search("WIN");
        assert_eq!((win[0].page, win[0].y), (5, 110.));
        assert!(search("   ").is_empty());
    }

    #[test]
    fn new_options_preserve_existing_defaults_and_have_search_destinations() {
        let config: Config = serde_json::from_str("{}").unwrap();
        assert!(config.dock_fill_maximized && config.start_frequent);
        assert!(config.clock_options.show_date && config.clock_options.media_indicator);
        assert_eq!(search("saniyeleri göster")[0].page, CLOCK);
        assert_eq!(search("tepsi saydamlığı")[0].page, PANELS);
        assert_eq!(search("tepsi simge boyutu")[0].page, PANELS);
        assert_eq!(search("satırda en fazla ikon")[0].page, PANELS);
        assert_eq!(search("vurgu rengi")[0].page, APPEARANCE);
        let restored: Config = serde_json::from_str(
            r#"{"settings_theme":"dark","clock_options":{"show_seconds":true},"start_frequent":false}"#,
        ).unwrap();
        assert!(restored.settings_theme == WindowTheme::Dark);
        assert!(restored.clock_options.show_seconds && restored.clock_options.show_date);
        assert!(!restored.start_frequent);
    }

    #[test]
    fn older_monitor_preferences_remain_enabled() {
        let old: MonitorPrefs =
            serde_json::from_str(r#"{"top":true,"notch":false,"dock":true}"#).unwrap();
        assert!(old.enabled && old.top && !old.notch && old.dock);
    }

    #[test]
    fn corner_settings_use_release_defaults_and_allow_square_corners() {
        let defaults: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(defaults.panel_radius(20.), 40.);
        assert!((defaults.dock_radius(150., 60.) - 19.8).abs() < 0.001);
        let sharp = Config {
            panel_roundness: 0,
            dock_roundness: 0,
            ..defaults
        };
        assert_eq!(sharp.panel_radius(20.), 0.);
        assert_eq!(sharp.dock_radius(150., 60.), 0.);
    }
    #[test]
    fn tray_icon_size_is_backward_compatible_and_persistent() {
        let old: Config = serde_json::from_str(r#"{"icon_size":42}"#).unwrap();
        assert_eq!(old.tray_icon_size, 16.);
        assert_eq!(old.tray_max_columns, 5);
        let mut updated = old;
        updated.tray_icon_size = 26.;
        updated.tray_max_columns = 7;
        let saved = serde_json::to_string(&updated).unwrap();
        let restored: Config = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.tray_icon_size, 26.);
        assert_eq!(restored.tray_max_columns, 7);
        assert_eq!(restored.icon_size, 42., "Dock icons must stay independent");
    }
}
use windows_sys::Win32::UI::Controls::Dialogs::*;

const START_TRANSPARENCY_SLIDER: i32 = 24;
const TRAY_TRANSPARENCY_SLIDER: i32 = 25;
const MIXER_TRANSPARENCY_SLIDER: i32 = 26;
const DOCK_ROUNDNESS_SLIDER: i32 = 27;
const PANEL_ROUNDNESS_SLIDER: i32 = 28;
const TRAY_ICON_SIZE_SLIDER: i32 = 29;
const TRAY_COLUMNS_SLIDER: i32 = 30;
const START_TRANSPARENCY_Y: f32 = 251.;
const TRAY_TRANSPARENCY_Y: f32 = 328.;
const MIXER_TRANSPARENCY_Y: f32 = 405.;
const DOCK_ROUNDNESS_Y: f32 = 478.;
const PANEL_ROUNDNESS_Y: f32 = 490.;
const TRAY_ICON_SIZE_Y: f32 = 578.;
const TRAY_COLUMNS_Y: f32 = 632.;
const GIF_CHOICES_Y: f32 = 256.;

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum WindowTheme {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct ClockOptions {
    pub show_date: bool,
    pub show_seconds: bool,
    pub twenty_four_hours: bool,
    pub media_indicator: bool,
}

impl Default for ClockOptions {
    fn default() -> Self {
        Self {
            show_date: true,
            show_seconds: false,
            twenty_four_hours: true,
            media_indicator: true,
        }
    }
}

const THEMES: [(WindowTheme, &str); 3] = [
    (WindowTheme::System, "Sistem"),
    (WindowTheme::Dark, "Koyu"),
    (WindowTheme::Light, "Açık"),
];
const ACCENTS: [u32; 6] = [
    0xff55cfbf, 0xff6ba6ff, 0xffb692f0, 0xffef91ac, 0xfff5bd75, 0xffa9ca77,
];

fn theme_button(index: usize) -> Region {
    (245. + index as f32 * 170., 163., 160., 34.)
}

fn accent_button(index: usize) -> Region {
    (255. + index as f32 * 54., 321., 38., 38.)
}

fn switch_description(label: &str) -> Option<&'static str> {
    Some(match label {
        "Dock sürekli açık" => "Alt dock’u normal pencerelerde görünür tut.",
        "Açık pencere önizlemeleri" => {
            "Açık uygulamanın üzerinde bekleyince pencerelerini göster."
        }
        "Büyütülmüş pencerede dock’u genişlet" => {
            "Dock arka planı iki ekran kenarına kadar uzanır."
        }
        "Windows görev çubuğunu gizle" => "Umay Dock etkin ekranlarda Windows çubuğunu gizle.",
        "Üst çubuk sürekli açık" => "Üst çubuğu normal pencerelerde görünür tut.",
        "Win tuşuyla Umay Dock Başlat’ı aç" => {
            "Windows tuşu, Umay’ın uygulama menüsünü açar."
        }
        "Başlat’ta İndirilenler" => "İndirilenler klasörünü menünün altına ekle.",
        "Başlat’ta Belgeler" => "Belgeler klasörünü menünün altına ekle.",
        "Sık kullanılan uygulamalar" => "Uygulama kullanımına göre Başlat’ta öneriler göster.",
        "Otomatik güncelle" => "Yeni Umay Dock sürümlerini arka planda denetle.",
        "Windows ile başlat" => "Oturum açtığında Umay Dock otomatik açılsın.",
        "Hızlı Komut Paleti" => "Alt+Space ile arama ve komut penceresini etkinleştir.",
        "WinSS ekran görüntüsü" => "Alan seçme, düzenleme, kopyalama ve kaydetmeyi etkinleştir.",
        "Windows temasını izle" => "Üst çubuk, dock ve vurgu için sistem renklerini kullan.",
        "Animasyonlar" => "Panel geçişlerini ve medya hareketini etkinleştir.",
        "Ayarlar penceresinde buzlu cam" => "Ayarlar penceresinin arkasına bulanıklık uygula.",
        "Tarihi göster" => "Gün ve ayı saatin yanında göster.",
        "Saniyeleri göster" => "Saatin sonuna saniyeleri ekle.",
        "24 saat biçimi" => "Kapalıyken 12 saat ve ÖÖ/ÖS kullanılır.",
        "Medya göstergesi" => "Oynatma sırasında saatin yanında medya simgesini göster.",
        "Bu ekranda Umay Dock’u kullan" => "Seçili ekranda Umay Dock yüzeylerini etkinleştir.",
        _ => return None,
    })
}

enum ColorTarget {
    Dock,
    Top,
    Accent,
}

struct Ui {
    surface: u32,
    panel: u32,
    card: u32,
    fg: u32,
    muted: u32,
    accent: u32,
}
impl Ui {
    fn new(config: &Config) -> Self {
        let light = match config.settings_theme {
            WindowTheme::System => theme::system().light,
            WindowTheme::Dark => false,
            WindowTheme::Light => true,
        };
        // GNOME-style quiet surfaces with KDE-style accent feedback.
        let surface = if light { 0xfff7f8fb } else { 0xff141820 };
        Self {
            surface,
            panel: if light { 0xffedf0f5 } else { 0xff1a2029 },
            card: if light { 0xffe8ecf2 } else { 0xff252c37 },
            fg: theme::foreground(surface),
            muted: theme::muted(surface),
            accent: theme::normalize_accent(config.accent),
        }
    }
}
unsafe fn toggle(c: &Canvas, x: f32, y: f32, on: bool, ui: &Ui) {
    c.rect(
        x,
        y,
        41.,
        23.,
        11.5,
        if c.pressed(x - 7., y - 7., 55., 37.) {
            theme::mix(ui.surface, ui.fg, 0.10)
        } else if on {
            ui.accent
        } else {
            theme::mix(ui.surface, ui.fg, 0.2)
        },
    );
    c.circle(
        x + if on { 21. } else { 3. },
        y + 3.,
        17.,
        if on {
            theme::foreground(ui.accent)
        } else {
            ui.muted
        },
    );
}
unsafe fn button(c: &Canvas, x: f32, y: f32, w: f32, label: &str, on: bool, ui: &Ui) {
    c.rect(
        x,
        y,
        w,
        34.,
        10.,
        if c.pressed(x, y, w, 34.) {
            theme::mix(ui.surface, ui.fg, 0.025)
        } else if on {
            theme::mix(ui.card, ui.accent, 0.23)
        } else {
            ui.card
        },
    );
    if on {
        c.focus_outline(x, y, w, 34., 10., theme::alpha(ui.accent, 100));
    }
    c.text_line(label, x + 12., y + 7., w - 20., 13., ui.fg, on);
}
unsafe fn range(
    c: &Canvas,
    y: f32,
    label: &str,
    value: f32,
    min: f32,
    max: f32,
    suffix: &str,
    ui: &Ui,
) {
    // A continuous grouped control with a named value, while preserving the
    // original slider geometry and its click/drag targets.
    c.rect(245., y - 29., 506., 54., 12., ui.card);
    c.text_line(label, 259., y - 24., 412., 13., ui.fg, true);
    c.line(259., y, 661., y, 4., theme::mix(ui.surface, ui.fg, 0.18));
    let x = 259. + 402. * ((value - min) / (max - min)).clamp(0., 1.);
    c.line(259., y, x, y, 4., ui.accent);
    let knob = if c.pressed(259., y - 14., 402., 28.) {
        9.
    } else {
        12.
    };
    c.circle(x - knob / 2., y - knob / 2., knob, ui.accent);
    c.text(
        &if max <= 8. {
            format!("{:.1}{}", value, suffix)
        } else {
            format!("{:.0}{}", value, suffix)
        },
        686.,
        y - 9.,
        83.,
        12.,
        ui.fg,
        false,
    );
}
impl App {
    /// A deliberate Umay style selection also updates Windows once. External
    /// Windows theme changes never write back to the Umay preference.
    unsafe fn choose_settings_style(&mut self, style: WindowTheme) {
        self.config.settings_theme = style;
        let windows_light = match style {
            WindowTheme::Dark => Some(false),
            WindowTheme::Light => Some(true),
            WindowTheme::System => None,
        };
        if let Some(light) = windows_light {
            if let Err(reason) = theme::set_windows_color_mode(light) {
                MessageBoxW(
                    self.settings,
                    wide(&format!("Umay görünümü değiştirildi, ancak Windows teması senkronize edilemedi. {reason}")).as_ptr(),
                    wide("Windows tema eşitleme").as_ptr(),
                    MB_OK | MB_ICONWARNING,
                );
            }
        }
    }

    pub unsafe fn settings_jump(&mut self, page: usize, spotlight: Option<Region>) {
        let expanded_pages = self.settings_nav.expanded_pages;
        let sidebar_expanded = self.settings_nav.sidebar_expanded
            || ADWAITA_NAV.iter().position(|item| item.0 == page).is_some_and(|index| index >= ADWAITA_MAIN_COUNT);
        self.page = page;
        self.settings_nav = Navigation {
            spotlight,
            expanded_pages,
            sidebar_expanded,
            ..Default::default()
        };
        if page == taskbar_widgets::PAGE {
            self.widgets.refresh();
        }
        if page==0 {
            // Missed WM_DISPLAYCHANGE during a synchronous display operation
            // must never leave the settings list stale.
            self.sync_display_surfaces();
            self.refresh_display_cache();
        }
        self.draw_settings();
    }

    unsafe fn open_setting_result(&mut self, index: usize) {
        if let Some(setting) = search(&self.settings_nav.query).get(index) {
            let target_label = setting.label.to_owned();
            let target_y = setting.y;
            let target_h = setting.h;
            let destination = if setting.page == 0
                && setting.y >= 291.
                && self
                    .surfaces
                    .get(self.selected)
                    .is_some_and(|_| !self.stored_prefs(self.selected).enabled)
            {
                (241., 229., 514., 45.)
            } else {
                (241., setting.y, 514., setting.h)
            };
            self.settings_jump(setting.page, Some(destination));
            // Search reaches even controls kept inside the collapsible detail area.
            self.settings_nav.expanded_pages[setting.page] = true;
            if setting.page == APPEARANCE && (target_label == "Ayarlar teması" || target_label == "Vurgu rengi") {
                self.settings_nav.scroll = if target_label == "Vurgu rengi" { 205. } else { 0. };
                self.draw_settings();
                return;
            }
            if setting.page == 0 && target_label == "Ekran seçimi" {
                self.settings_nav.scroll = 0.;
                self.draw_settings();
                return;
            }
            let rows = self.adwaita_rows();
            let target_folded = search_edit::fold_search(&target_label);
            let eligible = |row: &&AdwaitaRow| !matches!(row.kind,
                AdwaitaKind::Heading|AdwaitaKind::Help|AdwaitaKind::Preview(_)|AdwaitaKind::Disclosure(_));
            let exact = rows.iter().filter(eligible).find(|row|
                search_edit::fold_search(&row.label) == target_folded);
            let positional = rows.iter().filter(eligible).find(|row| {
                match row.action {
                    AdwaitaAction::StyleChoices(_) => target_folded.contains("gorunum"),
                    AdwaitaAction::Legacy(_, old_y) => {
                        (target_y..target_y + target_h).contains(&old_y)
                    }
                    AdwaitaAction::Slider(id) => adwaita_legacy_slider_y(setting.page,id)
                        .is_some_and(|old_y| (target_y-16. ..target_y+target_h+16.).contains(&old_y)),
                    _ => false,
                }
            });
            let fuzzy = rows.iter().filter(eligible).find(|row| {
                let label = search_edit::fold_search(&row.label);
                label.contains(&target_folded) || (target_folded.contains(&label) && label.len() > 7)
            });
            if let Some(row) = exact.or(positional).or(fuzzy) {
                self.settings_nav.scroll = (row.y - ADWAITA_CONTENT_TOP - 12.)
                    .clamp(0., adwaita_scroll_limit(&rows));
                self.settings_nav.spotlight_label = Some(row.label.clone());
                self.draw_settings();
            }
        }
    }

    pub unsafe fn settings_search_scroll(&mut self, forward: bool) -> bool {
        if self.settings_nav.query.is_empty() {
            return false;
        }
        let last = search(&self.settings_nav.query).len().saturating_sub(1);
        self.settings_nav.row = if forward {
            (self.settings_nav.row + 1).min(last)
        } else {
            self.settings_nav.row.saturating_sub(1)
        };
        self.draw_settings();
        true
    }

    pub unsafe fn settings_key(&mut self, key: u16) -> bool {
        let control = GetKeyState(VK_CONTROL as i32) < 0;
        if control && key == b'F' as u16 {
            self.settings_nav.focused = true;
            self.settings_nav.edit.select_all(&self.settings_nav.query);
            self.draw_settings();
            return true;
        }
        if !self.settings_nav.focused {
            return false;
        }
        match key {
            VK_ESCAPE => self.settings_nav = Navigation::default(),
            VK_DOWN => {
                self.settings_search_scroll(true);
                return true;
            }
            VK_UP => {
                self.settings_search_scroll(false);
                return true;
            }
            VK_RETURN => {
                self.open_setting_result(self.settings_nav.row);
                return true;
            }
            VK_LEFT | VK_RIGHT | VK_HOME | VK_END => {
                self.settings_nav.edit.move_key(
                    &self.settings_nav.query,
                    key,
                    GetKeyState(VK_SHIFT as i32) < 0,
                );
            }
            VK_DELETE => {
                self.settings_nav
                    .edit
                    .delete(&mut self.settings_nav.query, false);
                self.settings_nav.row = 0;
            }
            0x41 if control => self.settings_nav.edit.select_all(&self.settings_nav.query),
            0x56 if control => {
                if let Some(text) = search_edit::paste_text(self.settings) {
                    self.settings_nav
                        .edit
                        .insert(&mut self.settings_nav.query, text.trim(), 50);
                    self.settings_nav.row = 0;
                }
            }
            0x43 | 0x58 if control => {
                let selection = self.settings_nav.edit.selected(&self.settings_nav.query);
                if !selection.is_empty()
                    && clipboard::copy_text(self.settings, selection)
                    && key == 0x58
                {
                    self.settings_nav
                        .edit
                        .delete(&mut self.settings_nav.query, false);
                    self.settings_nav.row = 0;
                }
            }
            _ => return false,
        }
        self.draw_settings();
        true
    }

    pub unsafe fn settings_char(&mut self, key: usize) {
        if self.settings_nav.screen_layout_expanded || !self.settings_nav.focused {
            return;
        }
        let nav = &mut self.settings_nav;
        let changed = match key {
            8 => nav.edit.delete(&mut nav.query, true),
            0x20..=0xffff => nav.edit.character(&mut nav.query, key as u16, 50),
            _ => false,
        };
        if changed {
            nav.row = 0;
            self.draw_settings();
        }
    }

    pub unsafe fn settings_search_cursor(&self) -> bool {
        let mut point = POINT::default();
        if GetCursorPos(&mut point) == 0 || ScreenToClient(self.settings, &mut point) == 0 {
            return false;
        }
        let hit = within(
            point.x as f32 / self.settings_scale,
            point.y as f32 / self.settings_scale,
            SEARCH,
        );
        if hit {
            SetCursor(LoadCursorW(null_mut(), IDC_IBEAM));
        }
        hit
    }

    unsafe fn slider_at(&mut self, x: f32, y: f32, rows: &[(i32, f32)]) -> bool {
        if (235. ..675.).contains(&x) {
            if let Some((id, _)) = rows.iter().find(|(_, at)| (y - at).abs() < 15.) {
                self.slider = *id;
                SetCapture(self.settings);
                self.slide(x);
                return true;
            }
        }
        false
    }

    unsafe fn surface_style_click(&mut self, x: f32, y: f32, at: f32, dock: bool) -> bool {
        if !(at..at + 34.).contains(&y) {
            return false;
        }
        let (glass, frosted) = match x {
            411. ..487. => (false, false),
            496. ..572. => (true, false),
            581. ..657. => (true, true),
            677. ..751. => {
                self.pick_color(if dock {
                    ColorTarget::Dock
                } else {
                    ColorTarget::Top
                });
                return true;
            }
            _ => return false,
        };
        if dock {
            self.config.dock_glass = glass;
            self.config.dock_frosted = frosted;
        } else {
            self.config.top_glass = glass;
            self.config.top_frosted = frosted;
        }
        self.changed();
        true
    }

    unsafe fn toggle_win_start(&mut self) {
        self.config.win_start = !self.config.win_start;
        if !self.configure_win_start() {
            MessageBoxW(
                self.settings,
                wide("Win tuşu desteği başlatılamadı. Windows Başlat kullanılmaya devam edecek.")
                    .as_ptr(),
                wide("Umay Dock").as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        } else if self.config.win_start {
            // Re-enabling Win support should also offer the integrated
            // elevated helper, without requiring a Dock restart.
            PostMessageW(self.controller, start_key::LAUNCH_HELPER, 0, 0);
        }
    }

    unsafe fn toggle_autostart(&mut self) {
        let next = !self.config.autostart;
        if autostart::set(next) {
            self.config.autostart = next;
        } else {
            MessageBoxW(
                self.settings,
                wide("Windows başlangıç kaydı değiştirilemedi. Tekrar deneyebilirsin.").as_ptr(),
                wide("Umay Dock").as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    unsafe fn setting_switch(&self, c: &Canvas, y: f32, label: &str, on: bool, ui: &Ui) {
        c.rect(245., y - 19., 506., 40., 11., ui.card);
        if on {
            c.rect(247., y - 7., 3., 16., 1.5, theme::alpha(ui.accent, 175));
        }
        if let Some(detail) = switch_description(label) {
            c.text_line(label, 259., y - 17., 420., 13., ui.fg, true);
            c.text_line(detail, 259., y + 1., 423., 11., ui.muted, false);
        } else {
            c.text_line(label, 259., y - 10., 428., 14., ui.fg, true);
        }
        toggle(c, 698., y - 11., on, ui);
    }

    fn screen_card(&self, index: usize) -> Region {
        let width = if self.surfaces.len() > 2 { 116. } else { 238. };
        (245. + index as f32 * (width + 12.), 119., width, 82.)
    }

    unsafe fn monitor_cards(&self, c: &Canvas, ui: &Ui) {
        for (i, surface) in self.surfaces.iter().take(4).enumerate() {
            let (x, y, w, h) = self.screen_card(i);
            let selected = self.selected == i;
            let prefs = self.prefs(i);
            c.rect(
                x,
                y,
                w,
                h,
                10.,
                if c.pressed(x, y, w, h) {
                    ui.panel
                } else if selected {
                    theme::mix(ui.surface, ui.accent, 0.20)
                } else {
                    ui.card
                },
            );
            let label = format!(
                "Ekran {}{}",
                i + 1,
                if surface.monitor.primary && w > 160. {
                    " · Ana"
                } else {
                    ""
                }
            );
            c.glyph("\u{E7F4}", x + 11., y + 16., 21., ui.fg);
            c.text_line(&label, x + 41., y + 16., w - 49., 12., ui.fg, true);
            c.text_line(
                if prefs.top || prefs.dock {
                    "Etkin"
                } else {
                    "Kapalı"
                },
                x + 41.,
                y + 43.,
                w - 49.,
                11.,
                ui.muted,
                false,
            );
        }
    }

    unsafe fn draw_quick(&self, c: &Canvas, ui: &Ui) {
        self.monitor_cards(c, ui);
        c.text_line(
            "Ekranı seçerek Umay Dock’u o ekranda aç veya kapat.",
            245.,
            211.,
            500.,
            12.,
            ui.muted,
            false,
        );
        self.setting_switch(
            c,
            270.,
            "Dock sürekli açık",
            self.config.dock_always_visible,
            ui,
        );
        self.setting_switch(
            c,
            323.,
            "Win tuşuyla Umay Dock Başlat’ı aç",
            self.config.win_start,
            ui,
        );
        range(
            c,
            405.,
            "Dock simge boyutu",
            self.config.icon_size,
            24.,
            64.,
            " px",
            ui,
        );
        c.text_line("Ayarlarına hızlı eriş", 245., 465., 506., 15., ui.fg, true);
        for (index, (_, title, detail, icon)) in QUICK_LINKS.into_iter().enumerate() {
            let (x, y, w, h) = quick_link(index);
            c.rect(x, y, w, h, 12., if c.pressed(x, y, w, h) {
                theme::mix(ui.card, ui.accent, 0.15)
            } else {
                ui.card
            });
            c.glyph(icon, x + 13., y + 13., 18., ui.accent);
            c.text_line(title, x + 40., y + 12., w - 58., 12., ui.fg, true);
            c.glyph("\u{E76C}", x + w - 22., y + 16., 12., ui.muted);
            c.text_line(detail, x + 13., y + 40., w - 26., 11., ui.muted, false);
        }
    }

    unsafe fn surface_style(&self, c: &Canvas, y: f32, dock: bool, ui: &Ui) {
        let (glass, frosted, color) = if dock {
            (
                self.config.dock_glass,
                self.config.dock_frosted,
                self.config.dock_color,
            )
        } else {
            (
                self.config.top_glass,
                self.config.top_frosted,
                self.config.top_color,
            )
        };
        c.rect(245., y - 8., 506., 50., 12., ui.card);
        c.text_line("Görünüm", 259., y + 8., 151., 14., ui.fg, true);
        for (x, label, enabled) in [
            (411., "Koyu", !glass),
            (496., "Cam", glass && !frosted),
            (581., "Buzlu", frosted),
        ] {
            button(c, x, y, 76., label, enabled, ui);
        }
        c.rect(677., y, 74., 34., 8., color);
        c.focus_outline(
            677.,
            y,
            74.,
            34.,
            7.,
            theme::alpha(theme::foreground(color), 54),
        );
        c.text_line(
            "Renk",
            692.,
            y + 8.,
            53.,
            12.,
            theme::foreground(color),
            false,
        );
    }

    unsafe fn draw_dock_settings(&self, c: &Canvas, ui: &Ui) {
        range(
            c,
            138.,
            "Dock simge boyutu",
            self.config.icon_size,
            24.,
            64.,
            " px",
            ui,
        );
        self.setting_switch(
            c,
            188.,
            "Dock sürekli açık",
            self.config.dock_always_visible,
            ui,
        );
        self.setting_switch(
            c,
            240.,
            "Açık pencere önizlemeleri",
            self.config.dock_preview,
            ui,
        );
        self.setting_switch(
            c,
            292.,
            "Windows görev çubuğunu gizle",
            self.config.hide_taskbar,
            ui,
        );
        self.surface_style(c, 338., true, ui);
        range(
            c,
            415.,
            "Dock saydamlığı",
            self.config.dock_transparency as f32,
            0.,
            100.,
            "%",
            ui,
        );
        range(
            c,
            DOCK_ROUNDNESS_Y,
            "Dock köşe yuvarlaklığı",
            self.config.dock_roundness.min(100) as f32,
            0.,
            100.,
            "%",
            ui,
        );
        self.setting_switch(
            c,
            539.,
            "Büyütülmüş pencerede dock’u genişlet",
            self.config.dock_fill_maximized,
            ui,
        );
    }

    unsafe fn draw_top_settings(&self, c: &Canvas, ui: &Ui) {
        range(
            c,
            138.,
            "Üst çubuk yüksekliği",
            self.config.bar_height,
            24.,
            48.,
            " px",
            ui,
        );
        self.setting_switch(
            c,
            188.,
            "Üst çubuk sürekli açık",
            self.config.top_always_visible,
            ui,
        );
        self.surface_style(c, 235., false, ui);
        range(
            c,
            311.,
            "Üst çubuk ve notch saydamlığı",
            self.config.transparency as f32,
            0.,
            100.,
            "%",
            ui,
        );
        range(
            c,
            376.,
            "Tarih, saat ve medya göstergesi boyutu",
            self.config.compact_scale * 100.,
            70.,
            150.,
            "%",
            ui,
        );
        range(
            c,
            442.,
            "Açık notch boyutu",
            self.config.expanded_scale * 100.,
            70.,
            150.,
            "%",
            ui,
        );
        let city = self
            .config
            .weather_city
            .as_ref()
            .map_or("Hava durumu şehrini seç".to_owned(), |city| {
                format!("Hava durumu şehri · {}", city.name)
            });
        button(c, 245., 496., 506., &city, false, ui);
    }

    unsafe fn draw_appearance(&self, c: &Canvas, ui: &Ui) {
        c.text_line("Ayarlar teması", 245., 127., 506., 16., ui.fg, true);
        for (index, (theme, label)) in THEMES.into_iter().enumerate() {
            let (x, y, width, _) = theme_button(index);
            button(
                c,
                x,
                y,
                width,
                label,
                self.config.settings_theme == theme,
                ui,
            );
        }
        self.setting_switch(
            c,
            243.,
            "Windows temasını izle",
            self.config.follow_windows,
            ui,
        );
        c.text_line("Vurgu rengi", 245., 283., 506., 16., ui.fg, true);
        c.text_line(
            "Seçili düğmeler ve etkin denetimlerde görünür.",
            245.,
            304.,
            506.,
            11.,
            ui.muted,
            false,
        );
        for (index, color) in ACCENTS.into_iter().enumerate() {
            let (x, y, w, h) = accent_button(index);
            c.rect(x, y, w, h, 12., color);
            if color == self.config.accent {
                c.focus_outline(x - 3., y - 3., w + 6., h + 6., 14., ui.fg);
                c.glyph("\u{E73E}", x + 11., y + 11., 16., theme::foreground(color));
            }
        }
        button(c, 599., 323., 152., "Özel renk…", false, ui);
        self.setting_switch(
            c,
            400.,
            "Ayarlar penceresinde buzlu cam",
            self.config.settings_frosted,
            ui,
        );
        self.setting_switch(c, 453., "Animasyonlar", self.config.animations, ui);
    }

    unsafe fn draw_clock_settings(&self, c: &Canvas, ui: &Ui) {
        let options = self.config.clock_options;
        c.rect(245., 124., 506., 77., 12., ui.card);
        c.text_line("Saat önizlemesi", 260., 133., 475., 11., ui.muted, false);
        let mut time = SYSTEMTIME::default();
        GetLocalTime(&mut time);
        c.centered_text_line(
            &runtime::clock_label(&time, options),
            261.,
            151.,
            473.,
            24.,
            ui.fg,
            true,
        );
        self.setting_switch(c, 239., "Tarihi göster", options.show_date, ui);
        self.setting_switch(c, 292., "Saniyeleri göster", options.show_seconds, ui);
        self.setting_switch(c, 345., "24 saat biçimi", options.twenty_four_hours, ui);
        self.setting_switch(c, 398., "Medya göstergesi", options.media_indicator, ui);
    }

    unsafe fn draw_search_results(&self, c: &Canvas, ui: &Ui) {
        let results = search(&self.settings_nav.query);
        if results.is_empty() {
            c.text_line(
                "Eşleşen ayar bulunamadı.",
                245.,
                129.,
                500.,
                15.,
                ui.fg,
                true,
            );
            return;
        }
        let offset = self.settings_nav.row.saturating_sub(SEARCH_ROWS - 1);
        for (i, setting) in results.iter().skip(offset).take(SEARCH_ROWS).enumerate() {
            let y = SEARCH_TOP + i as f32 * SEARCH_STEP;
            let selected = self.settings_nav.row == offset + i;
            c.rect(
                245.,
                y,
                506.,
                48.,
                9.,
                if selected {
                    theme::mix(ui.card, ui.accent, 0.17)
                } else {
                    ui.card
                },
            );
            c.text_line(setting.label, 260., y + 5., 444., 14., ui.fg, true);
            let host = section(setting.page);
            let location = if setting.page == host {
                PAGE_NAMES[host].to_owned()
            } else {
                format!("{}  ›  {}", PAGE_NAMES[host], PAGE_NAMES[setting.page])
            };
            c.text_line(&location, 260., y + 27., 444., 11., ui.muted, false);
            c.glyph("\u{E76C}", 720., y + 16., 13., ui.muted);
        }
        if results.len() > SEARCH_ROWS {
            c.text_line(
                &format!(
                    "{} / {} sonuç · ↑ ↓ veya tekerlek",
                    self.settings_nav.row + 1,
                    results.len()
                ),
                245.,
                629.,
                500.,
                11.,
                ui.muted,
                false,
            );
        }
    }

    #[allow(dead_code)]
    pub unsafe fn draw_settings_legacy(&self) {
        let sc = self.settings_scale;
        let c = Canvas::new((780. * sc) as i32, (660. * sc) as i32, sc)
            .with_press(self.control_press(self.settings));
        let ui = Ui::new(&self.config);
        let frosted = self.config.settings_frosted;
        let radius = self.config.panel_radius(20.);
        c.rect(
            0.,
            0.,
            780.,
            660.,
            radius,
            theme::alpha(ui.surface, if frosted { 224 } else { 255 }),
        );
        let sidebar = theme::alpha(ui.panel, if frosted { 240 } else { 255 });
        let outline = rounded(0., 0., 780., 660., radius);
        let mut state = 0;
        GdipSaveGraphics(c.g, &mut state);
        GdipSetClipPath(c.g, outline, CombineModeIntersect);
        c.rect(0., 0., 214., 660., 0., sidebar);
        GdipRestoreGraphics(c.g, state);
        GdipDeletePath(outline);
        if let Some(logo) = &self.logo {
            if theme::bright(ui.surface) {
                c.rect(22., 22., 40., 40., 12., 0xff263744);
            }
            c.artwork(logo, 22., 22., 40.);
        } else {
            c.rect(22., 22., 40., 40., 12., ui.accent);
            c.text("U", 33., 27., 35., 25., theme::foreground(ui.accent), true);
        }
        c.text_line("Umay Dock", 74., 23., 124., 19., ui.fg, true);
        c.text_line("Ayarlar", 75., 48., 120., 12., ui.muted, false);
        c.line(214., 0., 214., 660., 1., theme::alpha(ui.fg, 26));
        let active = section(self.page);
        c.text_line("KATEGORİLER", 23., 121., 150., 10., ui.muted, true);
        for item in sidebar_items(self.page) {
            let y = item.y + 1.;
            if item.child {
                let selected = self.page == item.page;
                if selected || c.pressed(27., y, 175., 27.) {
                    c.rect(
                        27., y, 175., 27., 8.,
                        if selected { theme::mix(ui.panel, ui.accent, 0.22) }
                        else { theme::mix(ui.panel, ui.fg, 0.08) },
                    );
                }
                if selected {
                    c.circle(39., y + 11., 5., ui.accent);
                } else {
                    c.circle(40., y + 12., 3., theme::alpha(ui.muted, 145));
                }
                c.text_line(sidebar_label(item.page), 54., y + 5., 141., 12.,
                    if selected { ui.fg } else { ui.muted }, selected);
            } else if let Some(&(_, label, glyph)) = SECTIONS.iter().find(|&&(page, _, _)| page == item.page) {
                let selected = active == item.page;
                if selected || c.pressed(15., y, 186., 40.) {
                    c.rect(
                        15., y, 186., 40., 10.,
                        if selected { theme::mix(ui.panel, ui.accent, 0.16) }
                        else { theme::mix(ui.panel, ui.fg, 0.07) },
                    );
                }
                if selected {
                    c.rect(17., y + 9., 3., 22., 1.5, ui.accent);
                }
                c.glyph(glyph, 30., y + 11., 17., if selected { ui.accent } else { ui.muted });
                c.text_line(label, 57., y + 10., 131., 13., ui.fg, selected);
            }
        }
        c.line(22., 583., 192., 583., 1., theme::alpha(ui.fg, 26));
        c.glyph("\u{E721}", 24., 599., 14., ui.muted);
        c.text_line("Ctrl+F   Ayarlarda ara", 46., 597., 152., 11., ui.muted, false);
        c.glyph("\u{E713}", 24., 626., 14., ui.muted);
        c.text_line("Ctrl+Alt+K   Ayarları aç", 46., 623., 152., 11., ui.muted, false);
        c.line(214., 66., 780., 66., 1., theme::alpha(ui.fg, 24));
        c.centered_text_line(
            if self.settings_nav.query.is_empty() {
                PAGE_NAMES[self.page]
            } else {
                "Arama sonuçları"
            },
            245., 19., 478., 17.,
            ui.fg,
            true,
        );
        if self.settings_nav.query.is_empty() {
            c.text_line(
                DESCRIPTIONS[self.page],
                245.,
                82.,
                474.,
                12.,
                ui.muted,
                false,
            );
        } else {
            c.text_line(
                &format!("{} eşleşen ayar · Sonuçlardan birini seç", search(&self.settings_nav.query).len()),
                245., 82., 474., 11., ui.muted, false,
            );
        }
        c.rect(728., 18., 37., 36., 18., ui.card);
        c.glyph("\u{E711}", 738., 27., 15., ui.muted);
        let (x, y, w, h) = SEARCH;
        c.rect(x, y, w, h, 10., theme::mix(ui.panel, ui.fg, 0.065));
        c.glyph("\u{E721}", x + 11., y + 10., 15., ui.muted);
        if self.settings_nav.focused {
            c.focus_outline(x, y, w, h, 9., ui.accent);
            self.settings_nav.edit.paint(
                &c,
                &self.settings_nav.query,
                SEARCH_TEXT_X,
                y + 9.,
                124.,
                ui.fg,
                true,
            );
        }
        c.text_line(
            if self.settings_nav.query.is_empty() {
                "Ayarlarda ara"
            } else {
                &self.settings_nav.query
            },
            SEARCH_TEXT_X,
            y + 8.,
            127.,
            13.,
            if self.settings_nav.query.is_empty() { ui.muted } else { ui.fg },
            false,
        );
        if !self.settings_nav.query.is_empty() {
            c.glyph("\u{E711}", 180., y + 11., 12., ui.muted);
            self.draw_search_results(&c, &ui);
        } else {
            match self.page {
                QUICK => self.draw_quick(&c, &ui),
                DOCK => self.draw_dock_settings(&c, &ui),
                TOP => self.draw_top_settings(&c, &ui),
                0 => {
                    self.monitor_cards(&c, &ui);
                    if self.surfaces.is_empty() {
                        c.text_line("Ekran bulunamadı.", 245., 246., 500., 13., ui.muted, false);
                    } else {
                        let raw = self.stored_prefs(self.selected);
                        let enabled = raw.enabled && (raw.top || raw.dock);
                        self.setting_switch(
                            &c,
                            248.,
                            "Bu ekranda Umay Dock’u kullan",
                            enabled,
                            &ui,
                        );
                        if enabled {
                            for (row, (label, on)) in [
                                ("Üst çubuk", raw.top),
                                ("Notch", raw.notch),
                                ("Dock", raw.dock),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                self.setting_switch(&c, 310. + row as f32 * 53., label, on, &ui);
                            }
                        }
                    }
                }
                1 => {
                    c.text(
                        "Albüm rengini notch'a yay",
                        245.,
                        136.,
                        410.,
                        13.,
                        ui.fg,
                        true,
                    );
                    toggle(&c, 706., 133., self.config.glow, &ui);
                    range(
                        &c,
                        207.,
                        "Parlama yoğunluğu",
                        self.config.glow_intensity as f32,
                        0.,
                        100.,
                        "%",
                        &ui,
                    );

                    c.text("Müzik göstergesi", 245., 266., 145., 13., ui.fg, true);
                    let mode = self.config.music_indicator;
                    let custom = dancer::Dancer::custom_path().is_file();
                    button(
                        &c,
                        397.,
                        GIF_CHOICES_Y,
                        70.,
                        "Klasik",
                        mode == dancer::Indicator::Classic,
                        &ui,
                    );
                    button(
                        &c,
                        475.,
                        GIF_CHOICES_Y,
                        85.,
                        "Hazır GIF",
                        mode == dancer::Indicator::Dance
                            || mode == dancer::Indicator::Custom && !custom,
                        &ui,
                    );
                    if custom {
                        button(
                            &c,
                            568.,
                            GIF_CHOICES_Y,
                            85.,
                            "Özel GIF",
                            mode == dancer::Indicator::Custom,
                            &ui,
                        );
                        button(&c, 661., GIF_CHOICES_Y, 89., "Değiştir…", false, &ui);
                    } else {
                        button(&c, 568., GIF_CHOICES_Y, 182., "GIF seç…", false, &ui);
                    }
                    c.text("Medya kaynağı önceliği", 245., 324., 490., 13., ui.fg, true);
                    for (index, service) in self.config.media_priority.iter().enumerate() {
                        let label = format!("{}. {}", index + 1, service.label());
                        button(
                            &c,
                            245. + index as f32 * 170.,
                            352.,
                            164.,
                            &label,
                            false,
                            &ui,
                        );
                    }
                }
                2 => {
                    for (_, y, label, v, min, max, suffix) in size_rows(&self.config) {
                        range(&c, y, label, v, min, max, suffix, &ui);
                    }
                    c.text(
                        "Dock genişliği ikonlara ve kenar boşluklarına göre ayarlanır.",
                        245.,
                        493.,
                        490.,
                        11.,
                        ui.muted,
                        false,
                    );
                }
                3 => {
                    button(
                        &c,
                        245.,
                        112.,
                        506.,
                        "+  Uygulama / kısayol ekle",
                        true,
                        &ui,
                    );
                    c.text(
                        "İkonu dock’a sürükleyip bırakman yeterli; otomatik kaydedilir.",
                        245.,
                        161.,
                        490.,
                        11.,
                        ui.muted,
                        false,
                    );
                    for (i, pin) in self
                        .pins
                        .iter()
                        .filter(|p| !p.transient)
                        .enumerate()
                        .skip(self.app_scroll)
                        .take(7)
                    {
                        let y = 192. + (i - self.app_scroll) as f32 * 48.;
                        c.rect(245., y, 506., 43., 8., ui.card);
                        c.icon(pin.icon, 255., y + 7., 29.);
                        c.text(
                            &shorten(&pin.name, 39),
                            296.,
                            y + 12.,
                            335.,
                            12.,
                            ui.fg,
                            true,
                        );
                        c.text("↑", 658., y + 9., 35., 16., ui.muted, false);
                        c.glyph("\u{E711}", 718., y + 14., 14., ui.muted);
                    }
                    button(
                        &c,
                        245.,
                        554.,
                        506.,
                        "Windows sabitlenenlerini yeniden al",
                        false,
                        &ui,
                    );
                    c.text(
                        &format!(
                            "{} uygulama · Liste için fare tekerleğini kullan",
                            self.pins.iter().filter(|p| !p.transient).count()
                        ),
                        245.,
                        607.,
                        490.,
                        11.,
                        ui.muted,
                        false,
                    );
                }
                4 => {
                    c.text("Dış kenarlık", 245., 117., 400., 14., ui.fg, true);
                    toggle(&c, 704., 114., self.config.dock_border, &ui);
                    button(&c, 245., 164., 506., "Kenarlık rengini seç", false, &ui);
                    c.circle(714., 173., 16., self.config.dock_border_color);
                    range(
                        &c,
                        250.,
                        "Kenarlık kalınlığı",
                        self.config.dock_border_width,
                        0.5,
                        8.,
                        " px",
                        &ui,
                    );
                    range(
                        &c,
                        330.,
                        "Ekranın alt kenarından uzaklık",
                        self.config.dock_bottom_offset,
                        0.,
                        96.,
                        " px",
                        &ui,
                    );
                    range(
                        &c,
                        480.,
                        "Dock açılma alanı genişliği",
                        self.config.dock_trigger_width,
                        120.,
                        1600.,
                        " px",
                        &ui,
                    );
                    range(
                        &c,
                        550.,
                        "Dock açılma alanı yüksekliği",
                        self.config.dock_trigger_height,
                        1.,
                        32.,
                        " px",
                        &ui,
                    );
                    c.text(
                        "Alt kenarın ortasında; dock boyutundan bağımsızdır.",
                        245.,
                        598.,
                        490.,
                        11.,
                        ui.muted,
                        false,
                    );
                }
                5 => {
                    self.setting_switch(
                        &c,
                        130.,
                        "Win tuşuyla Umay Dock Başlat’ı aç",
                        self.config.win_start,
                        &ui,
                    );
                    self.setting_switch(
                        &c,
                        181.,
                        "Başlat’ta İndirilenler",
                        self.config.start_downloads,
                        &ui,
                    );
                    self.setting_switch(
                        &c,
                        231.,
                        "Başlat’ta Belgeler",
                        self.config.start_documents,
                        &ui,
                    );
                    self.setting_switch(
                        &c,
                        283.,
                        "Sık kullanılan uygulamalar",
                        self.config.start_frequent,
                        &ui,
                    );
                }
                PANELS => {
                    c.text_line("Panel arka planları", 245., 128., 506., 16., ui.fg, true);
                    c.text_line(
                        "Her panelin saydamlığını ve buzlu cam efektini ayrı ayarla.",
                        245.,
                        158.,
                        506.,
                        12.,
                        ui.muted,
                        false,
                    );
                    for (y, label, value, frosted) in [
                        (
                            START_TRANSPARENCY_Y,
                            "Başlat saydamlığı",
                            self.config.start_transparency,
                            self.config.start_frosted,
                        ),
                        (
                            TRAY_TRANSPARENCY_Y,
                            "Sistem tepsisi saydamlığı",
                            self.config.tray_transparency,
                            self.config.tray_frosted,
                        ),
                        (
                            MIXER_TRANSPARENCY_Y,
                            "Ses paneli saydamlığı",
                            self.config.mixer_transparency,
                            self.config.mixer_frosted,
                        ),
                    ] {
                        range(
                            &c,
                            y,
                            label,
                            self.config.panel_transparency(value) as f32,
                            0.,
                            100.,
                            "%",
                            &ui,
                        );
                        button(&c, 677., y - 40., 74., "Buzlu", frosted, &ui);
                    }
                    range(
                        &c,
                        PANEL_ROUNDNESS_Y,
                        "Panel köşe yuvarlaklığı",
                        self.config.panel_roundness.min(100) as f32,
                        0.,
                        100.,
                        "%",
                        &ui,
                    );
                    range(
                        &c,
                        TRAY_ICON_SIZE_Y,
                        "Sistem tepsisi simge boyutu",
                        self.config.tray_icon_size,
                        panels::TRAY_ICON_MIN,
                        panels::TRAY_ICON_MAX,
                        " px",
                        &ui,
                    );
                    range(
                        &c,
                        TRAY_COLUMNS_Y,
                        "Bir satırda en fazla ikon",
                        self.config.tray_max_columns as f32,
                        2.,
                        12.,
                        " adet",
                        &ui,
                    );
                }
                APPEARANCE => self.draw_appearance(&c, &ui),
                CLOCK => self.draw_clock_settings(&c, &ui),
                6 => {
                    self.setting_switch(&c, 301., "Windows ile başlat", self.config.autostart, &ui);
                    self.setting_switch(&c, 362., "Hızlı Komut Paleti", self.config.command_palette_enabled, &ui);
                    c.text_line("Alt+Space ile aç · Tepsi menüsünden de erişilebilir", 245., 392., 506., 11., ui.muted, false);
                    self.setting_switch(&c, 416., "WinSS ekran görüntüsü", self.config.winss_enabled, &ui);
                    c.text_line("PrtSc ile alan seç · Tepsiden yakalama ve ayarlar", 245., 444., 506., 11., ui.muted, false);
                    button(&c, 245., 471., 236., "WinSS ayarlarını aç", false, &ui);
                    c.text_line("Sürüm ve bakım", 245., 571., 506., 15., ui.fg, true);
                    c.text_line(
                        concat!("Umay Dock ", env!("CARGO_PKG_VERSION")),
                        245.,
                        593.,
                        506.,
                        13.,
                        ui.muted,
                        false,
                    );
                    button(&c, 245., 617., 260., "Varsayılana dön", false, &ui);
                    self.setting_switch(
                        &c,
                        128.,
                        "Otomatik güncelle",
                        self.config.auto_update,
                        &ui,
                    );
                    c.text(
                        &self.updater.status(),
                        245.,
                        179.,
                        506.,
                        13.,
                        ui.muted,
                        false,
                    );
                    if self.updater.is_installed() {
                        button(&c, 245., 220., 270., self.updater.button(), false, &ui);
                    }
                }
                taskbar_widgets::PAGE => {
                    button(&c, 245., 112., 160., "Listeyi yenile", false, &ui);
                    if !self.config.taskbar_widgets.is_empty() {
                        c.text_line(
                            &format!("{} bileşen seçildi ({} bağlı)",
                                self.config.taskbar_widgets.len(), self.widgets.active_count()),
                            245., 172., 264., 14., ui.fg, true,
                        );
                        button(&c, 527., 162., 224., "Tümünü geri al", true, &ui);
                    } else {
                        c.text(
                            "Üst çubuğa taşımak için bir veya daha fazla bileşen seç.",
                            245.,
                            172.,
                            506.,
                            13.,
                            ui.muted,
                            false,
                        );
                    }
                    if self.widgets.candidates.is_empty() {
                        c.text(
                            "Görev çubuğunda başka canlı bileşen bulunamadı.",
                            245.,
                            230.,
                            506.,
                            13.,
                            ui.muted,
                            false,
                        );
                    }
                    for (row, widget) in self
                        .widgets
                        .candidates
                        .iter()
                        .skip(self.widgets.offset)
                        .take(taskbar_widgets::ROWS)
                        .enumerate()
                    {
                        let y = 215. + row as f32 * 46.;
                        let checked = self.widgets.is_attached(widget.hwnd);
                        button(&c, 245., y, 506.,
                            &format!("{} {}", if checked { "✓" } else { "+" }, widget.name),
                            checked, &ui);
                        if let Some(screen) = self.surfaces.iter().position(|surface| {
                            MonitorFromRect(&surface.monitor.rect, MONITOR_DEFAULTTONULL)
                                == widget.monitor()
                        }) {
                            c.text(
                                &format!("Ekran {}", screen + 1),
                                673.,
                                y + 11.,
                                65.,
                                11.,
                                ui.muted,
                                false,
                            );
                        }
                    }
                    c.text(self.widgets.status, 245., 608., 506., 13., ui.muted, false);
                }
                _ => {}
            }
            if let Some((x, y, w, h)) = self.settings_nav.spotlight {
                c.focus_outline(x, y, w, h, 8., ui.accent);
            }
        }
        if let Some(dir) = &self.render_dir {
            c.save(&dir.join(format!("settings-{}.png", self.page)));
        }
        if self.settings_open {
            self.settings_frame.replace(Some(c));
            self.paint_settings_frame(self.started.elapsed().as_millis() as u64);
        }
    }

    fn settings_reveal_offset(&self, now: u64) -> i32 {
        ((1. - self.settings_reveal.amount(now)) * 12. * self.settings_scale).round() as i32
    }

    pub(super) unsafe fn settings_window_moved(&mut self, x: i32, y: i32) {
        let now = self.started.elapsed().as_millis() as u64;
        self.settings_pos = POINT {
            x,
            y: y + self.settings_reveal_offset(now),
        };
        self.frost
            .backdrops
            .move_visible(self.settings, POINT { x, y });
    }

    unsafe fn paint_settings_frame(&self, now: u64) {
        if let Some(canvas) = &*self.settings_frame.borrow() {
            let amount = self.settings_reveal.amount(now);
            let offset = self.settings_reveal_offset(now);
            self.frost.present_panel(
                self.settings,
                canvas,
                POINT {
                    x: self.settings_pos.x,
                    y: self.settings_pos.y - offset,
                },
                (amount * 255.).max(4.) as u8,
                self.config
                    .settings_frosted
                    .then(|| self.config.panel_radius(20.)),
            );
        }
    }

    pub unsafe fn hide_settings(&mut self) {
        if self.display_pending.is_some() {
            // Closing Settings during a display preview must never discard
            // the confirmation surface while leaving the trial active.
            self.confirm_display_change(false);
            if self.display_pending.is_some() {
                // The rollback failed: keep its confirmation UI reachable.
                return;
            }
        }
        if self.slider != 0 {
            self.slider = 0;
            ReleaseCapture();
            self.config.save();
        }
        self.settings_nav = Navigation::default();
        self.settings_open = false;
        self.settings_reveal.set(
            false,
            self.started.elapsed().as_millis() as u64,
            self.config.animations,
        );
        if !self.settings_reveal.active() {
            self.frost.backdrops.hide(self.settings);
            ShowWindow(self.settings, SW_HIDE);
            self.settings_frame.borrow_mut().take();
        }
        self.schedule_visibility();
    }

    pub unsafe fn animate_settings_visibility(&mut self, now: u64) {
        if self.settings_reveal.step(now) {
            if !self.settings_open && !self.settings_reveal.active() {
                self.frost.backdrops.hide(self.settings);
                ShowWindow(self.settings, SW_HIDE);
                self.settings_frame.borrow_mut().take();
            } else {
                self.paint_settings_frame(now);
            }
        }
    }
    #[allow(dead_code)]
    pub unsafe fn settings_click_legacy(&mut self, x: f32, y: f32) {
        if (728. ..768.).contains(&x) && (18. ..54.).contains(&y) {
            self.hide_settings();
            return;
        }
        if within(x, y, SEARCH) {
            if x >= 178. && !self.settings_nav.query.is_empty() {
                self.settings_nav = Navigation::default();
            } else if let Some(canvas) = self.settings_frame.borrow().as_ref() {
                self.settings_nav.edit.click(
                    canvas,
                    &self.settings_nav.query,
                    SEARCH_TEXT_X,
                    124.,
                    x,
                );
            }
            self.settings_nav.focused = true;
            SetFocus(self.settings);
            self.draw_settings();
            return;
        }
        for item in sidebar_items(self.page) {
            let rect = if item.child {
                (27., item.y + 1., 175., 27.)
            } else {
                (15., item.y + 1., 186., 40.)
            };
            if within(x, y, rect) {
                self.settings_jump(item.page, None);
                return;
            }
        }
        if !self.settings_nav.query.is_empty() {
            let visible = search(&self.settings_nav.query).len().min(SEARCH_ROWS);
            if (245. ..751.).contains(&x)
                && y >= SEARCH_TOP
                && y < SEARCH_TOP + visible as f32 * SEARCH_STEP
                && (y - SEARCH_TOP) % SEARCH_STEP < 48.
            {
                let index = self.settings_nav.row.saturating_sub(SEARCH_ROWS - 1)
                    + ((y - SEARCH_TOP) / SEARCH_STEP) as usize;
                self.open_setting_result(index);
            }
            return;
        }
        let expanded_pages=self.settings_nav.expanded_pages;
        let sidebar_expanded=self.settings_nav.sidebar_expanded;
        self.settings_nav = Navigation { expanded_pages, sidebar_expanded, ..Default::default() };
        if y < 65. {
            let mut cursor = POINT::default();
            if GetCursorPos(&mut cursor) != 0 {
                let screen_point = u32::from(cursor.x as u16) | (u32::from(cursor.y as u16) << 16);
                // Let the current dispatch release App before the system move loop starts.
                PostMessageW(
                    self.settings,
                    WM_NCLBUTTONDOWN,
                    HTCAPTION as usize,
                    screen_point as LPARAM,
                );
            }
            return;
        }
        let switch = |at: f32| within(x, y, (245., at - 19., 506., 40.));
        if matches!(self.page, QUICK | 0) {
            if let Some(index) =
                (0..self.surfaces.len().min(4)).find(|&i| within(x, y, self.screen_card(i)))
            {
                self.selected = index;
                self.settings_jump(0, None);
                return;
            }
        }
        if self.page == QUICK {
            if let Some(index) =
                (0..QUICK_LINKS.len()).find(|&index| within(x, y, quick_link(index)))
            {
                self.settings_jump(QUICK_LINKS[index].0, None);
                return;
            }
            if switch(270.) {
                self.config.dock_always_visible = !self.config.dock_always_visible;
            } else if switch(323.) {
                self.toggle_win_start();
            } else if self.slider_at(x, y, &[(10, 405.)]) {
                return;
            } else {
                self.draw_settings();
                return;
            }
        } else if self.page == 0 {
            if self.surfaces.is_empty() {
                return;
            }
            let mut prefs = self.stored_prefs(self.selected);
            let enabled = prefs.enabled && (prefs.top || prefs.dock);
            if switch(248.) {
                prefs.enabled = !enabled;
                if !enabled && !prefs.top && !prefs.dock {
                    prefs = MonitorPrefs::default();
                }
            } else if enabled && switch(310.) {
                prefs.top = !prefs.top;
            } else if enabled && switch(363.) {
                prefs.notch = !prefs.notch;
            } else if enabled && switch(416.) {
                prefs.dock = !prefs.dock;
            } else {
                self.draw_settings();
                return;
            }
            let id = self.surfaces[self.selected].monitor.id.clone();
            self.config.monitors.insert(id, prefs);
            self.sync_taskbars();
        } else if self.page == DOCK {
            if switch(188.) {
                self.config.dock_always_visible = !self.config.dock_always_visible;
            } else if switch(240.) {
                self.config.dock_preview = !self.config.dock_preview;
            } else if switch(292.) {
                self.config.hide_taskbar = !self.config.hide_taskbar;
                self.sync_taskbars();
            } else if switch(539.) {
                self.config.dock_fill_maximized = !self.config.dock_fill_maximized;
            } else if self.surface_style_click(x, y, 338., true)
                || self.slider_at(
                    x,
                    y,
                    &[
                        (10, 138.),
                        (2, 415.),
                        (DOCK_ROUNDNESS_SLIDER, DOCK_ROUNDNESS_Y),
                    ],
                )
            {
                return;
            } else {
                self.draw_settings();
                return;
            }
        } else if self.page == TOP {
            if switch(188.) {
                self.config.top_always_visible = !self.config.top_always_visible;
            } else if within(x, y, (245., 496., 506., 34.)) {
                if let Some(i) = self
                    .surfaces
                    .iter()
                    .position(|s| s.monitor.primary)
                    .or_else(|| (!self.surfaces.is_empty()).then_some(0))
                {
                    self.toggle_panel(i, panels::Kind::WeatherCity);
                }
                return;
            } else if self.surface_style_click(x, y, 235., false)
                || self.slider_at(x, y, &[(15, 138.), (1, 311.), (13, 376.), (14, 442.)])
            {
                return;
            } else {
                self.draw_settings();
                return;
            }
        } else if self.page == 1 {
            if (125. ..165.).contains(&y) && x > 690. {
                self.config.glow = !self.config.glow;
            } else if (GIF_CHOICES_Y..GIF_CHOICES_Y + 34.).contains(&y) {
                match x {
                    397. ..467. => self.config.music_indicator = dancer::Indicator::Classic,
                    475. ..560. => self.config.music_indicator = dancer::Indicator::Dance,
                    568. ..653. if dancer::Dancer::custom_path().is_file() => {
                        self.config.music_indicator = dancer::Indicator::Custom;
                    }
                    661. ..750. => {
                        self.pick_music_gif();
                        return;
                    }
                    568. ..750. if !dancer::Dancer::custom_path().is_file() => {
                        self.pick_music_gif();
                        return;
                    }
                    _ => return,
                }
                self.media_play_started = Instant::now();
            } else if (352. ..386.).contains(&y) && (245. ..749.).contains(&x) {
                let index = ((x - 245.) / 170.) as usize;
                if index == 0 || (x - 245.) % 170. >= 164. {
                    return;
                }
                self.config.media_priority[..=index].rotate_right(1);
                self.media_commands
                    .send(media::Command::SetPriority(self.config.media_priority));
            } else if x >= 235. && x <= 675. {
                for (id, yy) in [(3, 207.)] {
                    if (y - yy).abs() < 15. {
                        self.slider = id;
                        SetCapture(self.settings);
                        self.slide(x);
                        return;
                    }
                }
                return;
            } else {
                return;
            }
        } else if self.page == 2 {
            if x >= 235. && x <= 675. {
                for (id, yy, _, _, _, _, _) in size_rows(&self.config) {
                    if (y - yy).abs() < 14. {
                        self.slider = id;
                        SetCapture(self.settings);
                        self.slide(x);
                        return;
                    }
                }
            }
            return;
        } else if self.page == 3 {
            if (108. ..149.).contains(&y) && x > 245. {
                if let Some(path) = apps::pick(self.settings) {
                    self.add_pin(path);
                }
                return;
            }
            if (550. ..592.).contains(&y) && x > 245. {
                for path in apps::taskbar_pins() {
                    if !self
                        .config
                        .pins
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case(&path))
                    {
                        self.config.pins.push(path);
                    }
                }
                self.reload_pins();
            } else if (192. ..528.).contains(&y) && x > 645. {
                let i = self.app_scroll + ((y - 192.) / 48.) as usize;
                if i >= self.pins.iter().filter(|p| !p.transient).count() {
                    return;
                }
                let path = &self.pins[i].target;
                if let Some(n) = self.config.pins.iter().position(|p| p == path) {
                    if x > 705. {
                        self.config.pins.remove(n);
                    } else if n > 0 {
                        self.config.pins.swap(n, n - 1);
                    }
                    self.reload_pins();
                    self.app_scroll = self.app_scroll.min(
                        self.pins
                            .iter()
                            .filter(|p| !p.transient)
                            .count()
                            .saturating_sub(7),
                    );
                }
            } else {
                return;
            }
        } else if self.page == 4 {
            if (106. ..146.).contains(&y) && x > 690. {
                self.config.dock_border = !self.config.dock_border;
            } else if (164. ..198.).contains(&y) && x >= 245. {
                self.pick_border_color();
                return;
            } else if (235. ..675.).contains(&x) {
                for (id, yy) in [(20, 250.), (21, 330.), (22, 480.), (23, 550.)] {
                    if (y - yy).abs() < 15. {
                        self.slider = id;
                        SetCapture(self.settings);
                        self.slide(x);
                        return;
                    }
                }
                return;
            } else {
                return;
            }
        } else if self.page == 5 && (245. ..751.).contains(&x) {
            if switch(130.) {
                self.toggle_win_start();
            } else if switch(181.) {
                self.config.start_downloads = !self.config.start_downloads;
            } else if switch(231.) {
                self.config.start_documents = !self.config.start_documents;
            } else if switch(283.) {
                self.config.start_frequent = !self.config.start_frequent;
            } else {
                return;
            }
        } else if self.page == PANELS && (245. ..751.).contains(&x) {
            if x >= 677. && (START_TRANSPARENCY_Y - 40. ..START_TRANSPARENCY_Y - 6.).contains(&y) {
                self.config.start_frosted = !self.config.start_frosted;
                self.draw_panel();
            } else if x >= 677.
                && (TRAY_TRANSPARENCY_Y - 40. ..TRAY_TRANSPARENCY_Y - 6.).contains(&y)
            {
                self.config.tray_frosted = !self.config.tray_frosted;
                self.draw_panel();
            } else if x >= 677.
                && (MIXER_TRANSPARENCY_Y - 40. ..MIXER_TRANSPARENCY_Y - 6.).contains(&y)
            {
                self.config.mixer_frosted = !self.config.mixer_frosted;
                self.draw_panel();
            } else {
                if x <= 675. {
                    for (id, center) in [
                        (START_TRANSPARENCY_SLIDER, START_TRANSPARENCY_Y),
                        (TRAY_TRANSPARENCY_SLIDER, TRAY_TRANSPARENCY_Y),
                        (MIXER_TRANSPARENCY_SLIDER, MIXER_TRANSPARENCY_Y),
                        (PANEL_ROUNDNESS_SLIDER, PANEL_ROUNDNESS_Y),
                        (TRAY_ICON_SIZE_SLIDER, TRAY_ICON_SIZE_Y),
                        (TRAY_COLUMNS_SLIDER, TRAY_COLUMNS_Y),
                    ] {
                        if (y - center).abs() < 15. {
                            self.slider = id;
                            SetCapture(self.settings);
                            self.slide(x);
                            return;
                        }
                    }
                }
                return;
            }
        } else if self.page == APPEARANCE {
            if let Some(index) = (0..THEMES.len()).find(|&index| within(x, y, theme_button(index)))
            {
                self.choose_settings_style(THEMES[index].0);
            } else if let Some(index) =
                (0..ACCENTS.len()).find(|&index| within(x, y, accent_button(index)))
            {
                self.config.accent = ACCENTS[index];
                self.config.follow_windows = false;
            } else if within(x, y, (599., 323., 152., 34.)) {
                self.pick_color(ColorTarget::Accent);
                return;
            } else if switch(243.) {
                self.config.follow_windows = !self.config.follow_windows;
                if self.config.follow_windows {
                    self.refresh_system_theme();
                    return;
                }
            } else if switch(400.) {
                self.config.settings_frosted = !self.config.settings_frosted;
            } else if switch(453.) {
                self.config.animations = !self.config.animations;
            } else {
                return;
            }
        } else if self.page == CLOCK {
            let clock = &mut self.config.clock_options;
            if switch(239.) {
                clock.show_date = !clock.show_date;
            } else if switch(292.) {
                clock.show_seconds = !clock.show_seconds;
            } else if switch(345.) {
                clock.twenty_four_hours = !clock.twenty_four_hours;
            } else if switch(398.) {
                clock.media_indicator = !clock.media_indicator;
            } else {
                return;
            }
        } else if self.page == 6 && (245. ..751.).contains(&x) {
            if switch(128.) {
                self.config.auto_update = !self.config.auto_update;
                if self.config.auto_update {
                    self.updater.check_soon();
                }
            } else if switch(301.) {
                self.toggle_autostart();
            } else if switch(362.) {
                self.config.command_palette_enabled = !self.config.command_palette_enabled;
                self.palette.set_enabled(self.config.command_palette_enabled);
            } else if switch(416.) {
                self.config.winss_enabled = !self.config.winss_enabled;
                self.screenshot.set_enabled(self.config.winss_enabled);
            } else if within(x, y, (245., 471., 236., 34.)) {
                self.screenshot.settings();
                return;
            } else if within(x, y, (245., 617., 260., 34.)) {
                self.restore_defaults();
                return;
            } else if (220. ..254.).contains(&y) && x < 515. && self.updater.is_installed() {
                self.update_action();
                return;
            } else {
                return;
            }
        } else if self.page == taskbar_widgets::PAGE && (245. ..751.).contains(&x) {
            if (112. ..146.).contains(&y) && x < 405. {
                self.widgets.refresh();
                self.widgets.status = "";
            } else if (162. ..196.).contains(&y)
                && x >= 527.
                && !self.config.taskbar_widgets.is_empty()
            {
                self.clear_taskbar_widget();
            } else if (215. ..215. + 46. * taskbar_widgets::ROWS as f32).contains(&y)
                && (y - 215.) % 46. < 34.
            {
                self.choose_taskbar_widget(((y - 215.) / 46.) as usize);
            }
            self.draw_settings();
            return;
        } else {
            return;
        }
        self.changed();
    }

    unsafe fn pick_music_gif(&mut self) {
        let Some(path) = apps::choose_file(
            self.settings,
            "GIF animasyonu\0*.gif\0",
            "Müzik göstergesi için GIF seç",
        ) else {
            return;
        };
        if let Err(message) = self.dancer.import(&path) {
            MessageBoxW(
                self.settings,
                wide(message).as_ptr(),
                wide("GIF eklenemedi").as_ptr(),
                MB_OK | MB_ICONWARNING,
            );
            return;
        }
        self.config.music_indicator = dancer::Indicator::Custom;
        self.media_play_started = Instant::now();
        self.changed();
    }

    unsafe fn restore_defaults(&mut self) {
        if MessageBoxW(
            self.settings,
            wide("Ayarlar ve sabitlenenler kayıtlı varsayılanlarına döndürülsün mü?").as_ptr(),
            wide("Varsayılana dön").as_ptr(),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        ) != IDYES
        {
            return;
        }
        let mut defaults = Config::reset_profile();
        if defaults.monitors.is_empty() {
            if let Some(primary) = self.surfaces.iter().find(|surface| surface.monitor.primary) {
                defaults
                    .monitors
                    .insert(primary.monitor.id.clone(), MonitorPrefs::default());
            }
        }
        if defaults.autostart != self.config.autostart && !autostart::set(defaults.autostart) {
            defaults.autostart = self.config.autostart;
        }
        if defaults.taskbar_widgets != self.config.taskbar_widgets && !self.widgets.detach() {
            defaults.taskbar_widgets = self.config.taskbar_widgets.clone();
        }
        self.config = defaults;
        self.palette.set_enabled(self.config.command_palette_enabled);
        self.screenshot.set_enabled(self.config.winss_enabled);
        self.configure_win_start();
        self.weather.reset_forecast();
        self.app_scroll = 0;
        self.media_commands
            .send(media::Command::SetPriority(self.config.media_priority));
        self.sync_taskbars();
        self.config.save();
        self.reload_pins();
        self.draw_settings();
    }
    pub unsafe fn slide(&mut self, x: f32) {
        let t = ((x - ADWAITA_SLIDER_X) / ADWAITA_SLIDER_W).clamp(0., 1.);
        match self.slider {
            1 => self.config.transparency = (t * 100.).round() as u8,
            2 => self.config.dock_transparency = (t * 100.).round() as u8,
            3 => self.config.glow_intensity = (t * 100.).round() as u8,
            10 => self.config.icon_size = (24. + t * 40.).round(),
            11 => self.config.icon_gap = (4. + t * 20.).round(),
            12 => self.config.dock_height = (56. + t * 74.).round(),
            13 => self.config.compact_scale = (70. + t * 80.).round() / 100.,
            14 => self.config.expanded_scale = (70. + t * 80.).round() / 100.,
            15 => self.config.bar_height = (24. + t * 24.).round(),
            16 => self.config.hide_delay = (80. + t * 720.).round() as u64,
            17 => self.config.show_delay = (t * 300.).round() as u64,
            20 => self.config.dock_border_width = ((0.5 + t * 7.5) * 10.).round() / 10.,
            22 => self.config.dock_trigger_width = ((120. + t * 1480.) / 10.).round() * 10.,
            23 => self.config.dock_trigger_height = (1. + t * 31.).round(),
            21 => self.config.dock_bottom_offset = (t * 96.).round(),
            18 => self.config.dock_padding = (12. + t * 68.).round(),
            START_TRANSPARENCY_SLIDER => {
                self.config.start_transparency = Some((t * 100.).round() as u8)
            }
            TRAY_TRANSPARENCY_SLIDER => {
                self.config.tray_transparency = Some((t * 100.).round() as u8)
            }
            MIXER_TRANSPARENCY_SLIDER => {
                self.config.mixer_transparency = Some((t * 100.).round() as u8)
            }
            DOCK_ROUNDNESS_SLIDER => self.config.dock_roundness = (t * 100.).round() as u8,
            PANEL_ROUNDNESS_SLIDER => self.config.panel_roundness = (t * 100.).round() as u8,
            TRAY_ICON_SIZE_SLIDER => {
                self.config.tray_icon_size =
                    (panels::TRAY_ICON_MIN + t * (panels::TRAY_ICON_MAX - panels::TRAY_ICON_MIN)).round()
            }
            TRAY_COLUMNS_SLIDER => self.config.tray_max_columns = (2. + t * 10.).round() as usize,
            _ => return,
        }
        self.draw_settings();
        if matches!(
            self.slider,
            START_TRANSPARENCY_SLIDER | TRAY_TRANSPARENCY_SLIDER | MIXER_TRANSPARENCY_SLIDER
        ) {
            self.draw_panel();
        } else {
            if matches!(self.slider, PANEL_ROUNDNESS_SLIDER | TRAY_ICON_SIZE_SLIDER | TRAY_COLUMNS_SLIDER) {
                self.draw_panel();
            }
            self.tick(true);
        }
    }
    pub unsafe fn changed(&mut self) {
        self.config.save();
        self.draw_settings();
        self.tick(true);
    }
    unsafe fn pick_border_color(&mut self) {
        let rgb = |c: u32| ((c & 255) << 16) | (c & 0xff00) | ((c >> 16) & 255);
        let mut colors = [0u32; 16];
        let mut pick: CHOOSECOLORW = zeroed();
        pick.lStructSize = size_of::<CHOOSECOLORW>() as u32;
        pick.hwndOwner = self.settings;
        pick.rgbResult = rgb(self.config.dock_border_color);
        pick.lpCustColors = colors.as_mut_ptr();
        pick.Flags = CC_RGBINIT | CC_FULLOPEN;
        if ChooseColorW(&mut pick) != 0 {
            self.config.dock_border_color = 0xff000000 | rgb(pick.rgbResult);
            self.changed();
        }
    }
    unsafe fn pick_color(&mut self, target: ColorTarget) {
        let current = match target {
            ColorTarget::Dock => self.config.dock_color,
            ColorTarget::Top => self.config.top_color,
            ColorTarget::Accent => self.config.accent,
        };
        let rgb = |c: u32| ((c & 255) << 16) | (c & 0xff00) | ((c >> 16) & 255);
        let mut colors = [0u32; 16];
        let mut pick: CHOOSECOLORW = zeroed();
        pick.lStructSize = size_of::<CHOOSECOLORW>() as u32;
        pick.hwndOwner = self.settings;
        pick.rgbResult = rgb(current);
        pick.lpCustColors = colors.as_mut_ptr();
        pick.Flags = CC_RGBINIT | CC_FULLOPEN;
        if ChooseColorW(&mut pick) != 0 {
            let color = 0xff000000 | rgb(pick.rgbResult);
            match target {
                ColorTarget::Dock => self.config.dock_color = color,
                ColorTarget::Top => self.config.top_color = color,
                ColorTarget::Accent => self.config.accent = color,
            }
            self.config.follow_windows = false;
            self.changed();
        }
    }
}

fn size_rows(c: &Config) -> [(i32, f32, &'static str, f32, f32, f32, &'static str); 5] {
    [
        (11, 145., "İkonlar arası boşluk", c.icon_gap, 4., 24., " px"),
        (
            18,
            217.,
            "Dock sol / sağ iç boşluk",
            c.dock_padding,
            12.,
            80.,
            " px",
        ),
        (12, 289., "Dock yüksekliği", c.dock_height, 56., 130., " px"),
        (
            16,
            361.,
            "Gizlenme gecikmesi",
            c.hide_delay as f32,
            80.,
            800.,
            " ms",
        ),
        (
            17,
            433.,
            "Kenarda açılma gecikmesi",
            c.show_delay as f32,
            0.,
            300.,
            " ms",
        ),
    ]
}

include!("settings_adwaita.rs");
