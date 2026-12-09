// GNOME Settings-inspired native layout. This is a separate settings renderer,
// with its own scrollable control tree and click targets. Config mutations are
// deliberately delegated to the existing handlers to keep their side effects.
pub const ADWAITA_W: f32 = 960.;
pub const ADWAITA_H: f32 = 700.;
const ADWAITA_RAIL: f32 = 252.;
const ADWAITA_LEFT: f32 = 290.;
const ADWAITA_RIGHT: f32 = 925.;
const ADWAITA_CONTENT_TOP: f32 = 69.;
const ADWAITA_CONTENT_BOTTOM: f32 = 680.;
const ADWAITA_SLIDER_X: f32 = 312.;
const ADWAITA_SLIDER_W: f32 = 508.;
// Display confirmation is a fixed modal, not a scrollable row. Changing the
// refresh rate may resize/reposition the settings window while it is open.
const DISPLAY_CONFIRM_KEEP: (f32,f32,f32,f32) = (606., 403., 238., 52.);
const DISPLAY_CONFIRM_REVERT: (f32,f32,f32,f32) = (367., 403., 221., 52.);
const DISPLAY_CONFIRM_TIMEOUT_SECS: u64 = 25;
// The enlarged editor occupies most of the Settings window. These rects
// remain in logical (960×700) coordinates at every Windows DPI scale.
const DISPLAY_EDITOR_CANVAS: (f32,f32,f32,f32) = (58., 135., 844., 420.);
const DISPLAY_EDITOR_CLOSE: (f32,f32,f32,f32) = (871., 40., 39., 38.);
const DISPLAY_EDITOR_MINUS: (f32,f32,f32,f32) = (616., 584., 43., 40.);
const DISPLAY_EDITOR_PLUS: (f32,f32,f32,f32) = (668., 584., 43., 40.);
const DISPLAY_EDITOR_FIT: (f32,f32,f32,f32) = (720., 584., 92., 40.);
const DISPLAY_EDITOR_IDENTIFY: (f32,f32,f32,f32) = (68., 584., 112., 40.);
const DISPLAY_EDITOR_RESET: (f32,f32,f32,f32) = (568., 638., 135., 40.);
const DISPLAY_EDITOR_APPLY: (f32,f32,f32,f32) = (716., 638., 194., 40.);
// The original GNOME-inspired style previews remain in the sprite sheet, but
// desktop backgrounds use independently licensed, high-resolution GNOME
// artworks with their own lightweight thumbnails.
const ADWAITA_APPEARANCE_X: f32 = 342.;
const ADWAITA_APPEARANCE_W: f32 = 516.;
const ADWAITA_GREEN: u32 = 0xff36a65a;
const ADWAITA_COLORS: [u32; 9] = [
    0xff368de3, 0xff2497a4, 0xff399e5b,
    0xffd59b17, 0xfff46d18, 0xffe13d56,
    0xffcb669e, 0xff9548b4, 0xff6b90a7,
];
const GNOME_STYLE_CROPS: [(f32, f32, f32, f32); 2] = [
    (649., 232., 191., 145.),
    (905., 244., 174., 128.),
];
struct GnomeWallpaperAsset {
    name: &'static str,
    file_name: &'static str,
    full: &'static [u8],
    preview: &'static [u8],
}

// Top row: light wallpapers; second row: matching dark variants.
// GNOME Backgrounds 48, CC BY-SA 3.0. See assets/gnome-wallpapers/CREDITS.txt.
const GNOME_WALLPAPERS: [GnomeWallpaperAsset; 6] = [
    GnomeWallpaperAsset {
        name: "Adwaita · Açık", file_name: "adwaita-l.jpg",
        full: include_bytes!("../assets/gnome-wallpapers/adwaita-l.jpg"),
        preview: include_bytes!("../assets/gnome-wallpapers/adwaita-l-thumb.jpg"),
    },
    GnomeWallpaperAsset {
        name: "Blobs · Açık", file_name: "blobs-l.jpg",
        full: include_bytes!("../assets/gnome-wallpapers/blobs-l.jpg"),
        preview: include_bytes!("../assets/gnome-wallpapers/blobs-l-thumb.jpg"),
    },
    GnomeWallpaperAsset {
        name: "Morph · Açık", file_name: "morphogenesis-l.jpg",
        full: include_bytes!("../assets/gnome-wallpapers/morphogenesis-l.jpg"),
        preview: include_bytes!("../assets/gnome-wallpapers/morphogenesis-l-thumb.jpg"),
    },
    GnomeWallpaperAsset {
        name: "Adwaita · Koyu", file_name: "adwaita-d.jpg",
        full: include_bytes!("../assets/gnome-wallpapers/adwaita-d.jpg"),
        preview: include_bytes!("../assets/gnome-wallpapers/adwaita-d-thumb.jpg"),
    },
    GnomeWallpaperAsset {
        name: "Blobs · Koyu", file_name: "blobs-d.jpg",
        full: include_bytes!("../assets/gnome-wallpapers/blobs-d.jpg"),
        preview: include_bytes!("../assets/gnome-wallpapers/blobs-d-thumb.jpg"),
    },
    GnomeWallpaperAsset {
        name: "Morph · Koyu", file_name: "morphogenesis-d.jpg",
        full: include_bytes!("../assets/gnome-wallpapers/morphogenesis-d.jpg"),
        preview: include_bytes!("../assets/gnome-wallpapers/morphogenesis-d-thumb.jpg"),
    },
];

#[derive(PartialEq, Eq)]
struct SettingsBackdropKey {
    width: i32,
    height: i32,
    is_light: bool,
    frosted: bool,
}

pub(super) struct SettingsBackdropCache {
    key: SettingsBackdropKey,
    canvas: Canvas,
}

thread_local! {
    static GNOME_REFERENCE: std::cell::RefCell<Option<Artwork>> = const { std::cell::RefCell::new(None) };
    static GNOME_THUMBNAILS: std::cell::RefCell<Option<Vec<Option<Artwork>>>> = const { std::cell::RefCell::new(None) };
    // Cache failed loads too: a missing custom image must not be re-read for
    // every scroll and hover event.
    static GNOME_CUSTOM_BACKGROUND: std::cell::RefCell<Option<(String, Option<Artwork>)>> = const { std::cell::RefCell::new(None) };
}

// GDI+ must still be running when cached bitmaps are released. In particular,
// render-check shuts GDI+ down before the thread-local destructors run.
pub fn release_gnome_settings_artwork() {
    GNOME_REFERENCE.with(|slot| { slot.borrow_mut().take(); });
    GNOME_THUMBNAILS.with(|slot| { slot.borrow_mut().take(); });
    GNOME_CUSTOM_BACKGROUND.with(|slot| { slot.borrow_mut().take(); });
}

unsafe fn with_gnome_reference(f: impl FnOnce(&Artwork)) {
    GNOME_REFERENCE.with(|slot| {
        if slot.borrow().is_none() {
            *slot.borrow_mut() = Artwork::decode(include_bytes!("../gnome-exact-reference.png"));
        }
        if let Some(art) = slot.borrow().as_ref() { f(art); }
    });
}

unsafe fn with_custom_settings_wallpaper(path: &str, f: impl FnOnce(&Artwork)) {
    GNOME_CUSTOM_BACKGROUND.with(|slot| {
        if !slot.borrow().as_ref().is_some_and(|(cached, _)|cached == path) {
            let image = std::fs::read(path).ok()
                .filter(|data|data.len() <= 24_000_000)
                .and_then(|data| {
                    if let Ok(source) = image::load_from_memory(&data) {
                        let thumb = source.resize_to_fill(134, 100, image::imageops::FilterType::Triangle).to_rgba8();
                        let mut bgra = Vec::with_capacity(134 * 100 * 4);
                        for p in thumb.pixels() {
                            let a = p[3] as u16;
                            let premul = |c: u8| ((c as u16 * a + 127) / 255) as u8;
                            bgra.extend_from_slice(&[premul(p[2]), premul(p[1]), premul(p[0]), p[3]]);
                        }
                        Artwork::from_premultiplied(134, 100, bgra)
                    } else {
                        Artwork::decode(&data)
                    }
                });
            *slot.borrow_mut() = Some((path.to_owned(), image));
        }
        if let Some((_, Some(art))) = slot.borrow().as_ref() { f(art); }
    });
}
// Decode only the small gallery assets, once per UI session. Never decompress
// six full wallpapers while scrolling or repainting the Settings window.
unsafe fn with_gnome_thumbnail(index: usize, f: impl FnOnce(&Artwork)) -> bool {
    GNOME_THUMBNAILS.with(|slot| {
        if slot.borrow().is_none() {
            let previews = GNOME_WALLPAPERS.iter()
                .map(|wallpaper| Artwork::decode(wallpaper.preview))
                .collect::<Vec<_>>();
            *slot.borrow_mut() = Some(previews);
        }
        if let Some(preview) = slot.borrow().as_ref()
            .and_then(|tiles| tiles.get(index))
            .and_then(Option::as_ref)
        {
            f(preview);
            true
        } else {
            false
        }
    })
}

// These pictures belong to the Windows desktop, not to Umay Dock's Settings
// surface. Never change the actual wallpaper at startup or on repaint.
fn windows_wallpaper_folder() -> Result<std::path::PathBuf, String> {
    let local = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| "Windows kullanıcı veri klasörü bulunamadı.".to_string())?;
    let folder = std::path::PathBuf::from(local).join("Umay").join("Dock").join("Wallpapers");
    std::fs::create_dir_all(&folder).map_err(|e| format!("Arka plan klasörü açılamadı: {e}"))?;
    Ok(folder)
}

pub(super) fn built_in_desktop_wallpaper(index: usize) -> Result<std::path::PathBuf, String> {
    let asset = GNOME_WALLPAPERS.get(index)
        .ok_or_else(|| "Geçersiz arka plan seçimi.".to_string())?;
    let path = windows_wallpaper_folder()?.join(format!("gnome48-{}", asset.file_name));
    // Unlike the previous screenshot crops, these are the real 2560x1440
    // desktop files, stored under a stable user-local path only when selected.
    if std::fs::read(&path).ok().as_deref() != Some(asset.full) {
        std::fs::write(&path, asset.full)
            .map_err(|e| format!("Hazır arka plan kaydedilemedi: {e}"))?;
    }
    Ok(path)
}

pub(super) fn custom_desktop_wallpaper(original: &std::path::Path) -> Result<std::path::PathBuf, String> {
    // Windows accepts BMP, PNG and JPEG paths directly. WebP must be
    // converted because older Windows wallpaper APIs may not support it.
    let ext = original.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp") {
        return Ok(original.to_path_buf());
    }
    let data = std::fs::read(original).map_err(|e| format!("Resim okunamadı: {e}"))?;
    let image = image::load_from_memory(&data).map_err(|e| format!("Bu resim dönüştürülemedi: {e}"))?;
    let path = windows_wallpaper_folder()?.join("umay-custom-wallpaper.png");
    image.save_with_format(&path, image::ImageFormat::Png)
        .map_err(|e| format!("Windows resmi kaydedilemedi: {e}"))?;
    Ok(path)
}

pub(super) fn set_windows_desktop_wallpaper(path: &std::path::Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    let mut filename: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // The update is only performed on a user click. Notify Explorer and
    // persist the chosen wallpaper in the Windows user's profile.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            filename.as_mut_ptr().cast(),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    };
    if ok == 0 {
        Err(format!("Windows arka planı değiştiremedi: {}", std::io::Error::last_os_error()))
    } else {
        Ok(())
    }
}
const ADWAITA_MAIN_COUNT: usize = 7;
const ADWAITA_MORE_Y: f32 = 434.;
const ADWAITA_NAV: [(usize, &str, &str); PAGE_COUNT] = [
    (QUICK, "Genel Bakış", "\u{E80F}"),
    (APPEARANCE, "Görünüm", "\u{E790}"),
    (DOCK, "Alt Dock", "\u{E71D}"),
    (TOP, "Üst Çubuk", "\u{ECAA}"),
    (5, "Başlat", "\u{E8A7}"),
    (0, "Ekranlar", "\u{E7F4}"),
    (6, "Sistem", "\u{E713}"),
    (2, "Dock ölçüleri", "\u{E8A5}"),
    (4, "Gelişmiş Dock", "\u{E713}"),
    (3, "Sabit uygulamalar", "\u{E718}"),
    (CLOCK, "Saat ve tarih", "\u{E787}"),
    (1, "Müzik", "\u{E8D6}"),
    (taskbar_widgets::PAGE, "Bileşenler", "\u{E80A}"),
    (PANELS, "Panel stilleri", "\u{E790}"),
];

fn gnome_nav_y(index: usize) -> f32 {
    if index < ADWAITA_MAIN_COUNT {
        127. + index as f32 * 42.
    } else {
        475. + (index - ADWAITA_MAIN_COUNT) as f32 * 30.
    }
}

#[derive(Clone, Copy)]
enum AdwaitaPreview {
    Desktop,
    Dock,
    Top,
    Start,
    Panels,
    Clock,
    Music,
    Sizes,
    Screens,
}

#[derive(Clone, Copy)]
enum AdwaitaAction {
    None,
    Legacy(f32, f32),
    OpenWindowsActivation,
    OpenWindowsDisplay(&'static str),
    DisplayLayout,
    DisplayChoices(DisplayChoice),
    DisplayPick(DisplayChoice, usize),
    DisplayPrimary,
    DisplayIdentify,
    Slider(i32),
    Page(usize),
    Monitor(usize),
    Widget(usize),
    Expand,
    PinControls(usize),
    StyleChoices(bool),
}

#[derive(Clone, Copy)]
enum AdwaitaKind {
    Heading,
    Help,
    Toggle(bool),
    Slider { value: f32, min: f32, max: f32, suffix: &'static str },
    Link,
    Select(bool),
    Preview(AdwaitaPreview),
    ScreenLayout,
    Disclosure(bool),
    PinControls,
    StyleChoices(u8),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DisplayChoice { Resolution, Refresh, Orientation }

#[derive(Default)]
pub(super) struct DisplayCache {
    displays: Vec<display_settings::Display>,
    modes: Vec<display_settings::Mode>,
    mode_device: String,
    failure: String,
}

struct AdwaitaRow {
    y: f32,
    h: f32,
    label: String,
    detail: String,
    kind: AdwaitaKind,
    action: AdwaitaAction,
    x: f32,
    w: f32,
}

#[derive(Clone, Copy)]
pub(super) struct DisplayDrag {
    index: usize,
    start_cursor: (f32, f32),
    start_position: (i32, i32),
    proposed_position: (i32, i32),
    scale: f32,
}

#[derive(Clone)]
pub(super) struct DisplayPlacement {
    device_name: String,
    x: i32,
    y: i32,
}

struct AdwaitaBuilder {
    y: f32,
    rows: Vec<AdwaitaRow>,
    hide_details: bool,
}

impl AdwaitaBuilder {
    fn new() -> Self { Self { y: 130., rows: Vec::new(), hide_details: false } }
    fn push(&mut self, label: impl Into<String>, detail: impl Into<String>, kind: AdwaitaKind, action: AdwaitaAction, height: f32) {
        if self.hide_details { return; }
        self.rows.push(AdwaitaRow {
            y: self.y, h: height, label: label.into(), detail: detail.into(), kind, action,
            x: ADWAITA_LEFT, w: ADWAITA_RIGHT - ADWAITA_LEFT,
        });
        self.y += height + 3.;
    }
    fn heading(&mut self, label: &str) {
        if self.hide_details { return; }
        if !self.rows.is_empty() { self.y += 15.; }
        self.push(label, "", AdwaitaKind::Heading, AdwaitaAction::None, 30.);
    }
    fn help(&mut self, label: impl Into<String>) { self.push(label, "", AdwaitaKind::Help, AdwaitaAction::None, 43.); }
    fn preview(&mut self, label: &str, hint: &str, kind: AdwaitaPreview) {
        self.push(label, hint, AdwaitaKind::Preview(kind), AdwaitaAction::None, 126.);
    }
    fn screen_layout(&mut self) {
        self.push("Monitör yerleşimi", "Ekranı tutup sürükle; kenarlara otomatik hizalanır.",
            AdwaitaKind::ScreenLayout, AdwaitaAction::DisplayLayout, 279.);
    }
    fn screen_choice(&mut self,label:String,detail:&str,kind:DisplayChoice,
        choices:&[(String,bool)],expanded:bool) {
        self.push(label,detail,AdwaitaKind::Link,AdwaitaAction::DisplayChoices(kind),52.);
        if expanded {
            for (i,(label,on)) in choices.iter().take(36).enumerate() {
                self.push(format!("    {label}"),"",AdwaitaKind::Select(*on),
                    AdwaitaAction::DisplayPick(kind,i),43.);
            }
        }
    }
    fn style_choices(&mut self, dock: bool, glass: bool, frosted: bool) {
        let selected=if frosted {2} else if glass {1} else {0};
        self.push("Görünüm türü", "", AdwaitaKind::StyleChoices(selected),
            AdwaitaAction::StyleChoices(dock), 108.);
    }
    fn more(&mut self, expanded: bool) {
        self.push("Diğer seçenekler", if expanded { "Gizle" } else { "Gerektiğinde aç" },
            AdwaitaKind::Disclosure(expanded), AdwaitaAction::Expand, 49.);
        self.hide_details = !expanded;
    }
    fn toggle(&mut self, label: &str, detail: &str, value: bool, old_y: f32) {
        self.push(label, detail, AdwaitaKind::Toggle(value), AdwaitaAction::Legacy(500.,old_y), 48.);
    }
    fn toggle_at(&mut self, label: &str, detail: &str, value: bool, x: f32, y: f32) {
        self.push(label, detail, AdwaitaKind::Toggle(value), AdwaitaAction::Legacy(x,y), 48.);
    }
    fn link(&mut self, label: impl Into<String>, detail: impl Into<String>, x: f32, y: f32) {
        self.push(label, detail, AdwaitaKind::Link, AdwaitaAction::Legacy(x,y), 49.);
    }
    fn page(&mut self, label: &str, detail: &str, page: usize) {
        self.push(label, detail, AdwaitaKind::Link, AdwaitaAction::Page(page), 49.);
    }
    fn slider(&mut self, label: &str, desc: &str, id: i32, value: f32, min: f32, max: f32, unit: &'static str) {
        self.push(label, desc, AdwaitaKind::Slider{value,min,max,suffix:unit}, AdwaitaAction::Slider(id), 74.);
    }
    fn select(&mut self, label: impl Into<String>, detail: impl Into<String>, selected: bool, x: f32, y: f32) {
        self.push(label, detail, AdwaitaKind::Select(selected), AdwaitaAction::Legacy(x,y), 48.);
    }
    fn finish(self) -> Vec<AdwaitaRow> { self.rows }
}

fn adwaita_scroll_limit(rows: &[AdwaitaRow]) -> f32 {
    (rows.last().map_or(ADWAITA_CONTENT_TOP, |row|row.y + row.h + 24.) - ADWAITA_CONTENT_BOTTOM).max(0.)
}

fn adwaita_info_rect(row: &AdwaitaRow, scroll: f32) -> (f32, f32, f32, f32) {
    let anchor=row.y-scroll;
    let bh=187.;
    let by=if anchor+row.h+bh+8.<ADWAITA_CONTENT_BOTTOM {
        anchor+row.h+7.
    } else {
        (anchor-bh-7.).max(ADWAITA_CONTENT_TOP+9.)
    };
    (ADWAITA_RIGHT-357.,by,342.,bh)
}

fn adwaita_legacy_slider_y(page: usize, id: i32) -> Option<f32> {
    Some(match (page,id) {
        (QUICK,10)=>405.,
        (DOCK,10)=>138.,(DOCK,2)=>415.,(DOCK,27)=>DOCK_ROUNDNESS_Y,
        (TOP,15)=>138.,(TOP,1)=>311.,(TOP,13)=>376.,(TOP,14)=>442.,
        (1,3)=>207.,
        (2,11)=>145.,(2,18)=>217.,(2,12)=>289.,(2,16)=>361.,(2,17)=>433.,
        (4,20)=>250.,(4,21)=>330.,(4,22)=>480.,(4,23)=>550.,
        (PANELS,24)=>START_TRANSPARENCY_Y,(PANELS,25)=>TRAY_TRANSPARENCY_Y,
        (PANELS,26)=>MIXER_TRANSPARENCY_Y,(PANELS,28)=>PANEL_ROUNDNESS_Y,
        (PANELS,29)=>TRAY_ICON_SIZE_Y,(PANELS,30)=>TRAY_COLUMNS_Y,
        _=>return None,
    })
}

impl App {
    unsafe fn show_display_confirmation(&mut self) {
        if !self.settings.is_null() {
            // show_settings recenters it on the *new* primary monitor, makes
            // it visible and returns keyboard focus after a mode switch.
            self.show_settings();
            // Keep the action reachable above fullscreen/ordinary windows,
            // then restore normal z-order when the trial is resolved.
            SetWindowPos(self.settings,HWND_TOPMOST,0,0,0,0,
                SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE);
            SetForegroundWindow(self.settings);
        }
    }

    unsafe fn close_display_confirmation(&mut self) {
        if !self.settings.is_null() {
            SetWindowPos(self.settings,HWND_NOTOPMOST,0,0,0,0,
                SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE);
        }
    }

    unsafe fn paint_display_confirmation(&self,c:&Canvas,fg:u32,accent:u32,light:bool,seconds:u64) {
        // Unclipped overlay: always visible irrespective of the scroll offset,
        // search state, current page or how many monitor rows are present.
        c.rect(0.,0.,ADWAITA_W,ADWAITA_H,0.,0xb9000000);
        let x=338.;let y=218.;let w=548.;let h=259.;
        c.rect(x,y,w,h,16.,if light{0xfff8fafc}else{0xff303642});
        c.focus_outline(x,y,w,h,16.,accent);
        c.glyph("\u{E7F4}",x+21.,y+21.,25.,accent);
        c.text_line("Ekran ayarları korunsun mu?",x+58.,y+22.,460.,19.,fg,true);
        c.text_line("Yeni ekran ayarı uygulandı. Görüntü düzgünse onaylayın.",
            x+23.,y+73.,w-45.,13.,fg,false);
        let remaining=if seconds==0 {
            "Otomatik geri alma başarısızsa Geri al'a tekrar basın.".to_owned()
        } else {
            format!("{} saniye içinde onaylanmazsa önceki ayarlara dönülecek.",seconds)
        };
        c.text_line(&remaining,x+23.,y+103.,w-45.,12.,fg,false);
        let bar_x=x+24.;let bar_y=y+144.;let bar_w=w-48.;
        c.rect(bar_x,bar_y,bar_w,6.,3.,if light{0xffd6dce5}else{0xff535b68});
        c.rect(bar_x,bar_y,bar_w*(seconds.min(DISPLAY_CONFIRM_TIMEOUT_SECS) as f32/DISPLAY_CONFIRM_TIMEOUT_SECS as f32),6.,3.,accent);
        c.rect(DISPLAY_CONFIRM_REVERT.0,DISPLAY_CONFIRM_REVERT.1,DISPLAY_CONFIRM_REVERT.2,DISPLAY_CONFIRM_REVERT.3,
            10.,if light{0xffe3e6ed}else{0xff4b5260});
        c.centered_text_line("Geri al",DISPLAY_CONFIRM_REVERT.0,DISPLAY_CONFIRM_REVERT.1+16.,
            DISPLAY_CONFIRM_REVERT.2,17.,fg,true);
        c.rect(DISPLAY_CONFIRM_KEEP.0,DISPLAY_CONFIRM_KEEP.1,DISPLAY_CONFIRM_KEEP.2,DISPLAY_CONFIRM_KEEP.3,10.,accent);
        c.centered_text_line("Değişiklikleri koru",DISPLAY_CONFIRM_KEEP.0,DISPLAY_CONFIRM_KEEP.1+16.,
            DISPLAY_CONFIRM_KEEP.2,17.,0xffffffff,true);
    }

    pub(super) unsafe fn render_display_confirmation_preview(&self,path:&std::path::Path) {
        // Visual test only: no actual mode switch or PendingChange is created.
        let c=Canvas::new(ADWAITA_W as i32,ADWAITA_H as i32,1.);
        let ui=Ui::new(&self.config);
        let light=theme::bright(ui.surface);
        self.paint_adwaita_backdrop(&c,light);
        self.paint_display_confirmation(&c,
            if light{0xff232329}else{0xfff4f2f5},ui.accent,light,19);
        c.save(path);
    }
    unsafe fn clear_display_identifiers(&mut self) {
        for overlay in self.display_overlays.drain(..) {
            if !overlay.is_null() {DestroyWindow(overlay);}
        }
        if !self.display_overlay_font.is_null() {
            DeleteObject(self.display_overlay_font as _);
            self.display_overlay_font=null_mut();
        }
        self.display_overlays_until=None;
    }

    unsafe fn show_display_identifiers(&mut self) {
        self.clear_display_identifiers();
        self.display_overlay_font=CreateFontW(70,0,0,0,700,0,0,0,0,0,0,0,0,wide("Segoe UI").as_ptr());
        for (i,surface) in self.surfaces.iter().enumerate() {
            let rect=&surface.monitor.rect;
            let width=180;
            let height=125;
            let x=rect.left+(rect.right-rect.left-width)/2;
            let y=rect.top+(rect.bottom-rect.top-height)/2;
            let overlay=CreateWindowExW(
                WS_EX_TOPMOST|WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE|WS_EX_LAYERED|WS_EX_TRANSPARENT,
                wide("STATIC").as_ptr(),wide(&(i+1).to_string()).as_ptr(),
                // SS_CENTER = 0x1, SS_CENTERIMAGE = 0x200 (STATIC styles).
                WS_POPUP|0x0001|0x0200,
                x,y,width,height,null_mut(),null_mut(),GetModuleHandleW(null()),null(),
            );
            if !overlay.is_null() {
                SetLayeredWindowAttributes(overlay,0,235,LWA_ALPHA);
                if !self.display_overlay_font.is_null() {
                    SendMessageW(overlay,WM_SETFONT,self.display_overlay_font as usize,1);
                }
                ShowWindow(overlay,SW_SHOWNOACTIVATE);
                self.display_overlays.push(overlay);
            }
        }
        if !self.display_overlays.is_empty() {
            self.display_overlays_until=Some(Instant::now()+std::time::Duration::from_secs(4));
        }
    }
    fn selected_windows_display(&self) -> Option<&display_settings::Display> {
        let id=&self.surfaces.get(self.selected)?.monitor.id;
        self.display_cache.displays.iter().find(|d|d.device_name.eq_ignore_ascii_case(id))
    }

    fn selected_display_modes(&self) -> &[display_settings::Mode] {
        if self.selected_windows_display().is_some_and(|d|
            d.device_name.eq_ignore_ascii_case(&self.display_cache.mode_device)) {
            &self.display_cache.modes
        } else { &[] }
    }

    pub unsafe fn refresh_display_cache(&mut self) {
        match display_settings::enumerate() {
            Ok(displays) => {
                if self.display_pending.is_none() && self.display_cache.displays!=displays {
                    // A cable/hotplug or external Windows display change
                    // invalidates uncommitted pixel coordinates.
                    self.settings_nav.screen_layout=None;
                    self.settings_nav.screen_drag=None;
                }
                self.display_cache.displays=displays;
                self.display_cache.failure.clear();
                self.refresh_display_modes();
            },
            Err(e) => {
                self.display_cache.displays.clear();
                self.display_cache.modes.clear();
                self.display_cache.mode_device.clear();
                self.display_cache.failure=e;
            },
        }
    }

    unsafe fn refresh_display_modes(&mut self) {
        let device=self.selected_windows_display().map(|d|d.device_name.clone());
        if let Some(device)=device {
            if self.display_cache.mode_device!=device {
                self.display_cache.modes=display_settings::available_modes(&device).unwrap_or_default();
                self.display_cache.mode_device=device;
            }
        } else {
            self.display_cache.modes.clear();
            self.display_cache.mode_device.clear();
        }
    }

    fn screen_options(&self,kind:DisplayChoice)->Vec<(String,bool)> {
        let Some(d)=self.selected_windows_display() else {return Vec::new();};
        let modes=self.selected_display_modes();
        match kind {
            DisplayChoice::Resolution=>{
                let mut seen=std::collections::HashSet::new();
                modes.iter().filter(|m|m.orientation==d.orientation && seen.insert((m.width,m.height)))
                    .map(|m|(format!("{} × {}",m.width,m.height),m.width==d.width&&m.height==d.height))
                    .collect()
            },
            DisplayChoice::Refresh=>{
                let mut seen=std::collections::HashSet::new();
                modes.iter().filter(|m|m.orientation==d.orientation && m.width==d.width && m.height==d.height && seen.insert(m.hz))
                    .map(|m|(format!("{} Hz",m.hz),m.hz==d.hz)).collect()
            },
            DisplayChoice::Orientation=>{
                ["Yatay","Dikey (90°)","Yatay (180°)","Dikey (270°)"].iter().enumerate()
                    .map(|(i,label)|((*label).to_string(),d.orientation==i as u32)).collect()
            },
        }
    }

    fn screen_mode_for_choice(&self,kind:DisplayChoice,index:usize) -> Option<display_settings::Mode> {
        let d=self.selected_windows_display()?;
        let modes=self.selected_display_modes();
        let label=self.screen_options(kind).get(index)?.0.clone();
        match kind {
            DisplayChoice::Resolution=>{
                modes.iter().filter(|m|m.orientation==d.orientation &&
                    format!("{} × {}",m.width,m.height)==label)
                    .min_by_key(|m|m.hz.abs_diff(d.hz)).copied()
            },
            DisplayChoice::Refresh=>{
                modes.iter().filter(|m|m.orientation==d.orientation &&
                    m.width==d.width&&m.height==d.height&&format!("{} Hz",m.hz)==label)
                    .next().copied()
            },
            DisplayChoice::Orientation=>{
                let orientation=index as u32;
                let desired_portrait=(orientation%2)==1;
                let target_width=if desired_portrait!=(d.orientation%2==1){d.height}else{d.width};
                let target_height=if desired_portrait!=(d.orientation%2==1){d.width}else{d.height};
                modes.iter().filter(|m|m.orientation==orientation)
                    .min_by_key(|m| {
                        m.width.abs_diff(target_width) as u64
                            +m.height.abs_diff(target_height) as u64
                            +m.hz.abs_diff(d.hz) as u64
                    }).copied()
            },
        }
    }

    unsafe fn start_display_change(&mut self,result:Result<display_settings::PendingChange,String>) {
        match result {
            Ok(pending)=>{
                self.display_pending=Some(pending);
                self.display_status="Ekran ayarı deneme olarak uygulandı. Onaylanmazsa otomatik geri alınır.".to_owned();
                self.settings_nav.scroll=0.;
                self.settings_nav.screen_choice=None;
                self.settings_nav.display_modal_last_seconds=None;
                self.sync_display_surfaces();
                self.refresh_display_cache();
            },
            Err(error)=>self.display_status=format!("Ekran ayarı değiştirilemedi: {error}"),
        }
        if self.display_pending.is_some() {
            self.show_display_confirmation();
        } else {self.draw_settings();}
    }

    unsafe fn apply_display_pick(&mut self,kind:DisplayChoice,index:usize) {
        let target=self.selected_windows_display().map(|d|d.device_name.clone());
        let mode=self.screen_mode_for_choice(kind,index);
        if let (Some(device),Some(mode))=(target,mode) {
            self.start_display_change(display_settings::apply_mode(&device,mode,std::time::Duration::from_secs(DISPLAY_CONFIRM_TIMEOUT_SECS)));
        } else {
            self.display_status="Bu ekran için seçilen görüntü modu desteklenmiyor.".to_owned();
            self.draw_settings();
        }
    }

    pub(super) unsafe fn confirm_display_change(&mut self,keep:bool) {
        let result=self.display_pending.as_mut().map(|pending|
            if keep{pending.confirm()}else{pending.revert()});
        let still_pending=self.display_pending.as_ref().is_some_and(|pending|pending.is_pending());
        if !still_pending {
            self.display_pending.take();
            self.settings_nav.display_modal_last_seconds=None;
            self.close_display_confirmation();
        }
        self.display_status=match result {
            Some(Ok(()))=>(if keep{"Ekran ayarları kaydedildi."}else{"Önceki ekran ayarlarına dönüldü."}).to_owned(),
            Some(Err(e))=>format!("Ekran ayarı işlemi başarısız: {e}"),
            None=>"Bekleyen ekran değişikliği yok.".to_owned(),
        };
        if !still_pending {
            self.sync_display_surfaces();
            self.refresh_display_cache();
        }
        self.draw_settings();
    }

    pub unsafe fn poll_display_preview(&mut self) {
        // WM_DISPLAYCHANGE can be missed while Windows calls us reentrantly;
        // recover without requiring a full Umay restart. This probe is read-only.
        if Instant::now() >= self.display_probe_due {
            self.display_probe_due=Instant::now()+std::time::Duration::from_secs(4);
            if self.display_pending.is_none()
                && self.settings_nav.screen_drag.is_none()
                && self.settings_nav.screen_layout_pan_drag.is_none()
                && self.sync_display_surfaces()
            {
                self.refresh_display_cache();
                if self.settings_open && self.page==0 { self.draw_settings(); }
            }
        }
        if self.display_overlays_until.is_some_and(|deadline|Instant::now()>=deadline) {
            self.clear_display_identifiers();
        }
        if self.display_pending.as_ref().is_some_and(|pending|!pending.is_pending()) {
            self.display_pending.take();
            self.settings_nav.display_modal_last_seconds=None;
            self.close_display_confirmation();
            self.display_status="Ekran ayarı onaylanmadığı için otomatik olarak geri alındı.".to_owned();
            self.sync_display_surfaces();
            self.refresh_display_cache();
        }
        if self.settings_open {
            if let Some(pending)=self.display_pending.as_ref() {
                let remaining=pending.seconds_left();
                if self.settings_nav.display_modal_last_seconds!=Some(remaining) {
                    self.settings_nav.display_modal_last_seconds=Some(remaining);
                    self.draw_settings();
                }
            }
        }
    }

    pub(super) unsafe fn sync_display_surfaces(&mut self) -> bool {
        // WM_DISPLAYCHANGE can be delivered synchronously while the settings
        // click handler holds the app's dispatch guard. Reconcile explicitly
        // so Dock/Top never keep using stale monitor rectangles after rotate
        // or resize, without rebuilding surfaces unnecessarily.
        let now=monitors();
        let mismatch=now.len()!=self.surfaces.len() || now.iter().any(|current| {
            !self.surfaces.iter().any(|surface| {
                let old=&surface.monitor;
                old.id==current.id && old.rect.left==current.rect.left
                    && old.rect.top==current.rect.top && old.rect.right==current.rect.right
                    && old.rect.bottom==current.rect.bottom && old.primary==current.primary
                    && (old.scale-current.scale).abs()<0.001
            })
        });
        if mismatch {
            let old_id=self.surfaces.get(self.selected).map(|s|s.monitor.id.clone());
            self.setup_surfaces();
            if let Some(old_id)=old_id {
                if let Some(index)=self.surfaces.iter().position(|s|s.monitor.id==old_id) {
                    self.selected=index;
                }
            }
            // A detached widget can prevent the surface rebuild. Only claim a
            // successful refresh once the live display count has been matched.
            return self.surfaces.len()==now.len();
        }
        false
    }
    unsafe fn gnome_appearance_click(&mut self, x: f32, y: f32) -> bool {
        let y = y + self.settings_nav.scroll;
        if within(x, y, (408., 119., 183., 153.)) {
            self.choose_settings_style(WindowTheme::Light);
            self.changed();
            return true;
        }
        if within(x, y, (609., 119., 183., 153.)) {
            self.choose_settings_style(WindowTheme::Dark);
            self.changed();
            return true;
        }
        for (i, &color) in ADWAITA_COLORS.iter().enumerate() {
            if within(x, y, (367. + i as f32 * 53., 351., 34., 34.)) {
                self.config.accent = color;
                self.config.follow_windows = false;
                self.changed();
                return true;
            }
        }
        if within(x, y, (715., 413., 146., 35.)) {
            if let Some(file) = apps::choose_file(
                self.settings,
                "Görseller\0*.png;*.jpg;*.jpeg;*.webp;*.bmp\0Tüm dosyalar\0*.*\0",
                "Windows masaüstü arka planı seç",
            ) {
                let path = file.to_string_lossy().to_string();
                let valid = std::fs::read(&file).ok().filter(|data| data.len() <= 24_000_000)
                    .and_then(|data| Artwork::decode(&data)).is_some();
                if valid {
                    let result = custom_desktop_wallpaper(&file)
                        .and_then(|prepared| set_windows_desktop_wallpaper(&prepared));
                    match result {
                        Ok(()) => {
                            self.config.settings_wallpaper_custom = Some(path);
                            self.config.settings_wallpaper = 6;
                            self.config.settings_wallpaper_applied = true;
                            self.config.settings_wallpaper_gallery_version = 1;
                            self.changed();
                        }
                        Err(reason) => {
                            MessageBoxW(self.settings, wide(&reason).as_ptr(),
                                wide("Windows masaüstü arka planı").as_ptr(), MB_OK | MB_ICONINFORMATION);
                        }
                    }
                } else {
                    MessageBoxW(self.settings, wide("Bu resim açılamadı. PNG, JPEG veya WebP seç.").as_ptr(),
                        wide("Umay Dock").as_ptr(), MB_OK | MB_ICONINFORMATION);
                }
            }
            return true;
        }
        let count = if self.config.settings_wallpaper_custom.is_some() { 7 } else { 6 };
        for i in 0..count {
            let column = i % 3;
            let row = i / 3;
            let px = 382. + column as f32 * 150.;
            let py = 466. + row as f32 * 111.;
            if within(x, y, (px, py, 134., 101.)) {
                if i == 6 && within(x, y, (px + 109., py + 3., 25., 24.)) {
                    // Removing the selected custom tile must also update
                    // Windows, otherwise the checkmark would misrepresent it.
                    if self.config.settings_wallpaper == 6 && self.config.settings_wallpaper_applied {
                        let fallback = default_wallpaper_choice() as usize;
                        if let Err(reason) = built_in_desktop_wallpaper(fallback)
                            .and_then(|path|set_windows_desktop_wallpaper(&path)) {
                            MessageBoxW(self.settings, wide(&reason).as_ptr(),
                                wide("Windows masaüstü arka planı").as_ptr(), MB_OK | MB_ICONINFORMATION);
                            return true;
                        }
                        self.config.settings_wallpaper = fallback as u8;
                    }
                    self.config.settings_wallpaper_custom = None;
                    if self.config.settings_wallpaper == 6 {
                        self.config.settings_wallpaper = default_wallpaper_choice();
                    }
                } else {
                    let result = if i == 6 {
                        self.config.settings_wallpaper_custom.as_deref()
                            .map(|s| custom_desktop_wallpaper(std::path::Path::new(s))
                                .and_then(|path|set_windows_desktop_wallpaper(&path)))
                            .unwrap_or_else(||Err("Eklenen resim bulunamadı.".to_string()))
                    } else {
                        built_in_desktop_wallpaper(i)
                            .and_then(|path|set_windows_desktop_wallpaper(&path))
                    };
                    if let Err(reason) = result {
                        MessageBoxW(self.settings, wide(&reason).as_ptr(),
                            wide("Windows masaüstü arka planı").as_ptr(), MB_OK | MB_ICONINFORMATION);
                        return true;
                    }
                    self.config.settings_wallpaper = i as u8;
                    self.config.settings_wallpaper_applied = true;
                    self.config.settings_wallpaper_gallery_version = 1;
                }
                self.changed();
                return true;
            }
        }
        false
    }

    unsafe fn draw_gnome_appearance(
        &self, canvas: &Canvas, card: u32, foreground: u32, muted: u32, light: bool,
    ) {
        let scroll = self.settings_nav.scroll;
        let left = ADWAITA_APPEARANCE_X;
        let width = ADWAITA_APPEARANCE_W;
        let green = if light { 0xff1e8149 } else { ADWAITA_GREEN };
        canvas.text_line("Stil", left, 80. - scroll, width, 18., foreground, true);
        canvas.rect(left, 113. - scroll, width, 177., 13.,
            if light { 0xe5e9eaee } else { 0xc82f323b });
        let current_theme = self.config.settings_theme;
        let dark = match current_theme {
            WindowTheme::Dark => true,
            WindowTheme::Light => false,
            WindowTheme::System => !theme::system().light,
        };
        with_gnome_reference(|art| {
            for i in 0..2 {
                let x = 408. + i as f32 * 201.;
                if 127. - scroll > ADWAITA_CONTENT_BOTTOM || 243. - scroll < ADWAITA_CONTENT_TOP {
                    continue;
                }
                let (sx, sy, sw, sh) = GNOME_STYLE_CROPS[i];
                canvas.artwork_crop(art, x, 127. - scroll, 183., 116., sx, sy, sw, sh, 9.);
            }
        });
        for (i, caption) in ["Açık", "Koyu"].iter().enumerate() {
            let x = 408. + i as f32 * 201.;
            let selected = if i == 1 { dark } else { !dark };
            if selected { canvas.focus_outline(x - 3., 123. - scroll, 189., 124., 10., green); }
            canvas.centered_text_line(caption, x, 252. - scroll, 183., 15., foreground, false);
        }
        canvas.text_line("Buradan seçilen stil Windows'a da uygulanır.",
            left+12., 276.-scroll, width-24., 11., muted, false);
        canvas.text_line("Vurgu rengi", left, 307. - scroll, width, 18., foreground, true);
        canvas.rect(left, 344. - scroll, width, 59., 12.,
            if light { 0xe6edf0f3 } else { 0xc72e323b });
        for (i, &color) in ADWAITA_COLORS.iter().enumerate() {
            let x = 369. + i as f32 * 53.;
            let selected = if ADWAITA_COLORS.contains(&self.config.accent) {
                self.config.accent == color
            } else { i == 2 };
            if selected {
                canvas.circle(x - 4., 352. - scroll, 38., green);
                canvas.circle(x, 356. - scroll, 30.,
                    if light {0xfff3f3f3} else {0xff26332d});
                canvas.circle(x + 3., 359. - scroll, 24., color);
            } else {
                canvas.circle(x + 1., 356. - scroll, 30., color);
            }
        }
        canvas.text_line("Windows masaüstü arka planı", left, 420. - scroll, 340., 18., foreground, true);
        canvas.glyph("\u{E710}", 737., 418. - scroll, 17., foreground);
        canvas.text_line("Resim Ekle...", 758., 418. - scroll, 110., 15., foreground, true);
        let has_custom = self.config.settings_wallpaper_custom.is_some();
        let total = if has_custom { 7 } else { 6 };
        canvas.rect(left, 453. - scroll, width, if has_custom { 343. } else { 243. }, 13.,
            if light { 0xe8f1f1f1 } else { 0xca30333c });
        for i in 0..6 {
            let x = 382. + (i % 3) as f32 * 150.;
            let y = 466. + (i / 3) as f32 * 111. - scroll;
            if y > ADWAITA_CONTENT_BOTTOM || y + 100. < ADWAITA_CONTENT_TOP {
                continue;
            }
            if !with_gnome_thumbnail(i, |art| canvas.artwork_tile(art,x,y,134.,100.,7.)) {
                canvas.rect(x,y,134.,100.,7.,0xff30343d);
                canvas.text_line("Görsel açılamadı",x+9.,y+38.,118.,12.,0xffe9e9e9,false);
            }
        }
        if let Some(path) = self.config.settings_wallpaper_custom.as_deref() {
            if 688. - scroll <= ADWAITA_CONTENT_BOTTOM && 788. - scroll >= ADWAITA_CONTENT_TOP {
                with_custom_settings_wallpaper(path, |art| {
                    canvas.artwork_tile(art, 382., 688. - scroll, 134., 100., 7.);
                });
            }
        }
        for i in 0..total {
            let x = 382. + (i % 3) as f32 * 150.;
            let y = 466. + (i / 3) as f32 * 111. - scroll;
            if y > ADWAITA_CONTENT_BOTTOM || y + 100. < ADWAITA_CONTENT_TOP {
                continue;
            }
            if i == 6 {
                canvas.circle(x + 108., y + 4., 21., 0xbd282a31);
                canvas.glyph("\u{E711}", x + 112., y + 8., 12., 0xfff7f6f7);
                canvas.rect(x+6.,y+6.,84.,19.,6.,0xd51a2030);
                canvas.text_line("Özel resim",x+11.,y+9.,78.,11.,0xffffffff,true);
            } else {
                canvas.rect(x+5.,y+5.,121.,20.,6.,0xcb171d2a);
                canvas.text_line(GNOME_WALLPAPERS[i].name,
                    x+11., y+8., 113., 11., 0xffffffff, true);
            }
            if self.config.settings_wallpaper_applied
                && (i == 6 || self.config.settings_wallpaper_gallery_version == 1)
                && i == self.config.settings_wallpaper as usize
            {
                canvas.circle(x + 108., y + 72., 23., green);
                canvas.glyph("\u{E73E}", x + 113., y + 77., 13., 0xffffffff);
            }
        }
        // Maintain the original page's lower controls beyond the screenshot's
        // gallery via the normal scrollable row system.
        let _ = (card, muted);
    }

    pub unsafe fn settings_adwaita_hover(&mut self, x: f32, y: f32) {
        if self.settings_nav.screen_layout_expanded { return; }
        let hovered=if (12. ..ADWAITA_RAIL-12.).contains(&x) {
            ADWAITA_NAV.iter().enumerate().find_map(|(i,_)| {
                (self.settings_nav.sidebar_expanded || i < ADWAITA_MAIN_COUNT)
                    .then_some(())
                    .and_then(|_| within(x,y,(12.,gnome_nav_y(i),ADWAITA_RAIL-24.,34.)).then_some(i))
            })
        } else if !self.settings_nav.query.is_empty() {
            None
        } else if (ADWAITA_LEFT..ADWAITA_RIGHT).contains(&x) && (ADWAITA_CONTENT_TOP..ADWAITA_CONTENT_BOTTOM).contains(&y) {
            self.settings_hover_targets.borrow().iter().find_map(|&(index, hit)|
                within(x, y, hit).then_some(index))
        } else {None};
        if self.settings_nav.hovered!=hovered {
            self.settings_nav.hovered=hovered;
            if !self.settings_nav.scroll_redraw_pending {
                self.draw_settings();
            }
        }
    }

    fn display_layout_scale(&self, row: &AdwaitaRow) -> f32 {
        let rects=self.display_layout_rects();
        let Some(left)=rects.iter().map(|s|s.x).min() else {return 1.};
        let Some(top)=rects.iter().map(|s|s.y).min() else {return 1.};
        let right=rects.iter().map(|s|s.x.saturating_add(s.w)).max().unwrap_or(left+1);
        let bottom=rects.iter().map(|s|s.y.saturating_add(s.h)).max().unwrap_or(top+1);
        ((row.w-60.)/(right-left).max(1) as f32)
            .min((row.h-147.)/(bottom-top).max(1) as f32)
            .min(0.28)
    }

    fn display_layout_boxes(&self, row: &AdwaitaRow, y: f32) -> Vec<(usize,(f32,f32,f32,f32))> {
        let rects=self.display_layout_rects();
        let Some(left)=rects.iter().map(|s|s.x).min() else {return vec![];};
        let top=rects.iter().map(|s|s.y).min().unwrap_or(0);
        let right=rects.iter().map(|s|s.x.saturating_add(s.w)).max().unwrap_or(left+1);
        let bottom=rects.iter().map(|s|s.y.saturating_add(s.h)).max().unwrap_or(top+1);
        let factor=self.display_layout_scale(row);
        let display_w=(right-left) as f32 *factor;
        let display_h=(bottom-top) as f32 *factor;
        let start_x=row.x+(row.w-display_w)*0.5;
        let start_y=y+62.+((row.h-140.-display_h)*0.5).max(0.);
        rects.iter().enumerate().map(|(i,r)| {
            (i,(start_x+(r.x-left) as f32*factor,
                start_y+(r.y-top) as f32*factor,
                (r.w as f32*factor).max(16.),
                (r.h as f32*factor).max(16.)))
        }).collect()
    }

    fn display_layout_rects(&self)->Vec<display_layout::ScreenRect> {
        self.surfaces.iter().map(|s| {
            let rect=s.monitor.rect;
            let staged=self.settings_nav.screen_layout.as_ref()
                .and_then(|layout|layout.iter().find(|d|d.device_name==s.monitor.id));
            display_layout::ScreenRect {
                x:staged.map_or(rect.left,|d|d.x),
                y:staged.map_or(rect.top,|d|d.y),
                w:rect.right-rect.left,
                h:rect.bottom-rect.top,
                primary:s.monitor.primary,
            }
        }).collect()
    }

    fn display_editor_scale(&self)->f32 {
        let rects=self.display_layout_rects();
        let Some(left)=rects.iter().map(|r|r.x).min() else{return 1.;};
        let Some(top)=rects.iter().map(|r|r.y).min() else{return 1.;};
        let right=rects.iter().map(|r|r.x.saturating_add(r.w)).max().unwrap_or(left+1);
        let bottom=rects.iter().map(|r|r.y.saturating_add(r.h)).max().unwrap_or(top+1);
        let area=DISPLAY_EDITOR_CANVAS;
        let fit=((area.2-56.)/(right-left).max(1) as f32)
            .min((area.3-56.)/(bottom-top).max(1) as f32)
            .min(0.50);
        fit*self.settings_nav.screen_layout_zoom.max(0.5)
    }

    fn display_editor_boxes(&self)->Vec<(usize,(f32,f32,f32,f32))> {
        let rects=self.display_layout_rects();
        let Some(left)=rects.iter().map(|r|r.x).min() else{return Vec::new();};
        let top=rects.iter().map(|r|r.y).min().unwrap_or(0);
        let right=rects.iter().map(|r|r.x.saturating_add(r.w)).max().unwrap_or(left+1);
        let bottom=rects.iter().map(|r|r.y.saturating_add(r.h)).max().unwrap_or(top+1);
        let factor=self.display_editor_scale();
        let area=DISPLAY_EDITOR_CANVAS;
        let x0=area.0+(area.2-(right-left) as f32*factor)*0.5+self.settings_nav.screen_layout_pan.0;
        let y0=area.1+(area.3-(bottom-top) as f32*factor)*0.5+self.settings_nav.screen_layout_pan.1;
        rects.iter().enumerate().map(|(i,r)|
            (i,(x0+(r.x-left) as f32*factor,y0+(r.y-top) as f32*factor,
                (r.w as f32*factor).max(8.),(r.h as f32*factor).max(8.))))
            .collect()
    }

    unsafe fn start_display_monitor_drag(&mut self,index:usize,x:f32,y:f32,scale:f32) {
        if index>=self.surfaces.len(){return;}
        self.selected=index;
        self.refresh_display_modes();
        let rect=self.display_layout_rects()[index];
        self.settings_nav.screen_drag=Some(DisplayDrag {
            index,start_cursor:(x,y),start_position:(rect.x,rect.y),
            proposed_position:(rect.x,rect.y),scale,
        });
        SetCapture(self.settings);
        self.draw_settings();
    }

    unsafe fn show_display_editor(&mut self) {
        self.sync_display_surfaces();
        self.refresh_display_cache();
        self.settings_nav.screen_layout_expanded=true;
        self.settings_nav.focused=false;
        self.settings_nav.screen_layout_zoom=1.;
        self.settings_nav.screen_layout_pan=(0.,0.);
        self.settings_nav.screen_layout_pan_drag=None;
        self.settings_nav.screen_drag=None;
        self.draw_settings();
    }

    unsafe fn hide_display_editor(&mut self) {
        self.settings_nav.screen_layout_expanded=false;
        self.settings_nav.screen_layout_pan_drag=None;
        self.settings_nav.screen_drag=None;
        if GetCapture()==self.settings {ReleaseCapture();}
        self.draw_settings();
    }

    unsafe fn display_editor_click(&mut self,x:f32,y:f32) {
        if within(x,y,DISPLAY_EDITOR_CLOSE) {self.hide_display_editor();return;}
        if within(x,y,DISPLAY_EDITOR_MINUS) {
            self.settings_nav.screen_layout_zoom=(self.settings_nav.screen_layout_zoom*0.8).clamp(0.5,4.);
            self.draw_settings();return;
        }
        if within(x,y,DISPLAY_EDITOR_PLUS) {
            self.settings_nav.screen_layout_zoom=(self.settings_nav.screen_layout_zoom*1.25).clamp(0.5,4.);
            self.draw_settings();return;
        }
        if within(x,y,DISPLAY_EDITOR_FIT) {
            self.settings_nav.screen_layout_zoom=1.;
            self.settings_nav.screen_layout_pan=(0.,0.);
            self.draw_settings();return;
        }
        if within(x,y,DISPLAY_EDITOR_IDENTIFY) {self.show_display_identifiers();return;}
        if self.display_layout_changed() && within(x,y,DISPLAY_EDITOR_APPLY) {
            self.apply_staged_display_layout();return;
        }
        if self.display_layout_changed() && within(x,y,DISPLAY_EDITOR_RESET) {
            self.settings_nav.screen_layout=None;
            self.settings_nav.screen_layout_pan=(0.,0.);
            self.draw_settings();return;
        }
        if !within(x,y,DISPLAY_EDITOR_CANVAS){return;}
        if let Some((index,_))=self.display_editor_boxes().into_iter().rev()
            .find(|(_,rect)|within(x,y,*rect)) {
            self.start_display_monitor_drag(index,x,y,self.display_editor_scale());
        } else {
            let pan=self.settings_nav.screen_layout_pan;
            self.settings_nav.screen_layout_pan_drag=Some((x,y,pan.0,pan.1));
            SetCapture(self.settings);
        }
    }

    pub(super) unsafe fn settings_display_editor_key(&mut self,key:u16)->bool {
        if !self.settings_nav.screen_layout_expanded {return false;}
        if key==VK_ESCAPE as u16 {self.hide_display_editor();}
        // The enlarged editor is modal: suppress Settings search/navigation keys.
        true
    }

    unsafe fn paint_display_editor(&self,c:&Canvas,fg:u32,muted:u32,accent:u32,light:bool) {
        let panel=if light{0xfff0f2f6}else{0xff252b36};
        let canvas=if light{0xffdfe6ef}else{0xff161e29};
        let neutral=if light{0xffd2dbe5}else{0xff404956};
        c.rect(0.,0.,ADWAITA_W,ADWAITA_H,0.,if light{0xf5e7eaf0}else{0xf5151922});
        c.rect(34.,17.,892.,667.,17.,panel);
        c.text_line("Monitör yerleşimi",64.,46.,690.,23.,fg,true);
        c.text_line("Monitörleri sürükle, kenarlara hizala ve Uygula ile kaydet.",
            65.,84.,725.,14.,muted,false);
        c.rect(DISPLAY_EDITOR_CLOSE.0,DISPLAY_EDITOR_CLOSE.1,DISPLAY_EDITOR_CLOSE.2,
            DISPLAY_EDITOR_CLOSE.3,9.,neutral);
        c.glyph("\u{E711}",DISPLAY_EDITOR_CLOSE.0+13.,DISPLAY_EDITOR_CLOSE.1+12.,14.,fg);
        let (x,y,w,h)=DISPLAY_EDITOR_CANVAS;
        c.rect(x,y,w,h,12.,canvas);
        // Pan/zoom may move rectangles beyond the workspace; never render them
        // over the editor toolbar or header.
        let mut state=0;
        GdipSaveGraphics(c.g,&mut state);
        GdipSetClipRect(c.g,x,y,w,h,CombineModeIntersect);
        let rects=self.display_layout_rects();
        let factor=self.display_editor_scale();
        for (i,(mut bx,mut by,bw,bh)) in self.display_editor_boxes() {
            if let Some(drag)=self.settings_nav.screen_drag.filter(|d|d.index==i) {
                bx+=(drag.proposed_position.0-drag.start_position.0) as f32*factor;
                by+=(drag.proposed_position.1-drag.start_position.1) as f32*factor;
            }
            let active=i==self.selected;
            let outer=if active{accent}else{if light{0xff778598}else{0xff707b8d}};
            c.rect(bx,by,bw,bh,9.,outer);
            c.rect(bx+3.,by+3.,(bw-6.).max(1.),(bh-6.).max(1.),7.,
                if active{if light{0xffdbeeff}else{0xff1b4464}}
                else{if light{0xfff1f4f9}else{0xff333d4c}});
            if bw>=28. && bh>=28. {
                c.centered_text_line(&(i+1).to_string(),bx,by+(bh-30.)*0.5,bw,30.,fg,true);
            }
            if bw>=115. && bh>=92. {
                if let Some(r)=rects.get(i) {
                    c.centered_text_line(&format!("{} × {}",r.w,r.h),bx,by+bh-35.,bw,13.,muted,false);
                }
            }
        }
        GdipRestoreGraphics(c.g,state);
        if rects.is_empty() {
            c.centered_text_line("Bağlı monitör bulunamadı.",x,y+h*0.5-12.,w,20.,fg,false);
        }
        c.text_line(&format!("{} monitör · Kaydırarak gezinebilir, fare tekerleğiyle yakınlaştırabilirsin.",
            rects.len()),69.,561.,540.,12.,muted,false);
        c.rect(DISPLAY_EDITOR_IDENTIFY.0,DISPLAY_EDITOR_IDENTIFY.1,
            DISPLAY_EDITOR_IDENTIFY.2,DISPLAY_EDITOR_IDENTIFY.3,8.,neutral);
        c.centered_text_line("Tanımla",DISPLAY_EDITOR_IDENTIFY.0,
            DISPLAY_EDITOR_IDENTIFY.1+12.,DISPLAY_EDITOR_IDENTIFY.2,15.,fg,true);
        for (rect,caption) in [(DISPLAY_EDITOR_MINUS,"−"),(DISPLAY_EDITOR_PLUS,"+"),
            (DISPLAY_EDITOR_FIT,"Sığdır")] {
            c.rect(rect.0,rect.1,rect.2,rect.3,8.,neutral);
            c.centered_text_line(caption,rect.0,rect.1+10.,rect.2,18.,fg,true);
        }
        c.text_line(&format!("{}%",(self.settings_nav.screen_layout_zoom.max(0.5)*100.).round() as u32),
            824.,597.,70.,14.,fg,true);
        if self.display_layout_changed() {
            let multiple=self.display_layout_change_count()>1;
            c.text_line(if multiple {
                "Birden çok ekran değişiyor; Windows ekran düzenleyicisi açılır."
            } else {"Düzen değişti — Uygula ile onaylayın."},69.,650.,486.,15.,fg,false);
            c.rect(DISPLAY_EDITOR_RESET.0,DISPLAY_EDITOR_RESET.1,DISPLAY_EDITOR_RESET.2,
                DISPLAY_EDITOR_RESET.3,9.,neutral);
            c.centered_text_line("Sıfırla",DISPLAY_EDITOR_RESET.0,DISPLAY_EDITOR_RESET.1+12.,
                DISPLAY_EDITOR_RESET.2,16.,fg,true);
            c.rect(DISPLAY_EDITOR_APPLY.0,DISPLAY_EDITOR_APPLY.1,DISPLAY_EDITOR_APPLY.2,
                DISPLAY_EDITOR_APPLY.3,9.,accent);
            c.centered_text_line(if multiple{"Windows'ta aç"}else{"Uygula"},
                DISPLAY_EDITOR_APPLY.0,DISPLAY_EDITOR_APPLY.1+12.,
                DISPLAY_EDITOR_APPLY.2,16.,0xffffffff,true);
        } else {
            c.text_line("Ekranı tutup sürükle · Boş alanı tutup kaydır",69.,649.,700.,15.,muted,false);
        }
    }

    pub(super) unsafe fn render_display_editor_preview(&mut self,folder:&std::path::Path) {
        // Visual test mode: never calls the Windows display change APIs.
        let previous_dir=self.render_dir.clone();
        let previous_page=self.page;
        let previous_expanded=self.settings_nav.screen_layout_expanded;
        self.render_dir=Some(folder.to_path_buf());
        self.page=0;
        self.settings_nav.screen_layout_expanded=true;
        self.settings_nav.screen_layout_zoom=1.;
        self.settings_nav.screen_layout_pan=(0.,0.);
        self.draw_settings();
        self.settings_nav.screen_layout_expanded=previous_expanded;
        self.page=previous_page;
        self.render_dir=previous_dir;
    }

    fn display_layout_changed(&self)->bool {
        self.settings_nav.screen_layout.as_ref().is_some_and(|layout| {
            layout.iter().any(|d|self.surfaces.iter().any(|s| {
                s.monitor.id==d.device_name
                    && (s.monitor.rect.left!=d.x || s.monitor.rect.top!=d.y)
            }))
        })
    }

    fn display_layout_change_count(&self)->usize {
        self.settings_nav.screen_layout.as_ref().map_or(0,|layout| {
            layout.iter().filter(|entry|self.display_cache.displays.iter().any(|d| {
                d.device_name.eq_ignore_ascii_case(&entry.device_name)
                    && (d.x!=entry.x || d.y!=entry.y)
            })).count()
        })
    }

    unsafe fn apply_staged_display_layout(&mut self) {
        let Some(layout)=self.settings_nav.screen_layout.as_ref() else{return;};
        let changes=layout.iter().filter_map(|entry|{
            let monitor=self.display_cache.displays.iter()
                .find(|d|d.device_name.eq_ignore_ascii_case(&entry.device_name))?;
            if monitor.x==entry.x && monitor.y==entry.y {return None;}
            Some(display_settings::DisplayChange {
                device_name:monitor.device_name.clone(),
                mode:display_settings::Mode {
                    width:monitor.width,height:monitor.height,
                    hz:monitor.hz,orientation:monitor.orientation
                },
                x:entry.x,y:entry.y,
            })
        }).collect::<Vec<_>>();
        if changes.is_empty(){
            self.settings_nav.screen_layout=None;
            self.draw_settings();
            return;
        }
        if changes.len()>1 {
            // GDI ChangeDisplaySettingsEx applies each monitor dynamically.
            // Multiple dependent positions cannot be previewed atomically
            // with this backend, so never risk leaving displays disconnected.
            self.display_status="Birden fazla ekranı aynı anda taşımak Windows'un gelişmiş ekran düzenleyicisini gerektiriyor.".into();
            self.launch("ms-settings:display");
            self.draw_settings();
            return;
        }
        let result=display_settings::apply(&changes,
            std::time::Duration::from_secs(DISPLAY_CONFIRM_TIMEOUT_SECS));
        if result.is_ok(){self.settings_nav.screen_layout=None;}
        self.start_display_change(result);
    }

    unsafe fn begin_display_drag(&mut self, row: &AdwaitaRow,x:f32,y:f32,scroll:f32) {
        if self.display_pending.is_some() {return;}
        let adjusted_y=row.y-scroll;
        if within(x,y,(row.x+row.w-54.,adjusted_y+9.,39.,37.)) {
            self.show_display_editor();
            return;
        }
        if self.display_layout_changed() {
            let button_y=adjusted_y+row.h-60.;
            if within(x,y,(row.x+row.w-214.,button_y,197.,43.)) {
                self.apply_staged_display_layout();
                return;
            }
            if within(x,y,(row.x+15.,button_y,143.,43.)) {
                self.settings_nav.screen_layout=None;
                self.draw_settings();
                return;
            }
        }
        if let Some((index,_))=self.display_layout_boxes(row,adjusted_y).into_iter()
            .find(|(_,bounds)|within(x,y,*bounds)) {
            self.start_display_monitor_drag(index,x,y,self.display_layout_scale(row));
        }
    }

    pub unsafe fn move_display_drag(&mut self,x:f32,y:f32) -> bool {
        if let Some((start_x,start_y,origin_x,origin_y))=self.settings_nav.screen_layout_pan_drag {
            let new_pan=((origin_x+x-start_x).clamp(-4000.,4000.),
                         (origin_y+y-start_y).clamp(-4000.,4000.));
            if new_pan!=self.settings_nav.screen_layout_pan {
                self.settings_nav.screen_layout_pan=new_pan;
                self.draw_settings();
            }
            return true;
        }
        let Some(drag)=self.settings_nav.screen_drag else{return false;};
        let factor=drag.scale.max(0.0001);
        let px=(drag.start_position.0 as f32+(x-drag.start_cursor.0)/factor).round() as i32;
        let py=(drag.start_position.1 as f32+(y-drag.start_cursor.1)/factor).round() as i32;
        let raw=display_layout::Position{x:px.clamp(-30000,30000),y:py.clamp(-30000,30000)};
        let next=display_layout::snap_position(&self.display_layout_rects(),drag.index,raw)
            .unwrap_or(display_layout::Position{x:drag.start_position.0,y:drag.start_position.1});
        let next=(next.x,next.y);
        if next!=drag.proposed_position {
            if let Some(state)=&mut self.settings_nav.screen_drag {state.proposed_position=next;}
            self.draw_settings();
        }
        true
    }

    pub unsafe fn end_display_drag(&mut self,x:f32,y:f32) -> bool {
        if self.settings_nav.screen_layout_pan_drag.take().is_some() {
            if GetCapture()==self.settings{ReleaseCapture();}
            return true;
        }
        if self.settings_nav.screen_drag.is_some(){self.move_display_drag(x,y);}
        let Some(drag)=self.settings_nav.screen_drag.take() else {return false;};
        if GetCapture()==self.settings {ReleaseCapture();}
        let proposed=display_layout::Position{x:drag.proposed_position.0,y:drag.proposed_position.1};
        if let Some(positions)=display_layout::arrange(&self.display_layout_rects(),drag.index,proposed) {
            self.settings_nav.screen_layout=Some(self.surfaces.iter().zip(positions)
                .map(|(s,p)|DisplayPlacement{device_name:s.monitor.id.clone(),x:p.x,y:p.y})
                .collect());
        }
        if !self.display_layout_changed(){self.settings_nav.screen_layout=None;}
        self.draw_settings();
        true
    }

    pub unsafe fn cancel_display_drag(&mut self) {
        let was_dragging=self.settings_nav.screen_drag.take().is_some();
        let was_panning=self.settings_nav.screen_layout_pan_drag.take().is_some();
        let cleared=was_dragging||was_panning;
        if cleared {self.draw_settings();}
    }

    fn adwaita_rows(&self) -> Vec<AdwaitaRow> {
        let mut b=AdwaitaBuilder::new();
        match self.page {
            APPEARANCE => {
                b.y = if self.config.settings_wallpaper_custom.is_some() { 835. } else { 696. };
                b.more(self.settings_nav.expanded_pages[self.page]);
                b.heading("Diğer görünüm ayarları");
                b.link("Özel vurgu rengi…", "Paletten farklı bir renk seç.", 660., 336.);
                b.select("Sistem temasını kullan", "Açık/Koyu modunu Windows belirlesin.",
                    self.config.settings_theme == WindowTheme::System,
                    theme_button(0).0 + 50., 175.);
                b.toggle("Windows temasını izle","Üst çubuk, Dock ve vurgu renklerini Windows'tan al.",self.config.follow_windows,243.);
                b.toggle("Ayarlar penceresinde buzlu cam","Pencere arkasına saydam bulanıklık uygula.",self.config.settings_frosted,400.);
                b.toggle("Animasyonlar","Geçiş ve müzik görsellerini hareketlendir.",self.config.animations,453.);
            },
            QUICK => {
                b.heading("Hızlı ayarlar");
                b.preview("Masaüstü önizlemesi", "Seçtiğin görünüm anında burada değişir.",AdwaitaPreview::Desktop);
                b.toggle("Dock sürekli açık","Alt Dock'u masaüstünde görünür tut.",self.config.dock_always_visible,270.);
                b.toggle("Win tuşuyla Umay Başlat'ı aç","Windows tuşunu Umay Başlat'a bağla.",self.config.win_start,323.);
                b.slider("Dock simge boyutu","Sabit ve açık uygulamaların simge ölçüsü",10,self.config.icon_size,24.,64.," px");
                b.more(self.settings_nav.expanded_pages[self.page]);
                b.heading("Diğer sayfalara geç");
                b.page("Görünüm","Tema ve renkler",APPEARANCE);
                b.page("Alt Dock","Simge boyutu ve düzen",DOCK);
                b.page("Başlat","Win tuşu ve arama",5);
                b.page("Üst Çubuk","Notch ve saat",TOP);
                b.heading("Ekranlar");
                for (i,s) in self.surfaces.iter().take(4).enumerate() {
                    b.push(format!("Ekran {}{}",i+1,if s.monitor.primary{" · Ana"}else{""}),
                        "Ekrana özel Umay ayarlarını aç",AdwaitaKind::Link,AdwaitaAction::Monitor(i),57.);
                }
            },
            DOCK => {
                b.heading("Alt Dock");
                b.preview("Dock önizlemesi", "Simge boyutu ve görünüm burada gösterilir.",AdwaitaPreview::Dock);
                b.toggle("Dock sürekli açık","Uygulamalar üzerinde bile Dock'u görüntüle.",self.config.dock_always_visible,188.);
                b.toggle("Açık pencere önizlemeleri","Simgelerin üzerinde bekleyince pencereyi göster.",self.config.dock_preview,240.);
                b.slider("Simge boyutu","Dock simgelerinin ekrandaki büyüklüğü",10,self.config.icon_size,24.,64.," px");
                b.heading("Dock stili");
                b.style_choices(true,self.config.dock_glass,self.config.dock_frosted);
                b.more(self.settings_nav.expanded_pages[self.page]);
                b.heading("Davranış ve ince ayarlar");
                b.toggle("Windows görev çubuğunu gizle","Umay etkin olduğunda Windows görev çubuğunu gizle.",self.config.hide_taskbar,292.);
                b.toggle("Büyütülmüş pencerede Dock'u genişlet","Dock arka planı ekranın iki kenarına kadar uzanır.",self.config.dock_fill_maximized,539.);
                b.link("Dock rengi","Özel bir arka plan rengi seç",715.,354.);
                b.slider("Dock saydamlığı","Arka plan geçirgenliği",2,self.config.dock_transparency as f32,0.,100.,"%");
                b.slider("Köşe yuvarlaklığı","Dock köşelerinin yuvarlak görünümü",DOCK_ROUNDNESS_SLIDER,self.config.dock_roundness as f32,0.,100.,"%");
                b.heading("İleri ayarlar");
                b.page("Dock ölçüleri","Simge aralığı, boşluklar ve açılma gecikmesi",2);
                b.page("Sabit uygulamalar","Dock üzerindeki kısayolları düzenle",3);
                b.page("Gelişmiş Dock","Kenarlık, alt kenar ve tetikleme alanı",4);
            },
            TOP => {
                b.heading("Üst Çubuk");
                b.preview("Üst Çubuk önizlemesi", "Bar ve Notch ayarlarını anında gör.",AdwaitaPreview::Top);
                b.toggle("Üst çubuk sürekli açık","Normal pencerelerin üzerinde görünür tut.",self.config.top_always_visible,188.);
                b.slider("Üst çubuk yüksekliği","Barın kapladığı alan",15,self.config.bar_height,24.,48.," px");
                b.heading("Çubuk stili");
                b.style_choices(false,self.config.top_glass,self.config.top_frosted);
                b.more(self.settings_nav.expanded_pages[self.page]);
                b.link("Üst çubuk rengi","Özel renk seç",715.,251.);
                b.slider("Üst çubuk saydamlığı","Üst Çubuk ve Notch arka planı",1,self.config.transparency as f32,0.,100.,"%");
                b.slider("Saat ve medya boyutu","Kapalı Notch gösterim ölçeği",13,self.config.compact_scale*100.,70.,150.,"%");
                b.slider("Açık Notch boyutu","Notch büyüdüğünde görünüm ölçeği",14,self.config.expanded_scale*100.,70.,150.,"%");
                b.link("Hava durumu şehri","Şehir seçmek için aç",500.,510.);
                b.heading("Üst çubuk bölümleri");
                b.page("Saat ve tarih","Gösterilen tarih, saat ve medya bilgileri",CLOCK);
                b.page("Müzik","Albüm rengi ve görsel müzik göstergesi",1);
                b.page("Bileşenler","Windows bileşenlerini üst çubuğa taşı",taskbar_widgets::PAGE);
            },
            0 => {
                b.heading("Ekranları düzenle");
                if self.display_pending.is_none() && !self.display_status.is_empty() {
                    b.help(&self.display_status);
                }
                b.screen_layout();
                b.push("Ekranları tanımla","Her monitörde ekran numarasını göster.",
                    AdwaitaKind::Link,AdwaitaAction::DisplayIdentify,49.);
                if self.surfaces.is_empty(){b.help("Bağlı ekran bulunamadı.");}
                for (i,s) in self.surfaces.iter().take(4).enumerate(){
                    b.push(format!("Ekran {}{}",i+1,if s.monitor.primary{" · Ana"}else{""}),
                        self.display_cache.displays.iter().find(|d|d.device_name.eq_ignore_ascii_case(&s.monitor.id))
                            .map_or_else(||"Bu monitörü seç".to_owned(),|d|d.friendly_name.clone()),
                        AdwaitaKind::Select(self.selected==i),AdwaitaAction::Monitor(i),58.);
                }
                b.heading("En sık kullanılan ekran ayarları");
                let current=self.selected_windows_display();
                let resolution=current.map(|d|format!("{} × {}",d.width,d.height)).unwrap_or_else(||"—".into());
                let rate=current.map(|d|format!("{} Hz",d.hz)).unwrap_or_else(||"—".into());
                let orientation=current.map(|d|match d.orientation {1=>"Dikey",2=>"Ters yatay",3=>"Ters dikey",_=>"Yatay"}).unwrap_or("—");
                for (kind,label,desc) in [
                    (DisplayChoice::Resolution,format!("Ekran çözünürlüğü   ·   {resolution}"),"Desteklenen çözünürlüğü Umay içinde seç."),
                    (DisplayChoice::Refresh,format!("Yenileme hızı   ·   {rate}"),"Seçili monitörün desteklediği Hz değerleri."),
                    (DisplayChoice::Orientation,format!("Ekran yönü   ·   {orientation}"),"Ekranı yatay veya dikey çevir."),
                ] {
                    let choices=self.screen_options(kind);
                    b.screen_choice(label,desc,kind,&choices,self.settings_nav.screen_choice==Some(kind));
                }
                let current_scale=self.surfaces.get(self.selected)
                    .map(|s|format!("{}%",(s.monitor.scale*100.).round() as u32)).unwrap_or_else(||"—".into());
                b.push(format!("Ölçek   ·   {current_scale}"),
                    "Metin ve uygulama ölçeği; Windows'un desteklediği değerleri göster.",
                    AdwaitaKind::Link,AdwaitaAction::OpenWindowsDisplay("ms-settings:display"),49.);
                b.heading("Birden çok ekran");
                b.push("Ekranları genişlet veya çoğalt","Bağlantı modu için Windows görüntü yönetimini aç.",
                    AdwaitaKind::Link,AdwaitaAction::OpenWindowsDisplay("ms-settings:display"),49.);
                if current.is_some_and(|d|!d.primary) {
                    b.push("Bunu ana ekran yap","Başlat ve ana masaüstünü seçili ekrana taşı.",
                        AdwaitaKind::Link,AdwaitaAction::DisplayPrimary,49.);
                }
                b.push("Başka ekran algıla","Yeni bağlanan monitörü Windows ile algıla.",
                    AdwaitaKind::Link,AdwaitaAction::OpenWindowsDisplay("ms-settings:display"),49.);
                b.heading("Diğer ekran ayarları");
                b.push("Gece ışığı", "Ekranın sıcak renk ve gece ışığı ayarları.",
                    AdwaitaKind::Link,AdwaitaAction::OpenWindowsDisplay("ms-settings:nightlight"),49.);
                b.push("HDR ve renk profili", "Ekranın desteklediği renk ve HDR seçenekleri.",
                    AdwaitaKind::Link,AdwaitaAction::OpenWindowsDisplay("ms-settings:display"),49.);
                b.push("Gelişmiş ekran bilgileri", "Monitörün özelliklerini ve görüntü modlarını incele.",
                    AdwaitaKind::Link,AdwaitaAction::OpenWindowsDisplay("ms-settings:display-advanced"),49.);
                b.more(self.settings_nav.expanded_pages[self.page]);
                b.heading("Seçili ekranda Umay Dock");
                if self.surfaces.get(self.selected).is_some() {
                    let raw=self.stored_prefs(self.selected);
                    let enabled=raw.enabled&&(raw.top||raw.dock);
                    b.toggle("Bu ekranda Umay Dock'u kullan","Bu ekranda yüzeyleri etkinleştir.",enabled,248.);
                    if enabled {
                        b.toggle("Üst Çubuk","Üst taraftaki paneli göster.",raw.top,310.);
                        b.toggle("Notch","Orta müzik ve hava durumu alanını göster.",raw.notch,363.);
                        b.toggle("Dock","Alt uygulama alanını göster.",raw.dock,416.);
                    }
                }
            },
            2 => {
                b.heading("Dock ölçüleri");
                b.preview("Boyut karşılaştırması", "Simgeler ve boşluklar ölçülere göre değişir.",AdwaitaPreview::Sizes);
                for (i,(id,_,label,value,min,max,unit)) in size_rows(&self.config).into_iter().enumerate(){
                    if i==2 { b.more(self.settings_nav.expanded_pages[self.page]); }
                    b.slider(label,"Boyutu kaydırarak ayarla.",id,value,min,max,unit);
                }
                b.help("Dock genişliği, uygulama simgelerine ve kenar boşluklarına göre otomatik hesaplanır.");
            },
            3 => {
                b.heading("Sabit uygulamalar");
                b.link("Uygulama veya kısayol ekle","Bilgisayarından bir uygulama seç.",480.,128.);
                let count=self.pins.iter().filter(|p|!p.transient).count();
                b.link("Windows görev çubuğundan içe aktar",format!("{} sabit uygulama",count),500.,569.);
                for (i,pin) in self.pins.iter().filter(|p|!p.transient).enumerate() {
                    if i==5 { b.more(self.settings_nav.expanded_pages[self.page]); }
                    b.push(pin.name.clone(),"Sol ok: yukarı taşı · Çarpı: kaldır",AdwaitaKind::PinControls,AdwaitaAction::PinControls(i),49.);
                }
            },
            4 => {
                b.heading("Dock kenarlığı");
                b.preview("Dock yerleşimi", "Kenarlığı ve konumu görerek değiştir.",AdwaitaPreview::Sizes);
                b.toggle_at("Kenarlık etkin","Dock çevresinde bir çizgi göster.",self.config.dock_border,710.,127.);
                b.link("Kenarlık rengini seç","Renk seçiciyi aç",500.,176.);
                b.slider("Kenarlık kalınlığı","Çizginin kalınlığı",20,self.config.dock_border_width,0.5,8.," px");
                b.heading("Konum");
                b.slider("Alt kenara uzaklık","Dock ile ekranın alt kenarı arasındaki mesafe",21,self.config.dock_bottom_offset,0.,96.," px");
                b.more(self.settings_nav.expanded_pages[self.page]);
                b.heading("Fareyle açılma alanı");
                b.slider("Genişlik","Fareyi aşağı getirdiğinde tetiklenecek alan",22,self.config.dock_trigger_width,120.,1600.," px");
                b.slider("Yükseklik","Açılma bölgesinin ekran kenarındaki kalınlığı",23,self.config.dock_trigger_height,1.,32.," px");
            },
            5 => {
                b.heading("Başlat menüsü");
                b.preview("Başlat önizlemesi", "Arama ve kısayolların yerleşimini gösterir.",AdwaitaPreview::Start);
                b.toggle("Win tuşuyla Umay Başlat'ı aç","Windows tuşunu Umay Başlat'a bağla.",self.config.win_start,130.);
                b.toggle("Sık kullanılan uygulamalar","Son sık kullanılan uygulamaları öner.",self.config.start_frequent,283.);
                b.more(self.settings_nav.expanded_pages[self.page]);
                b.toggle("İndirilenler kısayolu","Başlat'ın alt bölümünde İndirilenler klasörü",self.config.start_downloads,181.);
                b.toggle("Belgeler kısayolu","Başlat'ın alt bölümünde Belgeler klasörü",self.config.start_documents,231.);
                b.heading("Görünümü kişiselleştir");
                b.page("Panel stilleri","Başlat, sistem tepsisi ve ses paneli",PANELS);
            },
            PANELS => {
                b.heading("Panel stilleri");
                b.preview("Panellerin görünümü", "Saydamlık ve yuvarlaklığı burada karşılaştır.",AdwaitaPreview::Panels);
                b.slider("Başlat saydamlığı","Başlat menüsünün arka planı",START_TRANSPARENCY_SLIDER,self.config.panel_transparency(self.config.start_transparency) as f32,0.,100.,"%");
                b.toggle_at("Başlat buzlu cam","Başlat menüsünü bulanıklaştır.",self.config.start_frosted,710.,START_TRANSPARENCY_Y-25.);
                b.more(self.settings_nav.expanded_pages[self.page]);
                b.slider("Sistem tepsisi saydamlığı","Bildirim ve sistem simgeleri paneli",TRAY_TRANSPARENCY_SLIDER,self.config.panel_transparency(self.config.tray_transparency) as f32,0.,100.,"%");
                b.toggle_at("Sistem tepsisi buzlu cam","Tepsi panelini bulanıklaştır.",self.config.tray_frosted,710.,TRAY_TRANSPARENCY_Y-25.);
                b.slider("Ses paneli saydamlığı","Ses ayarlarının arka planı",MIXER_TRANSPARENCY_SLIDER,self.config.panel_transparency(self.config.mixer_transparency) as f32,0.,100.,"%");
                b.toggle_at("Ses paneli buzlu cam","Ses panelini bulanıklaştır.",self.config.mixer_frosted,710.,MIXER_TRANSPARENCY_Y-25.);
                b.heading("Panel ölçüleri");
                b.slider("Köşe yuvarlaklığı","Panel köşelerinin şekli",PANEL_ROUNDNESS_SLIDER,self.config.panel_roundness as f32,0.,100.,"%");
                b.slider("Tepsi simge boyutu","Tepsi simgelerinin ölçüsü",TRAY_ICON_SIZE_SLIDER,self.config.tray_icon_size,panels::TRAY_ICON_MIN,panels::TRAY_ICON_MAX," px");
                b.slider("Satır başına simge","Sistem tepsisinin sütun sayısı",TRAY_COLUMNS_SLIDER,self.config.tray_max_columns as f32,2.,12.," adet");
            },
            CLOCK => {
                b.heading("Saat ve tarih");
                b.preview("Saat önizlemesi", "Biçimi değiştirince saat de değişir.",AdwaitaPreview::Clock);
                let c=self.config.clock_options;
                b.toggle("Tarihi göster","Gün ve ayı saatin yanında göster.",c.show_date,239.);
                b.toggle("24 saat biçimi","12 saatlik biçim yerine 24 saat kullan.",c.twenty_four_hours,345.);
                b.more(self.settings_nav.expanded_pages[self.page]);
                b.toggle("Saniyeleri göster","Saatte saniyeleri de göster.",c.show_seconds,292.);
                b.toggle("Medya göstergesi","Müzik çalarken saat yanında simge göster.",c.media_indicator,398.);
            },
            1 => {
                b.heading("Medya görünümü");
                b.preview("Müzik önizlemesi", "Parlama ve göstergeleri yan yana gör.",AdwaitaPreview::Music);
                b.toggle_at("Albüm rengi ile parlama","Albüm kapağının rengini Notch'a yay.",self.config.glow,710.,145.);
                b.slider("Parlama yoğunluğu","Albüm çevresindeki ışığın belirginliği",3,self.config.glow_intensity as f32,0.,100.,"%");
                b.more(self.settings_nav.expanded_pages[self.page]);
                b.heading("Müzik göstergesi");
                b.select("Klasik","Standart oynatma animasyonu",self.config.music_indicator==dancer::Indicator::Classic,430.,GIF_CHOICES_Y+10.);
                b.select("Hazır GIF","Umay'ın animasyonlu göstergesi",self.config.music_indicator==dancer::Indicator::Dance,510.,GIF_CHOICES_Y+10.);
                if dancer::Dancer::custom_path().is_file() {
                    b.select("Özel GIF","Daha önce yüklediğin hareketli gösterge",self.config.music_indicator==dancer::Indicator::Custom,610.,GIF_CHOICES_Y+10.);
                }
                b.link("GIF seç veya değiştir","Bilgisayarından hareketli GIF dosyası",700.,GIF_CHOICES_Y+10.);
                b.heading("Medya kaynakları");
                for (i,service) in self.config.media_priority.iter().enumerate() {
                    b.select(format!("{}. {}",i+1,service.label()),"Üste almak için seç.",false,260.+i as f32*170.,365.);
                }
            },
            taskbar_widgets::PAGE => {
                b.heading("Üst çubuk bileşenleri");
                b.link("Listeyi yenile","Bileşenleri yeniden tara.",345.,127.);
                if !self.config.taskbar_widgets.is_empty(){b.link("Tüm seçimleri kaldır",format!("{} bileşen bağlı",self.widgets.active_count()),635.,175.);}
                for (i,widget) in self.widgets.candidates.iter().enumerate(){
                    if i==5 { b.more(self.settings_nav.expanded_pages[self.page]); }
                    b.push(widget.name.clone(),"Üst çubukta göster",AdwaitaKind::Select(self.widgets.is_attached(widget.hwnd)),AdwaitaAction::Widget(i),56.);
                }
                if self.widgets.candidates.is_empty(){b.help("Uyumlu canlı bileşen bulunamadı.");}
                b.help(self.widgets.status);
            },
            6 => {
                b.heading("Güncellemeler");
                b.toggle("Otomatik güncelle","Yeni sürümleri arka planda denetle.",self.config.auto_update,128.);
                b.help(self.updater.status());
                if self.updater.is_installed(){b.link(self.updater.button(),"Güncelleme işlemlerini yönet.",350.,235.);}
                b.heading("Windows lisansı");
                b.push("Windows etkinleştirme",
                    "Mevcut dijital lisansı kullan, hesabını bağla veya ürün anahtarı gir.",
                    AdwaitaKind::Link, AdwaitaAction::OpenWindowsActivation, 49.);
                b.heading("Windows entegrasyonu");
                b.toggle("Windows ile başlat","Oturum açarken Umay Dock başlasın.",self.config.autostart,301.);
                b.toggle("Hızlı Komut Paleti","Alt+Space kısayoluyla aç.",self.config.command_palette_enabled,362.);
                b.more(self.settings_nav.expanded_pages[self.page]);
                b.toggle("WinSS ekran görüntüsü","Ekran görüntüsü alma özelliğini aç.",self.config.winss_enabled,416.);
                b.link("Ekran görüntüsü ayarları","WinSS ayrıntılı ayarlarını aç.",370.,485.);
                b.heading("Bakım");
                b.help(format!("Umay Dock {}",env!("CARGO_PKG_VERSION")));
                b.link("Ayarları varsayılana döndür","Kayıtlı ayarları sıfırlar. Onay istenir.",360.,630.);
            },
            _=>{}
        }
        b.finish()
    }

    pub unsafe fn settings_adwaita_wheel(&mut self, delta: i16) -> bool {
        if self.display_pending.is_some(){return true;}
        if self.settings_nav.screen_layout_expanded {
            if self.settings_nav.screen_drag.is_some()
                || self.settings_nav.screen_layout_pan_drag.is_some() {return true;}
            let old=self.settings_nav.screen_layout_zoom.max(0.5);
            let next=(old*1.16f32.powf(delta as f32/120.)).clamp(0.5,4.);
            if (old-next).abs()>0.0001 {
                // Keep the area beneath the pointer fixed during zooming.
                let center=(DISPLAY_EDITOR_CANVAS.0+DISPLAY_EDITOR_CANVAS.2*0.5,
                    DISPLAY_EDITOR_CANVAS.1+DISPLAY_EDITOR_CANVAS.3*0.5);
                let mut point=POINT::default();
                let anchor=if GetCursorPos(&mut point)!=0 && ScreenToClient(self.settings,&mut point)!=0 {
                    let local=(point.x as f32/self.settings_scale,point.y as f32/self.settings_scale);
                    if within(local.0,local.1,DISPLAY_EDITOR_CANVAS){local}else{center}
                } else {center};
                let k=next/old;
                let pan=self.settings_nav.screen_layout_pan;
                self.settings_nav.screen_layout_pan=(
                    ((anchor.0-center.0)-(anchor.0-center.0-pan.0)*k).clamp(-4000.,4000.),
                    ((anchor.1-center.1)-(anchor.1-center.1-pan.1)*k).clamp(-4000.,4000.)
                );
                self.settings_nav.screen_layout_zoom=next;
                self.draw_settings();
            }
            return true;
        }
        if !self.settings_nav.query.is_empty() {
            return self.settings_search_scroll(delta < 0);
        }
        let rows = self.adwaita_rows();
        let max = adwaita_scroll_limit(&rows);
        let prev = self.settings_nav.scroll.clamp(0.,max);
        // Respect precision-wheel deltas: touchpads may deliver smaller
        // increments than one 120-unit wheel notch.
        let next = (prev - delta as f32 * (65. / 120.)).clamp(0.,max);
        if next == prev { return true; }
        self.settings_nav.scroll = next;
        self.settings_nav.hovered = None;
        self.settings_nav.info_label = None;
        if !self.settings_nav.scroll_redraw_pending {
            self.settings_nav.scroll_redraw_pending = true;
            if PostMessageW(self.settings, SETTINGS_SCROLL_RENDER, 0, 0) == 0 {
                self.settings_nav.scroll_redraw_pending = false;
                self.draw_settings();
            }
        }
        true
    }

    pub unsafe fn settings_adwaita_flush_scroll(&mut self) {
        self.settings_nav.scroll_redraw_pending = false;
        if self.settings_open {
            self.draw_settings();
        }
    }

    pub unsafe fn settings_click(&mut self, x: f32, y: f32) {
        if self.display_pending.is_some() {
            if within(x,y,DISPLAY_CONFIRM_KEEP) {self.confirm_display_change(true);}
            else if within(x,y,DISPLAY_CONFIRM_REVERT) {self.confirm_display_change(false);}
            // Modal: background rows, close and navigation cannot dismiss it.
            return;
        }
        if self.settings_nav.screen_layout_expanded {
            self.display_editor_click(x,y);
            return;
        }
        if x >= ADWAITA_W - 52. && y < 56. {
            self.hide_settings();
            return;
        }
        if within(x,y,SEARCH) {
            if x > SEARCH.0+SEARCH.2-24. && !self.settings_nav.query.is_empty() {
                self.settings_nav.query.clear();
                self.settings_nav.edit = search_edit::Edit::default();
            } else if let Some(canvas) = self.settings_frame.borrow().as_ref() {
                self.settings_nav.edit.click(canvas,&self.settings_nav.query,SEARCH_TEXT_X,173.,x);
            }
            self.settings_nav.focused=true;
            SetFocus(self.settings);
            self.draw_settings();
            return;
        }
        if within(x,y,(215.,8.,32.,45.)) {
            self.settings_jump(QUICK,None);
            return;
        }
        if (16. ..ADWAITA_RAIL-12.).contains(&x) {
            if within(x,y,(11.,ADWAITA_MORE_Y,ADWAITA_RAIL-22.,36.)) {
                self.settings_nav.sidebar_expanded = !self.settings_nav.sidebar_expanded;
                self.settings_nav.hovered = None;
                self.draw_settings();
                return;
            }
            for (i,&(page,_,_)) in ADWAITA_NAV.iter().enumerate() {
                if (self.settings_nav.sidebar_expanded || i < ADWAITA_MAIN_COUNT)
                    && within(x,y,(14.,gnome_nav_y(i),ADWAITA_RAIL-28.,34.)) {
                    self.settings_jump(page,None);
                    return;
                }
            }
        }
        if !self.settings_nav.query.is_empty() {
            if (ADWAITA_LEFT..ADWAITA_RIGHT).contains(&x) && y>=ADWAITA_CONTENT_TOP && y<ADWAITA_CONTENT_BOTTOM {
                let results=search(&self.settings_nav.query);
                let top = self.settings_nav.row.saturating_sub(SEARCH_ROWS-1);
                let index=top+((y-ADWAITA_CONTENT_TOP)/58.) as usize;
                if index < results.len() && index < top+SEARCH_ROWS && (y-ADWAITA_CONTENT_TOP)%58.<54. {
                    self.open_setting_result(index);
                }
            }
            return;
        }
        if y<62. && x>=ADWAITA_RAIL {
            let mut cursor = POINT::default();
            if GetCursorPos(&mut cursor)!=0 {
                let point = u32::from(cursor.x as u16)|(u32::from(cursor.y as u16)<<16);
                PostMessageW(self.settings,WM_NCLBUTTONDOWN,HTCAPTION as usize,point as LPARAM);
            }
            return;
        }
        if x<ADWAITA_LEFT || x>ADWAITA_RIGHT || y<ADWAITA_CONTENT_TOP || y>=ADWAITA_CONTENT_BOTTOM {return;}
        let rows=self.adwaita_rows();
        let scroll=self.settings_nav.scroll.clamp(0.,adwaita_scroll_limit(&rows));
        if let Some(label)=self.settings_nav.info_label.as_deref() {
            if let Some(info_row)=rows.iter().find(|row|row.label==label) {
                if within(x,y,adwaita_info_rect(info_row,scroll)) {
                    self.settings_nav.info_label=None;
                    self.draw_settings();
                    return;
                }
            }
        }
        if self.page == APPEARANCE && self.gnome_appearance_click(x, y) { return; }
        if let Some(row)=rows.iter().rev().find(|row|{
            let hit = match row.kind {
                AdwaitaKind::Slider{..} => {
                    if within(x,y,(row.x+row.w-124.,row.y-scroll+4.,35.,28.)) {
                        (row.x,row.y-scroll,row.w,row.h)
                    } else {
                        (ADWAITA_SLIDER_X-8.,row.y-scroll+38.,ADWAITA_SLIDER_W+16.,31.)
                    }
                },
                _ => (row.x,row.y-scroll,row.w,row.h),
            };
            within(x,y,hit) && !matches!(row.kind,AdwaitaKind::Heading|AdwaitaKind::Help|AdwaitaKind::Preview(_))
        }) {
            if !row.detail.is_empty() && !matches!(row.kind,AdwaitaKind::Disclosure(_)|AdwaitaKind::PinControls|AdwaitaKind::ScreenLayout)
                && within(x,y,(row.x+row.w-124.,row.y-scroll+4.,35.,row.h-8.)) {
                if self.settings_nav.info_label.as_deref() == Some(&row.label) {
                    self.settings_nav.info_label = None;
                } else {
                    self.settings_nav.info_label = Some(row.label.clone());
                }
                self.draw_settings();
                return;
            }
            self.settings_nav.info_label = None;
            match row.action {
                AdwaitaAction::None => {},
                AdwaitaAction::OpenWindowsActivation => {
                    // Credentials and product keys stay entirely inside Windows Settings.
                    self.launch("ms-settings:activation");
                },
                AdwaitaAction::OpenWindowsDisplay(uri) => self.launch(uri),
                AdwaitaAction::DisplayLayout => self.begin_display_drag(row,x,y,scroll),
                AdwaitaAction::DisplayChoices(kind) => {
                    self.settings_nav.screen_choice=if self.settings_nav.screen_choice==Some(kind){None}else{Some(kind)};
                    self.draw_settings();
                },
                AdwaitaAction::DisplayPick(kind,index)=>self.apply_display_pick(kind,index),
                AdwaitaAction::DisplayPrimary=>{
                    if let Some(device)=self.selected_windows_display().map(|d|d.device_name.clone()) {
                        self.start_display_change(display_settings::set_primary(&device,std::time::Duration::from_secs(DISPLAY_CONFIRM_TIMEOUT_SECS)));
                    }
                },
                AdwaitaAction::DisplayIdentify=>self.show_display_identifiers(),
                AdwaitaAction::Expand => {
                    let page=self.page;
                    self.settings_nav.expanded_pages[page]=!self.settings_nav.expanded_pages[page];
                    self.settings_nav.scroll=self.settings_nav.scroll.min(adwaita_scroll_limit(&self.adwaita_rows()));
                    self.settings_nav.hovered=None;
                    self.draw_settings();
                },
                AdwaitaAction::StyleChoices(dock) => {
                    let part=((row.w-36.)/3.).max(1.);
                    let choice=((x-row.x-9.)/part).floor().clamp(0.,2.) as u8;
                    let glass=choice!=0;
                    let frosted=choice==2;
                    if dock {
                        self.config.dock_glass=glass;
                        self.config.dock_frosted=frosted;
                    } else {
                        self.config.top_glass=glass;
                        self.config.top_frosted=frosted;
                    }
                    self.changed();
                },
                AdwaitaAction::Page(page) => self.settings_jump(page,None),
                AdwaitaAction::Monitor(index) => {
                    self.selected=index;
                    self.settings_nav.screen_choice=None;
                    self.refresh_display_modes();
                    self.draw_settings();
                },
                AdwaitaAction::Slider(id) => {
                    self.slider=id;
                    SetCapture(self.settings);
                    self.slide(x);
                },
                AdwaitaAction::Legacy(old_x,old_y) => {
                    let scroll=self.settings_nav.scroll;
                    let page_before=self.page;
                    self.settings_click_legacy(old_x,old_y);
                    if self.page==page_before {
                        self.settings_nav.scroll=scroll.min(adwaita_scroll_limit(&self.adwaita_rows()));
                    }
                    self.draw_settings();
                },
                AdwaitaAction::PinControls(index) => {
                    let remove = within(x,y,(row.x+row.w-60.,row.y-scroll+7.,42.,35.));
                    let upward = within(x,y,(row.x+row.w-111.,row.y-scroll+7.,42.,35.));
                    if remove || upward {
                        let target=self.pins.iter().filter(|p|!p.transient).nth(index).map(|p|p.target.clone());
                        if let Some(target)=target {
                            if let Some(n)=self.config.pins.iter().position(|p|p==&target) {
                                if remove {self.config.pins.remove(n);} else if n>0 {self.config.pins.swap(n,n-1);}
                                self.reload_pins();
                                self.changed();
                            }
                        }
                    }
                },
                AdwaitaAction::Widget(index) => {
                    self.widgets.offset=0;
                    self.choose_taskbar_widget(index);
                    self.draw_settings();
                },
            }
        }
        else if self.settings_nav.info_label.take().is_some() {
            self.draw_settings();
        }
    }

    unsafe fn paint_adwaita_backdrop(&self, c: &Canvas, is_light: bool) {
        let bg=if is_light {0xfff8f8fb}else{0xff171a22};
        let rail=if is_light {0xffe9e9eb}else{0xff2b2c32};
        let radius=17.;
        c.rect(0.,0.,ADWAITA_W,ADWAITA_H,radius,
            theme::alpha(bg,if self.config.settings_frosted{237}else{255}));
        let outline=rounded(0.,0.,ADWAITA_W,ADWAITA_H,radius);
        let mut clip_state=0;
        GdipSaveGraphics(c.g,&mut clip_state);
        GdipSetClipPath(c.g,outline,CombineModeIntersect);
        if !is_light {
            // The Windows desktop wallpaper does not belong in Settings.
            // Keep a consistent settings surface irrespective of desktop image.
            c.rect(ADWAITA_RAIL,0.,ADWAITA_W-ADWAITA_RAIL,ADWAITA_H,0.,0xff141923);
            // Subtle, multi-layered blue-green glow, as in the approved design.
            for (cx,cy,diameter,color) in [
                (743.,630.,745.,0x03265593),
                (390.,515.,590.,0x03296e66),
                (890.,328.,590.,0x03284467),
            ] {
                for step in (1..=13).rev() {
                    let d=diameter*(0.35+step as f32*0.05);
                    c.circle(cx-d*0.5,cy-d*0.5,d,color);
                }
            }
        }
        c.rect(0.,0.,ADWAITA_RAIL,ADWAITA_H,0.,
            theme::alpha(rail,if self.config.settings_frosted{236}else{255}));
        GdipRestoreGraphics(c.g,clip_state);
        GdipDeletePath(outline);
    }

    pub unsafe fn draw_settings(&self) {
        let sc=self.settings_scale;
        let width=(ADWAITA_W*sc).ceil() as i32;
        let height=(ADWAITA_H*sc).ceil() as i32;
        // Keep the graphics context and backing DIB while the window is open;
        // a hover should not allocate and destroy a 960x700 bitmap every time.
        let previous = self.settings_frame.borrow_mut().take();
        let c = if let Some(previous) = previous {
            if previous.w==width && previous.h==height && previous.scale==sc {
                previous.clear();
                previous
            } else {
                Canvas::new(width,height,sc)
            }
        } else {
            Canvas::new(width,height,sc)
        }.with_press(self.control_press(self.settings));
        let ui=Ui::new(&self.config);
        let is_light=theme::bright(ui.surface);
        let card=if is_light {0xeef7f7f7}else{0xe331333b};
        let foreground=if is_light {0xff232329}else{0xfff4f2f5};
        let subdued=if is_light {0xff5c6068}else{0xffc1bfc4};
        let accent=ui.accent;
        let key=SettingsBackdropKey {
            width,height,is_light,
            frosted:self.config.settings_frosted,
        };
        {
            let mut cached=self.settings_backdrop.borrow_mut();
            if cached.as_ref().is_none_or(|entry|entry.key!=key) {
                let backdrop=Canvas::new(width,height,sc);
                self.paint_adwaita_backdrop(&backdrop,is_light);
                *cached=Some(SettingsBackdropCache{key,canvas:backdrop});
            }
            if let Some(backdrop)=cached.as_ref() {
                c.draw_canvas(&backdrop.canvas);
            }
        }
        if self.settings_nav.screen_layout_expanded {
            // The expanded editor is opaque and modal. Skip drawing every
            // underlying Settings row on each drag/pan frame to keep it fluid.
            self.paint_display_editor(&c,foreground,subdued,accent,is_light);
            if let Some(pending)=self.display_pending.as_ref() {
                self.paint_display_confirmation(&c,foreground,accent,is_light,pending.seconds_left());
            }
            if let Some(dir)=&self.render_dir {
                c.save(&dir.join(format!("settings-{}.png",self.page)));
            }
            if self.settings_open {
                self.settings_frame.replace(Some(c));
                self.paint_settings_frame(self.started.elapsed().as_millis() as u64);
            }
            return;
        }
        c.line(ADWAITA_RAIL,0.,ADWAITA_RAIL,ADWAITA_H,1.,theme::alpha(foreground,24));
        c.line(ADWAITA_RAIL,59.,ADWAITA_W,59.,1.,theme::alpha(foreground,22));
        c.centered_text_line(if self.settings_nav.query.is_empty(){PAGE_NAMES[self.page]}else{"Arama"},ADWAITA_RAIL+30.,15.,ADWAITA_W-ADWAITA_RAIL-100.,20.,foreground,true);
        c.rect(ADWAITA_W-43.,11.,28.,28.,14.,if is_light {0xffdddddf}else{0xff393b42});
        c.glyph("\u{E711}",ADWAITA_W-36.,19.,13.,foreground);
        c.glyph("\u{E721}",16.,18.,18.,foreground);
        c.text_line("Umay Dock Ayarları",52.,19.,161.,14.,foreground,true);
        c.glyph("\u{E700}",220.,19.,18.,foreground);
        c.line(0.,59.,ADWAITA_RAIL,59.,1.,theme::alpha(foreground,25));
        c.rect(SEARCH.0,SEARCH.1,SEARCH.2,SEARCH.3,11.,if is_light {0xffe5e5e8}else{0xc13a3c43});
        c.focus_outline(SEARCH.0,SEARCH.1,SEARCH.2,SEARCH.3,11.,
            if self.settings_nav.focused { accent } else { theme::alpha(foreground,68) });
        c.glyph("\u{E721}",29.,85.,16.,foreground);
        c.text_line(if self.settings_nav.query.is_empty(){"Ara..."}else{&self.settings_nav.query},54.,84.,155.,15.,if self.settings_nav.query.is_empty(){subdued}else{foreground},false);
        if self.settings_nav.focused {
            self.settings_nav.edit.paint(&c,&self.settings_nav.query,54.,84.,155.,foreground,true);
        }
        for (i,&(page,label,icon)) in ADWAITA_NAV.iter().enumerate() {
            if i >= ADWAITA_MAIN_COUNT && !self.settings_nav.sidebar_expanded { continue; }
            let y=gnome_nav_y(i);
            let selected=self.page==page;
            if selected || self.settings_nav.hovered==Some(i) {
                c.rect(11.,y,ADWAITA_RAIL-22.,34.,8.,
                    if selected {if is_light{0xffd1d3d9}else{0xff44454c}}
                    else if is_light {0xffe0e0e0}else{0xff35383f});
            }
            c.glyph(icon,27.,y+8.,16.,foreground);
            c.text_line(label,56.,y+7.,ADWAITA_RAIL-72.,15.,foreground,selected);
        }
        c.line(18.,ADWAITA_MORE_Y-6.,ADWAITA_RAIL-18.,ADWAITA_MORE_Y-6.,1.,theme::alpha(subdued,57));
        c.rect(11.,ADWAITA_MORE_Y,ADWAITA_RAIL-22.,35.,8.,
            if self.settings_nav.sidebar_expanded {theme::alpha(foreground,22)}else{theme::alpha(foreground,9)});
        c.glyph(if self.settings_nav.sidebar_expanded {"\u{E70E}"} else {"\u{E76C}"},26.,ADWAITA_MORE_Y+9.,15.,subdued);
        c.text_line(if self.settings_nav.sidebar_expanded {"Daha az göster"}else{"Tüm kategoriler"},55.,ADWAITA_MORE_Y+8.,156.,14.,foreground,false);
        let rows=self.adwaita_rows();
        if !self.settings_nav.query.is_empty() {
            let results=search(&self.settings_nav.query);
            let offset=self.settings_nav.row.saturating_sub(SEARCH_ROWS-1);
            for (i,result) in results.iter().skip(offset).take(SEARCH_ROWS).enumerate(){
                let y=ADWAITA_CONTENT_TOP+i as f32*58.;
                c.rect(ADWAITA_LEFT,y,ADWAITA_RIGHT-ADWAITA_LEFT,53.,10.,if self.settings_nav.row==offset+i {if is_light{0xffd9e6f3}else{0xff464646}}else{card});
                c.text_line(result.label,ADWAITA_LEFT+17.,y+7.,570.,14.,foreground,true);
                c.text_line(PAGE_NAMES[result.page],ADWAITA_LEFT+17.,y+30.,570.,11.,subdued,false);
                c.glyph("\u{E76C}",ADWAITA_RIGHT-27.,y+19.,16.,subdued);
            }
        } else {
            let max=adwaita_scroll_limit(&rows);
            let scroll=self.settings_nav.scroll.clamp(0.,max);
            let mut hits=self.settings_hover_targets.borrow_mut();
            hits.clear();
            for (i,row) in rows.iter().enumerate() {
                let y=row.y-scroll;
                if y+row.h>=ADWAITA_CONTENT_TOP && y<=ADWAITA_CONTENT_BOTTOM
                    && !matches!(row.kind,AdwaitaKind::Heading|AdwaitaKind::Help|AdwaitaKind::Preview(_)) {
                    hits.push((ADWAITA_NAV.len()+i,(row.x,y,row.w,row.h)));
                }
            }
            drop(hits);
            let mut state=0;
            GdipSaveGraphics(c.g,&mut state);
            GdipSetClipRect(c.g,ADWAITA_RAIL+1.,ADWAITA_CONTENT_TOP-2.,ADWAITA_W-ADWAITA_RAIL-2.,ADWAITA_CONTENT_BOTTOM-ADWAITA_CONTENT_TOP+2.,CombineModeIntersect);
            if self.page==APPEARANCE {
                self.draw_gnome_appearance(&c,card,foreground,subdued,is_light);
            }
            for (i,row) in rows.iter().enumerate() {
                let y=row.y-scroll;
                if y>ADWAITA_CONTENT_BOTTOM || y+row.h<ADWAITA_CONTENT_TOP{continue;}
                let row_card=if self.settings_nav.hovered==Some(ADWAITA_NAV.len()+i) {
                    if is_light{0xfff0f0f0}else{0xff424242}
                }else{card};
                self.draw_adwaita_row(&c,row,y,row_card,foreground,subdued,accent,is_light);
                if self.settings_nav.spotlight_label.as_ref()==Some(&row.label) {
                    c.focus_outline(row.x,y,row.w,row.h,12.,accent);
                }
            }
            if let Some(label)=self.settings_nav.info_label.as_deref() {
                if let Some(row)=rows.iter().find(|row|row.label==label) {
                    let anchor=row.y-scroll;
                    self.draw_adwaita_info(&c,row,anchor,foreground,subdued,accent,is_light);
                }
            }
            GdipRestoreGraphics(c.g,state);
            if max>0. {
                let view=ADWAITA_CONTENT_BOTTOM-ADWAITA_CONTENT_TOP;
                let height=(view*view/(max+view)).clamp(40.,view);
                let y=ADWAITA_CONTENT_TOP+(view-height)*scroll/max;
                c.rect(ADWAITA_W-8.,y,4.,height,2.,theme::alpha(subdued,105));
            }
        }
        if self.settings_nav.screen_layout_expanded {
            self.paint_display_editor(&c,foreground,subdued,accent,is_light);
        }
        if let Some(pending)=self.display_pending.as_ref() {
            self.paint_display_confirmation(&c,foreground,accent,is_light,pending.seconds_left());
        }
        if let Some(dir)=&self.render_dir { c.save(&dir.join(format!("settings-{}.png",self.page))); }
        if self.settings_open {
            self.settings_frame.replace(Some(c));
            self.paint_settings_frame(self.started.elapsed().as_millis() as u64);
        }
    }

    /// Small live diagrams let people see the result without reading a paragraph.
    /// They reuse the native Canvas, so no external assets or extra windows are needed.
    unsafe fn draw_adwaita_scene(
        &self, c: &Canvas, kind: AdwaitaPreview,
        x: f32, y: f32, w: f32, h: f32,
        fg: u32, accent: u32, light: bool,
    ) {
        let backdrop = if light { 0xffdbe4ed } else { 0xff1a212b };
        let window = if light { 0xfff8fafc } else { 0xff313b49 };
        let panel = if light { 0xffd3dde8 } else { 0xff465262 };
        let faded = if light { 0xff718497 } else { 0xff9facbd };
        c.rect(x,y,w,h,9.,backdrop);
        match kind {
            AdwaitaPreview::Desktop | AdwaitaPreview::Dock | AdwaitaPreview::Sizes => {
                let sx=x+18.; let sy=y+8.; let sw=w-36.; let sh=h-16.;
                c.rect(sx,sy,sw,sh,7.,window);
                c.rect(sx+9.,sy+10.,sw-18.,sh-32.,4.,if light {0xffe5eaf1}else{0xff26384b});
                if matches!(kind,AdwaitaPreview::Desktop) {
                    c.rect(sx+2.,sy+2.,sw-4.,8.,3.,panel);
                    c.rect(sx+sw*0.39,sy+2.,sw*0.22,11.,5.,accent);
                }
                let icon_factor=((self.config.icon_size-24.)/40.).clamp(0.,1.);
                let icon=9.+icon_factor*7.;
                let gap=if matches!(kind,AdwaitaPreview::Sizes) {
                    3.+((self.config.icon_gap-4.)/20.).clamp(0.,1.)*7.
                } else {5.+icon_factor*2.};
                let dock_w=5.*icon+6.*gap;
                let dock_x=sx+(sw-dock_w)*0.5;
                let dock_y=sy+sh-icon-10.-if matches!(kind,AdwaitaPreview::Sizes){
                    ((self.config.dock_height-56.)/74.).clamp(0.,1.)*5.
                }else{0.};
                if self.config.dock_glass {
                    c.rect(dock_x-8.,dock_y-5.,dock_w+16.,icon+10.,8.,0xa26d8799);
                } else {
                    c.rect(dock_x-8.,dock_y-5.,dock_w+16.,icon+10.,8.,0xe32a303b);
                }
                for (i,color) in [accent,0xffe0984f,0xff7398d2,0xff64b3a3,0xffca83b8].iter().enumerate() {
                    c.rect(dock_x+gap+i as f32*(icon+gap),dock_y,icon,icon,4.,*color);
                }
                if matches!(kind,AdwaitaPreview::Sizes) {
                    c.line(sx+10.,dock_y+icon+8.,sx+sw-10.,dock_y+icon+8.,1.,faded);
                    c.circle(sx+9.,dock_y+icon+6.,4.,accent);
                    c.circle(sx+sw-13.,dock_y+icon+6.,4.,accent);
                }
            }
            AdwaitaPreview::Top => {
                let sx=x+14.; let sy=y+10.; let sw=w-28.;
                c.rect(sx,sy,sw,h-20.,7.,window);
                let bh=9.+((self.config.bar_height-24.)/24.).clamp(0.,1.)*9.;
                c.rect(sx+4.,sy+3.,sw-8.,bh,5.,panel);
                c.rect(sx+sw*0.37,sy+3.,sw*0.26,bh+4.,6.,accent);
                for i in 0..3 {c.circle(sx+sw-46.+i as f32*12.,sy+6.,7.,faded);}
                c.rect(sx+20.,sy+bh+21.,sw*0.36,18.,5.,if light{0xffdce4ed}else{0xff263646});
                c.rect(sx+20.,sy+bh+44.,sw*0.54,5.,2.,faded);
            }
            AdwaitaPreview::Start => {
                let sx=x+w*0.18; let sy=y+7.; let sw=w*0.64;
                c.rect(sx,sy,sw,h-14.,9.,window);
                c.rect(sx+10.,sy+9.,sw-20.,15.,7.,panel);
                c.circle(sx+18.,sy+13.,6.,accent);
                for i in 0..6 {
                    let col=(i%3) as f32; let row=(i/3) as f32;
                    c.rect(sx+17.+col*49.,sy+34.+row*23.,18.,17.,5.,
                        if i==0 {accent}else if i%2==0 {0xff699ccc}else{0xff9d83cc});
                }
                if self.config.start_frequent {c.rect(sx+12.,sy+h-26.,sw-24.,5.,2.,accent);}
            }
            AdwaitaPreview::Panels => {
                let percentages=[
                    self.config.panel_transparency(self.config.start_transparency),
                    self.config.panel_transparency(self.config.tray_transparency),
                    self.config.panel_transparency(self.config.mixer_transparency),
                ];
                for i in 0..3 {
                    let px=x+16.+i as f32*((w-48.)/3.+1.);
                    let pw=(w-58.)/3.; let py=y+15.+if i==1{7.}else{0.};
                    let opacity=(228-u32::from(percentages[i])/2) as u8;
                    let roundness=5.+self.config.panel_roundness as f32 * 0.07;
                    c.rect(px,py,pw,h-38.,roundness,theme::alpha(if i==0{accent}else{panel},opacity));
                    c.rect(px+11.,py+11.,pw-22.,8.,4.,window);
                    c.circle(px+12.,py+29.,11.,if i==1 {accent}else{faded});
                    c.rect(px+29.,py+30.,pw-45.,5.,2.,window);
                }
            }
            AdwaitaPreview::Clock => {
                let mut now=SYSTEMTIME::default();
                GetLocalTime(&mut now);
                let text=runtime::clock_label(&now,self.config.clock_options);
                c.rect(x+22.,y+17.,w-44.,h-34.,10.,window);
                c.centered_text_line(&text,x+30.,y+27.,w-60.,24.,fg,true);
                c.line(x+55.,y+64.,x+w-55.,y+64.,1.,accent);
            }
            AdwaitaPreview::Music => {
                if self.config.glow {
                    let d=(30.+self.config.glow_intensity as f32 * 0.20).min(54.);
                    c.circle(x+37.-d*0.5,y+35.-d*0.5,d,0x553cadb6);
                }
                c.rect(x+21.,y+17.,66.,66.,9.,0xff427fb0);
                c.circle(x+42.,y+37.,25.,0xffeabf9b);
                c.rect(x+113.,y+27.,w-136.,10.,4.,window);
                c.rect(x+113.,y+44.,w-169.,6.,3.,faded);
                for i in 0..10 {
                    let hh=10.+((i*7)%19) as f32;
                    let bar=if self.config.music_indicator==dancer::Indicator::Classic {12.}else{hh};
                    c.rect(x+116.+i as f32*13.,y+81.-bar,5.,bar,3.,if i%2==0{accent}else{faded});
                }
            }
            AdwaitaPreview::Screens => {
                // Draw actual virtual-desktop coordinates instead of two
                // invented, side-by-side screens. This is informational;
                // dragging remains safely delegated to Windows Display.
                let monitors: Vec<_> = self.surfaces.iter().take(4).collect();
                if let (Some(left), Some(top), Some(right), Some(bottom)) = (
                    monitors.iter().map(|s|s.monitor.rect.left).min(),
                    monitors.iter().map(|s|s.monitor.rect.top).min(),
                    monitors.iter().map(|s|s.monitor.rect.right).max(),
                    monitors.iter().map(|s|s.monitor.rect.bottom).max(),
                ) {
                    let total_w=(right-left).max(1) as f32;
                    let total_h=(bottom-top).max(1) as f32;
                    let factor=((w-22.)/total_w).min((h-20.)/total_h);
                    let start_x=x+(w-total_w*factor)*0.5;
                    let start_y=y+(h-total_h*factor)*0.5;
                    for (i,s) in monitors.iter().enumerate() {
                        let r=&s.monitor.rect;
                        let px=start_x+(r.left-left) as f32*factor;
                        let py=start_y+(r.top-top) as f32*factor;
                        let pw=((r.right-r.left) as f32*factor).max(12.);
                        let ph=((r.bottom-r.top) as f32*factor).max(12.);
                        c.rect(px,py,pw,ph,5.,if i==self.selected {accent}else{faded});
                        c.rect(px+2.,py+2.,(pw-4.).max(1.),(ph-4.).max(1.),4.,window);
                        c.centered_text_line(&(i+1).to_string(),px,py+(ph-18.)*0.5,pw,16.,fg,true);
                    }
                }
            }
        }
    }

    unsafe fn draw_adwaita_info(
        &self,c:&Canvas,row:&AdwaitaRow,anchor:f32,fg:u32,muted:u32,accent:u32,light:bool,
    ) {
        let (bx,by,bw,bh)=adwaita_info_rect(row,row.y-anchor);
        c.rect(bx,by,bw,bh,13.,if light{0xfff5f6f8}else{0xff393e48});
        c.focus_outline(bx,by,bw,bh,13.,theme::alpha(accent,120));
        c.text_line(&row.label,bx+16.,by+12.,bw-54.,14.,fg,true);
        c.glyph("\u{E711}",bx+bw-28.,by+13.,13.,muted);
        let scene=match self.page {
            TOP=>AdwaitaPreview::Top,
            PANELS=>AdwaitaPreview::Panels,
            CLOCK=>AdwaitaPreview::Clock,
            5=>AdwaitaPreview::Start,
            1=>AdwaitaPreview::Music,
            2|4=>AdwaitaPreview::Sizes,
            0=>AdwaitaPreview::Screens,
            _=>AdwaitaPreview::Dock,
        };
        self.draw_adwaita_scene(c,scene,bx+16.,by+39.,bw-32.,91.,fg,accent,light);
        let mut first=String::new(); let mut second=String::new();
        for word in row.detail.split_whitespace() {
            if first.chars().count()+word.chars().count()+1 <= 47 {
                if !first.is_empty(){ first.push(' '); }
                first.push_str(word);
            } else if second.chars().count()+word.chars().count()+1 <= 47 {
                if !second.is_empty(){ second.push(' '); }
                second.push_str(word);
            }
        }
        c.text_line(&first,bx+16.,by+142.,bw-32.,11.,fg,false);
        if !second.is_empty(){ c.text_line(&second,bx+16.,by+160.,bw-32.,11.,muted,false); }
    }

    unsafe fn draw_adwaita_row(&self,c:&Canvas,row:&AdwaitaRow,y:f32,card:u32,fg:u32,muted:u32,accent:u32,light:bool) {
        let (x,w)=(row.x,row.w);
        match row.kind {
            AdwaitaKind::Heading => c.text_line(&row.label,x+3.,y+7.,w-8.,17.,fg,true),
            AdwaitaKind::Help => c.text_line(&row.label,x+3.,y+8.,w-8.,12.,muted,false),
            AdwaitaKind::Preview(kind) => {
                c.rect(x,y,w,row.h,13.,if light{0xffe7ebf0}else{0xe033373f});
                c.text_line(&row.label,x+17.,y+19.,220.,15.,fg,true);
                c.text_line(&row.detail,x+17.,y+48.,223.,11.,muted,false);
                self.draw_adwaita_scene(c,kind,x+270.,y+12.,w-292.,101.,fg,accent,light);
            },
            AdwaitaKind::ScreenLayout => {
                c.rect(x,y,w,row.h,12.,if light{0xffe7ebf0}else{0xff292d36});
                c.text_line(&row.label,x+17.,y+12.,w-34.,17.,fg,true);
                c.text_line(&row.detail,x+17.,y+34.,w-34.,11.,muted,false);
                let expand_x=x+w-53.;
                let expand_y=y+10.;
                c.rect(expand_x,expand_y,37.,34.,8.,if light{0xffd1dae5}else{0xff45505f});
                // Four expansion corners: visible without relying on a specific icon font.
                let cx=expand_x+9.;let cy=expand_y+8.;let length=7.;let side=13.;
                for (ax,ay,bx,by) in [
                    (cx,cy+length,cx,cy),(cx,cy,cx+length,cy),
                    (cx+side-length,cy,cx+side,cy),(cx+side,cy,cx+side,cy+length),
                    (cx,cy+side-length,cx,cy+side),(cx,cy+side,cx+length,cy+side),
                    (cx+side,cy+side-length,cx+side,cy+side),(cx+side-length,cy+side,cx+side,cy+side),
                ] {c.line(ax,ay,bx,by,1.7,fg);}
                let scale = self.display_layout_scale(row);
                for (i,(bx,by,bw,bh)) in self.display_layout_boxes(row,y) {
                    let (mut bx,mut by)=(bx,by);
                    if let Some(drag)=self.settings_nav.screen_drag.filter(|drag|drag.index==i) {
                        bx+=(drag.proposed_position.0-drag.start_position.0) as f32*scale;
                        by+=(drag.proposed_position.1-drag.start_position.1) as f32*scale;
                    }
                    let active=self.selected==i;
                    c.rect(bx,by,bw,bh,7.,if active{accent}else{if light{0xff718093}else{0xff636b79}});
                    c.rect(bx+3.,by+3.,(bw-6.).max(1.),(bh-6.).max(1.),5.,
                        if active {if light{0xffdceeff}else{0xff17416a}}else{if light{0xfff4f6fa}else{0xff333944}});
                    c.centered_text_line(&(i+1).to_string(),bx,by+(bh-20.)*0.5,bw,20.,fg,true);
                }
                if self.display_layout_changed() {
                    let footer=y+row.h-60.;
                    c.rect(x+14.,footer,144.,43.,9.,
                        if light{0xffdee3e9}else{0xff444b59});
                    c.centered_text_line("Sıfırla",x+14.,footer+13.,144.,15.,fg,true);
                    c.rect(x+w-214.,footer,197.,43.,9.,accent);
                    c.centered_text_line("Uygula",x+w-214.,footer+13.,197.,15.,
                        0xffffffff,true);
                    c.text_line("Yeni konum önizlemesi",x+178.,footer+14.,210.,13.,fg,false);
                } else {
                    c.text_line("Kenarlara hizalamak için monitörü sürükleyin.",
                        x+17.,y+row.h-39.,w-34.,12.,muted,false);
                }
            },
            AdwaitaKind::Disclosure(expanded) => {
                c.rect(x,y,w,row.h,11.,if light{0xffe7ebf0}else{0xe033373f});
                c.glyph(if expanded{"\u{E70E}"}else{"\u{E76C}"},x+18.,y+16.,14.,accent);
                c.text_line(&row.label,x+45.,y+15.,w-175.,14.,fg,true);
                c.text_line(if expanded{"Gizle"}else{"Aç"},x+w-78.,y+16.,57.,12.,muted,false);
            },
            AdwaitaKind::PinControls => {
                c.rect(x,y,w,row.h,10.,card);
                c.text_line(&row.label,x+16.,y+16.,w-145.,14.,fg,true);
                c.rect(x+w-111.,y+7.,42.,35.,9.,if light{0xffdde4ec}else{0xff444953});
                c.rect(x+w-60.,y+7.,42.,35.,9.,if light{0xffdde4ec}else{0xff444953});
                c.glyph("\u{E74A}",x+w-98.,y+17.,15.,fg);
                c.glyph("\u{E711}",x+w-47.,y+17.,15.,fg);
            },
            AdwaitaKind::StyleChoices(selected) => {
                let gap=9.; let cw=(w-4.*gap)/3.;
                for (i,title) in ["Koyu","Cam","Buzlu cam"].iter().enumerate() {
                    let px=x+gap+i as f32*(cw+gap);
                    c.rect(px,y+8.,cw,row.h-16.,10.,if light{0xffd8dee8}else{0xff313945});
                    c.rect(px+13.,y+17.,cw-26.,51.,7.,if light{0xffb5c8da}else{0xff182331});
                    c.rect(px+24.,y+29.,cw-48.,25.,6.,match i {
                        0=>0xff252a35,
                        1=>0x985a7994,
                        _=>0xca8099b0,
                    });
                    if i==2 {
                        c.rect(px+35.,y+20.,cw-70.,7.,3.,theme::alpha(accent,110));
                    }
                    c.centered_text_line(title,px,y+75.,cw,12.,fg,i==selected as usize);
                    if i==selected as usize {
                        c.focus_outline(px,y+8.,cw,row.h-16.,10.,accent);
                    }
                }
            },
            _ => {
                c.rect(x,y,w,row.h,12.,card);
                let top = if matches!(row.kind,AdwaitaKind::Slider{..}) {y+11.} else {y+(row.h-15.)*0.5};
                c.text_line(&row.label,x+17.,top,w-158.,14.,fg,true);
                if !row.detail.is_empty() {
                    let info_x=x+w-123.;
                    let info_y=y+if matches!(row.kind,AdwaitaKind::Slider{..}) {8.} else {(row.h-23.)*0.5};
                    c.circle(info_x,info_y,23.,if light{0xffd6dce6}else{0xff474d5b});
                    c.centered_text_line("i",info_x,info_y+2.,23.,12.,if self.settings_nav.info_label.as_deref()==Some(&row.label){accent}else{muted},true);
                }
                match row.kind {
                    AdwaitaKind::Toggle(on) => {
                        let sx=x+w-64.; let sy=y+(row.h-24.)/2.;
                        c.rect(sx,sy,45.,24.,12.,if on {accent}else{if light {0xffc0c0c0}else{0xff575757}});
                        c.circle(sx+if on {24.}else{4.},sy+3.,18.,if on {0xffffffff}else{0xffd6d6d6});
                    },
                    AdwaitaKind::Select(selected)=>{
                        c.circle(x+w-42.,y+16.,22.,if selected {accent}else{muted});
                        c.circle(x+w-38.,y+20.,14.,card);
                        if selected {c.circle(x+w-34.,y+24.,6.,accent);}
                    },
                    AdwaitaKind::Slider{value,min,max,suffix}=>{
                        let line_y=y+53.; let track_x=ADWAITA_SLIDER_X; let t=((value-min)/(max-min)).clamp(0.,1.);
                        let tip=track_x+ADWAITA_SLIDER_W*t;
                        c.line(track_x,line_y,track_x+ADWAITA_SLIDER_W,line_y,4.,if light{0xffc3c3c3}else{0xff535353});
                        c.line(track_x,line_y,tip,line_y,4.,accent);
                        c.circle(tip-7.,line_y-7.,14.,accent);
                        let value_label=if max<=8. {format!("{value:.1}{suffix}")}else{format!("{value:.0}{suffix}")};
                        c.text_line(&value_label,x+w-89.,y+40.,78.,13.,fg,false);
                    },
                    AdwaitaKind::Link=>c.glyph("\u{E76C}",x+w-38.,y+18.,16.,muted),
                    _=>{},
                }
            },
        }
    }
}
