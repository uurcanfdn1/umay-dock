#![windows_subsystem = "windows"]
mod activation;
mod apps;
mod autostart;
mod backdrop;
mod behavior;
mod calendar;
mod bundled_apps;
mod command_palette;
mod clear_list;
mod clipboard;
mod dancer;
mod desktop;
mod diagnostics;
mod display_settings;
mod display_layout;
mod dock;
mod draw;
mod drop_target;
mod file_shelf;
mod frost;
mod hover;
mod http;
mod installer_appearance;
mod kick;
mod media;
mod mixer;
mod notes;
mod notification_identity;
mod notifications;
mod panels;
mod palette_host;
mod pip;
mod power_menu;
mod previews;
mod render;
mod reveal;
mod running;
mod runtime;
mod search_edit;
mod settings;
mod start_context;
mod start_key;
mod start_search;
mod status;
mod taskbar_widgets;
mod theme;
mod tray_callbacks;
mod tray_icons;
mod tray_protocol;
mod tray_receiver;
mod updates;
mod weather;
mod workspace;
mod windows_profile;
mod winss;
mod winss_host;
mod win_key_logic;
mod win_key_helper;
use draw::*;
use serde::{Deserialize, Serialize};
use std::result::Result::Ok;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{collections::BTreeMap, mem::zeroed, path::PathBuf, ptr::*, time::Instant};
use windows_sys::core::BOOL;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Gdi::*, GdiPlus::*},
    System::{LibraryLoader::*, Power::*, Registry::*, SystemInformation::*, Threading::*},
    UI::{
        Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*,
    },
};
const TRAY: u32 = WM_APP + 1;
const FOREGROUND: u32 = WM_APP + 2;
const DROP_ITEMS: u32 = WM_APP + 8;
const PREVIEW_CHECK: u32 = WM_APP + 12;
const RUNNING_CHECK: u32 = WM_APP + 16;
const ACTIVATION_CHECK: u32 = WM_APP + 14;
const WORKSPACE_CHECK: u32 = WM_APP + 10;
const APP_ICON_RESOURCE: usize = 101;
const SETTINGS_SCROLL_RENDER: u32 = WM_APP + 79;
static mut APP: *mut App = null_mut();
static mut CONTROLLER_WINDOW: HWND = null_mut();
static mut BUSY: bool = true;
// Low-level key events can arrive while a COM call is running a nested message
// pump. Remember the parity of those toggles rather than dropping them in BUSY.
static DEFERRED_WIN_START: AtomicBool = AtomicBool::new(false);
struct DispatchGuard;
impl Drop for DispatchGuard {
    fn drop(&mut self) {
        unsafe {
            BUSY = false;
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct MonitorPrefs {
    enabled: bool,
    top: bool,
    notch: bool,
    dock: bool,
}
impl Default for MonitorPrefs {
    fn default() -> Self {
        Self {
            enabled: true,
            top: true,
            notch: true,
            dock: true,
        }
    }
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Config {
    color_version: u8,
    follow_windows: bool,
    settings_theme: settings::WindowTheme,
    clock_options: settings::ClockOptions,
    top_color: u32,
    dock_color: u32,
    accent: u32,
    glow: bool,
    glow_intensity: u8,
    animations: bool,
    music_indicator: dancer::Indicator,
    media_priority: media::Priority,
    weather_city: Option<weather::City>,
    icon_size: f32,
    tray_icon_size: f32,
    tray_max_columns: usize,
    icon_gap: f32,
    dock_padding: f32,
    dock_height: f32,
    dock_roundness: u8,
    panel_roundness: u8,
    dock_border: bool,
    dock_border_color: u32,
    dock_border_width: f32,
    dock_bottom_offset: f32,
    dock_preview: bool,
    dock_fill_maximized: bool,
    dock_trigger_width: f32,
    dock_trigger_height: f32,
    compact_scale: f32,
    expanded_scale: f32,
    bar_height: f32,
    hide_delay: u64,
    show_delay: u64,
    pins: Vec<String>,
    tray_pins: Vec<String>,
    calendar_events: Vec<calendar::Event>,
    start_app_usage: BTreeMap<String, u64>,
    note_text: String,
    note_style: notes::Style,
    tray_pin_paths: BTreeMap<String, String>,
    // Older settings files stored just one selected widget.
    #[serde(skip_serializing)]
    taskbar_widget: Option<taskbar_widgets::Selection>,
    taskbar_widgets: Vec<taskbar_widgets::Selection>,
    start_downloads: bool,
    start_documents: bool,
    start_frequent: bool,
    start_groups: Vec<panels::StartGroup>,
    // Independent of Windows' Start pin order; preserved across refreshes.
    start_pin_order: Vec<String>,
    start_ungrouped: Vec<String>,
    start_local_pins: Vec<String>,
    start_hidden_pins: Vec<String>,
    pins_initialized: bool,
    monitors: BTreeMap<String, MonitorPrefs>,
    top_glass: bool,
    #[serde(default)]
    top_frosted: bool,
    top_always_visible: bool,
    dock_always_visible: bool,
    dock_glass: bool,
    #[serde(default)]
    dock_frosted: bool,
    start_frosted: bool,
    tray_frosted: bool,
    mixer_frosted: bool,
    #[serde(default)]
    settings_frosted: bool,
    #[serde(default = "settings::default_wallpaper_choice")]
    settings_wallpaper: u8,
    #[serde(default)]
    settings_wallpaper_custom: Option<String>,
    // Older versions only changed the Settings window. Do not show a Windows
    // desktop wallpaper as selected until the user actually applies one.
    #[serde(default)]
    settings_wallpaper_applied: bool,
    // The old gallery used tiny screenshot crops. Do not show an old selection
    // as applied to a new GNOME preset when upgrading an existing config.
    #[serde(default)]
    settings_wallpaper_gallery_version: u8,
    transparency: u8,
    dock_transparency: u8,
    #[serde(default)]
    start_transparency: Option<u8>,
    #[serde(default)]
    tray_transparency: Option<u8>,
    #[serde(default)]
    mixer_transparency: Option<u8>,
    autostart: bool,
    auto_update: bool,
    win_start: bool,
    hide_taskbar: bool,
    command_palette_enabled: bool,
    winss_enabled: bool,
}
impl Default for Config {
    fn default() -> Self {
        let t = theme::system();
        Self {
            color_version: 2,
            follow_windows: true,
            settings_theme: settings::WindowTheme::default(),
            clock_options: settings::ClockOptions::default(),
            top_color: t.surface,
            dock_color: t.surface,
            accent: t.accent,
            glow: true,
            glow_intensity: 100,
            animations: true,
            music_indicator: dancer::Indicator::Classic,
            media_priority: media::DEFAULT_PRIORITY,
            weather_city: None,
            icon_size: 34.,
            tray_icon_size: 16.,
            tray_max_columns: 5,
            icon_gap: 21.,
            dock_padding: 33.,
            dock_height: 61.,
            dock_roundness: 66,
            panel_roundness: 100,
            dock_border: false,
            dock_border_color: 0xff202020,
            dock_border_width: 2.5,
            dock_bottom_offset: 4.,
            dock_preview: true,
            dock_fill_maximized: true,
            dock_trigger_width: 480.,
            dock_trigger_height: 8.,
            compact_scale: 1.,
            expanded_scale: 0.89,
            bar_height: 36.,
            hide_delay: 360,
            show_delay: 60,
            pins: Vec::new(),
            tray_pins: Vec::new(),
            calendar_events: Vec::new(),
            start_app_usage: BTreeMap::new(),
            note_text: String::new(),
            note_style: notes::Style::default(),
            tray_pin_paths: BTreeMap::new(),
            taskbar_widget: None,
            taskbar_widgets: Vec::new(),
            start_downloads: true,
            start_documents: true,
            start_frequent: true,
            start_groups: Vec::new(),
            start_pin_order: Vec::new(),
            start_ungrouped: Vec::new(),
            start_local_pins: Vec::new(),
            start_hidden_pins: Vec::new(),
            pins_initialized: false,
            monitors: BTreeMap::new(),
            top_glass: true,
            top_frosted: true,
            top_always_visible: true,
            dock_always_visible: false,
            dock_glass: true,
            dock_frosted: true,
            start_frosted: true,
            tray_frosted: true,
            mixer_frosted: true,
            settings_frosted: true,
            settings_wallpaper: settings::default_wallpaper_choice(),
            settings_wallpaper_custom: None,
            settings_wallpaper_applied: false,
            settings_wallpaper_gallery_version: 1,
            transparency: 33,
            dock_transparency: 30,
            start_transparency: Some(30),
            tray_transparency: Some(30),
            mixer_transparency: Some(30),
            autostart: true,
            auto_update: true,
            win_start: true,
            hide_taskbar: true,
            command_palette_enabled: true,
            winss_enabled: true,
        }
    }
}
impl Config {
    fn migrate_taskbar_widgets(&mut self) {
        if let Some(legacy) = self.taskbar_widget.take() {
            if !self.taskbar_widgets.contains(&legacy) {
                self.taskbar_widgets.insert(0, legacy);
            }
        }
        let mut unique = Vec::new();
        self.taskbar_widgets.retain(|selection| {
            if unique.contains(selection) { false } else { unique.push(selection.clone()); true }
        });
    }

    fn panel_radius(&self, default: f32) -> f32 {
        default * (f32::from(self.panel_roundness.min(100)) / 50.)
    }

    fn dock_radius(&self, width: f32, height: f32) -> f32 {
        (width.min(height) / 2.) * (f32::from(self.dock_roundness.min(100)) / 100.)
    }

    fn path() -> PathBuf {
        dock_data_dir().join("settings.json")
    }
    fn load() -> Self {
        Self::load_profile(Self::path())
    }
    fn reset_profile() -> Self {
        Self::load_profile(Self::path().with_file_name("reset-defaults.json"))
    }
    fn load_profile(path: PathBuf) -> Self {
        let mut c: Self = std::fs::read(path)
            .ok()
            .and_then(|x| serde_json::from_slice(&x).ok())
            .unwrap_or_default();
        c.migrate_taskbar_widgets();
        let legacy_panel_transparency = c.legacy_panel_transparency();
        c.start_transparency
            .get_or_insert(legacy_panel_transparency);
        c.tray_transparency.get_or_insert(legacy_panel_transparency);
        c.mixer_transparency
            .get_or_insert(legacy_panel_transparency);
        if c.follow_windows {
            let t = theme::system();
            c.top_color = t.surface;
            c.dock_color = t.surface;
            c.accent = t.accent;
        }
        if !c.pins_initialized {
            c.pins = apps::taskbar_pins();
            c.pins_initialized = true;
        }
        c.dock_trigger_width = c.dock_trigger_width.clamp(120., 1600.);
        c.dock_trigger_height = c.dock_trigger_height.clamp(1., 32.);
        c.dock_border_width = c.dock_border_width.clamp(0.5, 8.);
        c.dock_bottom_offset = c.dock_bottom_offset.clamp(0., 96.);
        c.icon_size = c.icon_size.clamp(24., 64.);
        c.tray_icon_size = c.tray_icon_size.clamp(12., 28.);
        c.tray_max_columns = c.tray_max_columns.clamp(2, 12);
        c.icon_gap = c.icon_gap.clamp(4., 24.);
        c.dock_padding = c.dock_padding.clamp(12., 80.);
        c.dock_height = c.dock_height.clamp(56., 130.);
        c.compact_scale = c.compact_scale.clamp(0.7, 1.5);
        c.expanded_scale = c.expanded_scale.clamp(0.7, 1.5);
        c.bar_height = c.bar_height.clamp(24., 48.);
        c.hide_delay = c.hide_delay.min(1000);
        c.show_delay = c.show_delay.min(500);
        c
    }
    fn legacy_panel_transparency(&self) -> u8 {
        if self.top_glass {
            self.transparency.min(100)
        } else {
            0
        }
    }
    fn panel_transparency(&self, preference: Option<u8>) -> u8 {
        preference
            .unwrap_or_else(|| self.legacy_panel_transparency())
            .min(100)
    }
    fn save(&self) -> bool {
        let p = Self::path();
        let Some(dir) = p.parent() else { return false };
        let Ok(bytes) = serde_json::to_vec_pretty(self) else {
            return false;
        };
        let pending = dir.join(format!("settings-{}.tmp", std::process::id()));
        let result = std::fs::create_dir_all(dir)
            .and_then(|_| std::fs::write(&pending, bytes))
            .and_then(|_| std::fs::rename(&pending, &p));
        if result.is_err() {
            let _ = std::fs::remove_file(pending);
        }
        result.is_ok()
    }
}
struct Monitor {
    id: String,
    rect: RECT,
    work: RECT,
    scale: f32,
    primary: bool,
}
impl Monitor {
    fn notch_layout(&self, config: &Config, view: NotchView) -> hover::ExpandedNotch {
        hover::ExpandedNotch::new(
            (self.rect.right - self.rect.left) as f32 / self.scale,
            (self.rect.bottom - self.rect.top) as f32 / self.scale,
            config.bar_height,
            config.expanded_scale,
            view.wide(),
        )
    }
}
#[derive(Clone, Copy, Eq, PartialEq)]
enum NotchView {
    Music,
    Weather,
    Clipboard,
    Notifications,
    Calendar,
    Notes,
}
impl NotchView {
    fn tab(self) -> usize {
        match self {
            Self::Music => 1,
            Self::Weather => usize::MAX,
            Self::Clipboard => 4,
            Self::Notifications => 3,
            Self::Calendar => 0,
            Self::Notes => 2,
        }
    }
    fn uses_focus(self) -> bool {
        matches!(
            self,
            Self::Clipboard | Self::Notifications | Self::Calendar | Self::Notes
        )
    }
    fn wide(self) -> bool {
        self.uses_focus()
    }
    fn available(self, notch_enabled: bool) -> bool {
        notch_enabled || matches!(self, Self::Calendar | Self::Weather)
    }
    fn transition_ms(self, from: Self) -> u64 {
        if self.wide() || from.wide() {
            140
        } else {
            200
        }
    }
}

struct Surface {
    monitor: Monitor,
    top: HWND,
    dock: HWND,
    motion: HWND,
    wave: HWND,
    top_open: bool,
    expanded: bool,
    notch_tab: Option<NotchView>,
    notch_switch_pressed: bool,
    notch_view: NotchView,
    notch_transition: Option<(NotchView, u64)>,
    clipboard: clipboard::Pane,
    notifications: notifications::Pane,
    calendar: calendar::Calendar,
    notes: notes::Notes,
    previous_focus: HWND,
    top_reveal: reveal::Reveal,
    dock_reveal: reveal::Reveal,
    dock_fill: reveal::Reveal,
    dock_drag_window: HWND,
    notch_reveal: reveal::Reveal,
    dock_open: bool,
    hover: i32,
    top_hover: i32,
    top_gate: behavior::Gate,
    dock_gate: behavior::Gate,
    was_desktop: bool,
}
struct Pin {
    icon_source: &'static str,
    package_checked: bool,
    key: String,
    app_id: Option<String>,
    transient: bool,
    running: Vec<HWND>,
    name: String,
    target: String,
    process: String,
    icon: HICON,
    image: Option<AppIcon>,
}
impl Surface {
    unsafe fn restore_notch_focus(&mut self) {
        let target = std::mem::replace(&mut self.previous_focus, null_mut());
        if !target.is_null() && GetForegroundWindow() == self.top && IsWindow(target) != 0 {
            SetForegroundWindow(target);
        }
    }
}
struct ControlPress {
    hwnd: HWND,
    point: (i32, i32),
    until: Instant,
}

struct App {
    panel: panels::Panel,
    controller: HWND,
    settings: HWND,
    palette: palette_host::PaletteHost,
    screenshot: winss_host::WinSsHost,
    preview: previews::Preview,
    logo: Option<Artwork>,
    surfaces: Vec<Surface>,
    pins: Vec<Pin>,
    running: running::State,
    config: Config,
    selected: usize,
    settings_scale: f32,
    settings_pos: POINT,
    settings_reveal: reveal::Reveal,
    settings_open: bool,
    settings_frame: std::cell::RefCell<Option<Canvas>>,
    settings_backdrop: std::cell::RefCell<Option<settings::SettingsBackdropCache>>,
    settings_hover_targets: std::cell::RefCell<Vec<(usize, (f32, f32, f32, f32))>>,
    display_cache: settings::DisplayCache,
    display_pending: Option<display_settings::PendingChange>,
    display_status: String,
    display_probe_due: Instant,
    display_overlays: Vec<HWND>,
    display_overlay_font: HFONT,
    display_overlays_until: Option<Instant>,
    clock: String,
    status: status::Status,
    last_clock_tick: Option<(u16, u16, u16, u16)>,
    calendar_notice: bool,
    note_dirty: bool,
    hook: HWINEVENTHOOK,
    hidden_taskbars: Vec<HWND>,
    guard_started: bool,
    playing: bool,
    slider: i32,
    media: media::Media,
    media_rx: std::sync::mpsc::Receiver<media::Media>,
    media_commands: media::Commands,
    notch_volume: mixer::NotchVolume,
    artwork: Option<Artwork>,
    media_received: Instant,
    media_play_started: Instant,
    dancer: dancer::Dancer,
    weather: weather::State,
    started: Instant,
    animation_timer: bool,
    visibility_timer: bool,
    page: usize,
    settings_nav: settings::Navigation,
    updater: updates::Updater,
    widgets: taskbar_widgets::Widgets,
    maximized: running::MaximizedState,
    app_scroll: usize,
    last_second: u64,
    installer_appearance: Option<installer_appearance::Preview>,
    usage_dirty: bool,
    render_dir: Option<PathBuf>,
    workspace: workspace::Workspace,
    frost: frost::Frost,
    dock_press: Option<dock::Press>,
    win_start_hook: Option<start_key::HookThread>,
    win_helper: Option<start_key::HelperLink>,
    pressed_control: Option<ControlPress>,
    shelf: file_shelf::Shelf,
}

unsafe extern "system" fn monitor_callback(
    h: HMONITOR,
    _: HDC,
    _: *mut RECT,
    param: LPARAM,
) -> BOOL {
    let list = &mut *(param as *mut Vec<Monitor>);
    let mut info: MONITORINFOEXW = zeroed();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(h, &mut info as *mut _ as _) == 0 {
        return 1;
    }
    let (mut dx, mut dy) = (96, 96);
    let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    let len = info.szDevice.iter().position(|x| *x == 0).unwrap_or(32);
    list.push(Monitor {
        id: String::from_utf16_lossy(&info.szDevice[..len]),
        rect: info.monitorInfo.rcMonitor,
        work: info.monitorInfo.rcWork,
        scale: dx as f32 / 96.,
        primary: info.monitorInfo.dwFlags & 1 != 0,
    });
    1
}
unsafe fn monitors() -> Vec<Monitor> {
    let mut v: Vec<Monitor> = Vec::new();
    EnumDisplayMonitors(
        null_mut(),
        null(),
        Some(monitor_callback),
        &mut v as *mut _ as isize,
    );
    v.sort_by_key(|m| !m.primary);
    v
}
unsafe fn window(title: &str, layered: bool, activate: bool) -> HWND {
    let ex = (if layered { WS_EX_LAYERED } else { 0 })
        | (if activate {
            WS_EX_APPWINDOW
        } else {
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
        });
    CreateWindowExW(
        ex,
        wide("UmayDockWindow").as_ptr(),
        wide(title).as_ptr(),
        WS_POPUP,
        0,
        0,
        10,
        10,
        null_mut(),
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    )
}
unsafe fn desktop_active() -> bool {
    let fg = GetForegroundWindow();
    if fg.is_null() || IsIconic(fg) != 0 || IsWindowVisible(fg) == 0 {
        return true;
    }
    let mut name = [0u16; 128];
    let n = GetClassNameW(fg, name.as_mut_ptr(), 128);
    let name = String::from_utf16_lossy(&name[..n.max(0) as usize]);
    if fg == GetShellWindow() || fg == GetDesktopWindow() {
        return true;
    }
    if [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
    ]
    .contains(&name.as_str())
    {
        return true;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(fg, &mut pid);
    pid == GetCurrentProcessId()
}
unsafe extern "system" fn foreground_event(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if !APP.is_null() {
        PostMessageW((*APP).controller, FOREGROUND, 0, 0);
    }
}
unsafe extern "system" fn taskbar_callback(hwnd: HWND, param: LPARAM) -> BOOL {
    let mut name = [0u16; 64];
    let n = GetClassNameW(hwnd, name.as_mut_ptr(), 64);
    let s = String::from_utf16_lossy(&name[..n.max(0) as usize]);
    if (s == "Shell_TrayWnd" || s == "Shell_SecondaryTrayWnd") && !tray_receiver::is_receiver(hwnd)
    {
        (*(param as *mut Vec<HWND>)).push(hwnd);
    }
    1
}
unsafe fn restore_taskbars(list: &[HWND]) {
    for h in list {
        if IsWindow(*h) != 0 {
            panels::restore_taskbar_style(*h);
            ShowWindow(*h, SW_SHOWNA);
        }
    }
}
unsafe fn watchdog(args: &[String]) {
    let pid = args.get(2).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    let process = OpenProcess(0x00100000, 0, pid);
    if !process.is_null() {
        WaitForSingleObject(process, INFINITE);
        CloseHandle(process);
    }
    if args.get(3).is_some_and(|s| s == "--recovery") {
        if let Some(path) = args.get(4) {
            workspace::recover(std::path::Path::new(path));
        }
        return;
    }
    for arg in args.iter().skip(3) {
        if let Ok(n) = arg.parse::<usize>() {
            let h = n as HWND;
            let mut class = [0u16; 64];
            let len = GetClassNameW(h, class.as_mut_ptr(), 64);
            let s = String::from_utf16_lossy(&class[..len.max(0) as usize]);
            if s == "Shell_TrayWnd" || s == "Shell_SecondaryTrayWnd" {
                panels::restore_taskbar_style(h);
                ShowWindow(h, SW_SHOWNA);
            }
        }
    }
}
impl App {
    unsafe fn setup_surfaces(&mut self) {
        if !self.widgets.detach() {
            return;
        }
        self.close_panel();
        self.preview.hide();
        self.cancel_dock_press();
        for s in &self.surfaces {
            self.frost.forget(s.top);
            self.frost.forget(s.dock);
            drop_target::revoke(s.dock);
            DestroyWindow(s.top);
            DestroyWindow(s.dock);
            DestroyWindow(s.motion);
            DestroyWindow(s.wave);
        }
        self.surfaces.clear();
        let list = monitors();
        if self.config.monitors.is_empty() {
            if let Some(m) = list.iter().find(|m| m.primary) {
                self.config
                    .monitors
                    .insert(m.id.clone(), MonitorPrefs::default());
            }
        }
        for m in list {
            let top = window("Umay Dock · Üst panel", true, false);
            let dock = window("Umay Dock · Alt dock", true, false);
            let motion = window("Umay Dock · Müzik hareketi", true, false);
            let wave = window("Umay Dock · Müzik dalgası", true, false);
            for indicator in [motion, wave] {
                SetWindowLongPtrW(
                    indicator,
                    GWL_EXSTYLE,
                    GetWindowLongPtrW(indicator, GWL_EXSTYLE) | WS_EX_TRANSPARENT as isize,
                );
            }
            DragAcceptFiles(dock, 1);
            drop_target::register(dock, self.controller);
            self.surfaces.push(Surface {
                monitor: m,
                top,
                dock,
                motion,
                wave,
                top_open: false,
                expanded: false,
                notch_tab: None,
                notch_switch_pressed: false,
                notch_view: NotchView::Music,
                notch_transition: None,
                clipboard: clipboard::Pane::default(),
                notifications: notifications::Pane::default(),
                calendar: calendar::Calendar::default(),
                notes: notes::Notes::default(),
                previous_focus: null_mut(),
                top_reveal: reveal::Reveal::default(),
                dock_reveal: reveal::Reveal::default(),
                dock_fill: reveal::Reveal::default(),
                dock_drag_window: null_mut(),
                notch_reveal: reveal::Reveal::default(),
                dock_open: false,
                hover: -1,
                top_hover: -1,
                top_gate: behavior::Gate::default(),
                dock_gate: behavior::Gate::default(),
                was_desktop: false,
            });
            SetWindowPos(
                top,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            SetWindowPos(
                dock,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        self.selected = self.selected.min(self.surfaces.len().saturating_sub(1));
        self.sync_taskbars();
        self.tick(true);
    }
    unsafe fn taskbars_to_hide(&self) -> Vec<HWND> {
        if !self.config.hide_taskbar {
            return Vec::new();
        }
        let mut all: Vec<HWND> = Vec::new();
        EnumWindows(Some(taskbar_callback), &mut all as *mut _ as isize);
        all.retain(|&h| {
            if IsWindowVisible(h) == 0 && !self.hidden_taskbars.contains(&h) {
                return false;
            }
            let handle = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFO = zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(handle, &mut info) != 0
                && self.surfaces.iter().any(|s| {
                    !s.dock.is_null()
                        && s.monitor.rect.left == info.rcMonitor.left
                        && s.monitor.rect.top == info.rcMonitor.top
                        && self
                            .config
                            .monitors
                            .get(&s.monitor.id)
                            .is_some_and(|p| p.enabled && p.dock)
                })
        });
        all.sort_unstable();
        all
    }

    unsafe fn sync_taskbars(&mut self) {
        let to_hide = self.taskbars_to_hide();
        self.guard_started = self
            .workspace
            .prepare(&self.surfaces, &self.config, &to_hide);
        if !self.guard_started {
            return;
        }
        let previous = std::mem::replace(&mut self.hidden_taskbars, to_hide);
        for h in previous {
            if !self.hidden_taskbars.contains(&h) {
                restore_taskbars(&[h]);
            }
        }
        for &h in &self.hidden_taskbars {
            if IsWindowVisible(h) != 0 && !self.temporary_taskbar(h) {
                ShowWindow(h, SW_HIDE);
            }
        }
    }
    fn stored_prefs(&self, i: usize) -> MonitorPrefs {
        self.config
            .monitors
            .get(&self.surfaces[i].monitor.id)
            .cloned()
            .unwrap_or(MonitorPrefs {
                enabled: false,
                ..Default::default()
            })
    }
    fn prefs(&self, i: usize) -> MonitorPrefs {
        let prefs = self.stored_prefs(i);
        if prefs.enabled {
            prefs
        } else {
            MonitorPrefs {
                enabled: false,
                top: false,
                notch: false,
                dock: false,
            }
        }
    }
    unsafe fn show_settings(&mut self) {
        if let Some(s) = self
            .surfaces
            .iter()
            .find(|s| s.monitor.primary)
            .or(self.surfaces.first())
        {
            self.settings_scale = s.monitor.scale;
            let r = s.monitor.rect;
            self.settings_scale = self
                .settings_scale
                .min((r.right - r.left - 32) as f32 / settings::ADWAITA_W)
                .min((r.bottom - r.top - 48) as f32 / settings::ADWAITA_H)
                .max(0.5);
            self.settings_pos = POINT {
                x: r.left + (r.right - r.left - (settings::ADWAITA_W * self.settings_scale) as i32) / 2,
                y: r.top + (r.bottom - r.top - (settings::ADWAITA_H * self.settings_scale) as i32) / 2,
            };
        }
        self.settings_open = true;
        self.settings_reveal.set(
            true,
            self.started.elapsed().as_millis() as u64,
            self.config.animations,
        );
        self.draw_settings();
        ShowWindow(self.settings, SW_SHOW);
        SetForegroundWindow(self.settings);
        self.schedule_visibility();
    }
    unsafe fn launch(&self, target: &str) {
        let result = ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            wide(target).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
        if result as isize <= 32 {
            MessageBoxW(self.settings,wide("Uygulama açılamadı. Kısayolun veya uygulama dosyasının hâlâ aynı yerde olduğunu kontrol et.").as_ptr(),wide("Umay Dock").as_ptr(),MB_OK|MB_ICONINFORMATION);
        }
    }
    unsafe fn running_window(&self, pin: usize) -> Option<HWND> {
        let item = &self.pins[pin];
        let foreground = GetForegroundWindow();
        for active in [foreground, GetAncestor(foreground, GA_ROOTOWNER)] {
            if item.running.contains(&active) && IsWindow(active) != 0 {
                return Some(active);
            }
        }
        item.running.iter().copied().find(|&h| IsWindow(h) != 0)
    }
    unsafe fn top_click(&mut self, i: usize, x: f32, y: f32) {
        if self.click_tray_pin(i, x, y, panels::TrayPinInput::Click) {
            return;
        }
        let s = &self.surfaces[i];
        let w = (s.monitor.rect.right - s.monitor.rect.left) as f32 / s.monitor.scale;
        let bar = self.config.bar_height;
        let layout = s.monitor.notch_layout(&self.config, s.notch_view);
        if s.expanded && y >= layout.body_top(bar) && s.notch_view != NotchView::Music {
            let view = s.notch_view;
            let (nx, ny) = layout.point(w, bar, x, y);
            if view == NotchView::Weather && weather::city_button(nx, ny) == weather::CITY_BUTTON {
                self.toggle_panel(i, panels::Kind::WeatherCity);
            } else if view == NotchView::Clipboard {
                self.focus_notch(i);
                let surface = &mut self.surfaces[i];
                if surface.clipboard.select(surface.top, nx, ny) {
                    self.surfaces[i].restore_notch_focus();
                } else if surface.clipboard.settings_hit(nx, ny) {
                    self.surfaces[i].restore_notch_focus();
                    self.launch("ms-settings:clipboard");
                }
                self.draw_top(i);
            } else if view == NotchView::Notifications {
                self.focus_notch(i);
                self.surfaces[i].notifications.click(nx, ny);
                self.draw_top(i);
            } else if view == NotchView::Calendar {
                self.focus_notch(i);
                let (x, y) = calendar::content_point(nx, ny);
                let action = self.surfaces[i]
                    .calendar
                    .click(x, y, &self.config.calendar_events);
                self.apply_calendar_action(i, action);
            } else if view == NotchView::Notes {
                self.focus_notch(i);
                self.note_dirty |= self.surfaces[i].notes.click(
                    &mut self.config.note_text,
                    &mut self.config.note_style,
                    nx,
                    ny,
                );
                if self.surfaces[i].notes.selecting() {
                    SetCapture(self.surfaces[i].top);
                }
                self.persist_note();
                self.draw_top(i);
            }
            return;
        }
        let center =
            hover::CenterControls::new(w, bar, self.config.compact_scale, self.status.slots());
        let id = center
            .buttons(self.playing && self.config.clock_options.media_indicator)
            .find(|b| (b.id == hover::CLOCK || self.prefs(i).notch) && b.contains(x, y))
            .map_or_else(
                || hover::status_hit(w, bar, s.expanded, layout.scale, x, y, self.status.slots()),
                |b| b.id,
            );
        if self.notch_volume_press(i, x, y) {
            return;
        }
        if self.surfaces[i].notch_tab.is_some()
            && y < bar
            && !matches!(id, hover::CLOCK | hover::MEDIA_INDICATOR)
        {
            self.select_notch_tab(i, None);
        }
        match id {
            0 => self.toggle_panel(i, panels::Kind::Start),
            1 => self.toggle_panel(i, panels::Kind::Tray),
            hover::CLOCK => {
                let view = (self.surfaces[i].notch_tab != Some(NotchView::Calendar))
                    .then_some(NotchView::Calendar);
                self.select_notch_tab(i, view);
            }
            hover::MEDIA_INDICATOR => {
                let view = (self.surfaces[i].notch_tab != Some(NotchView::Music))
                    .then_some(NotchView::Music);
                self.select_notch_tab(i, view);
            }
            10..=13 => {
                let view = match id {
                    10 => NotchView::Music,
                    weather::TAB => NotchView::Weather,
                    12 => NotchView::Clipboard,
                    _ => NotchView::Notifications,
                };
                self.select_notch_tab(i, Some(view));
            }
            14 | 23 => self.show_settings(),
            pip::BUTTON if pip::supported(&self.media) => self.open_picture_in_picture(i),
            hover::CALENDAR_TAB => {
                self.select_notch_tab(i, Some(NotchView::Calendar));
            }
            hover::NOTE_TAB => self.select_notch_tab(i, Some(NotchView::Notes)),
            2 => self.launch(match self.status.network {
                status::Network::Wifi | status::Network::WifiIdle => "ms-settings:network-wifi",
                status::Network::Cellular => "ms-settings:network-cellular",
                _ => "ms-settings:network-status",
            }),
            3 => self.toggle_panel(i, panels::Kind::Mixer),
            4 => self.launch("ms-settings:powersleep"),
            hover::BLUETOOTH => self.launch("ms-settings:bluetooth"),
            hover::AIRPLANE => self.launch("ms-settings:network-airplanemode"),
            hover::POWER => self.toggle_panel(i, panels::Kind::Power),
            hover::SHOW_DESKTOP => {
                let monitor = MonitorFromWindow(self.surfaces[i].top, MONITOR_DEFAULTTONULL);
                running::minimize_on_monitor(monitor);
            }
            20 => self.media_commands.send(media::Command::Previous),
            21 => self.media_commands.send(media::Command::Toggle),
            22 => self.media_commands.send(media::Command::Next),
            _ => {}
        }
    }

    unsafe fn select_notch_tab(&mut self, i: usize, view: Option<NotchView>) {
        self.persist_note();
        if matches!(self.panel.open, Some((_, panels::Kind::WeatherCity))) {
            self.close_panel();
        }
        let surface = &mut self.surfaces[i];
        if view == Some(NotchView::Notes) && surface.notch_tab != view {
            surface
                .notes
                .open(&self.config.note_text, self.config.note_style);
        }
        if view == Some(NotchView::Notifications) && surface.notch_tab != view {
            surface.notifications.open();
        }
        surface.notch_tab = view;
        if view.is_some() {
            self.focus_notch(i);
        } else {
            self.surfaces[i].restore_notch_focus();
        }
        self.tick(false);
    }

    unsafe fn focus_notch(&mut self, i: usize) {
        for (index, surface) in self.surfaces.iter_mut().enumerate() {
            if index != i {
                surface.restore_notch_focus();
            }
        }
        let surface = &mut self.surfaces[i];
        let foreground = GetForegroundWindow();
        if foreground != surface.top
            && !foreground.is_null()
            && SetForegroundWindow(surface.top) != 0
        {
            surface.previous_focus = foreground;
            SetFocus(surface.top);
        }
    }

    fn notch_layout(&self, i: usize, view: NotchView) -> hover::ExpandedNotch {
        self.surfaces[i].monitor.notch_layout(&self.config, view)
    }

    unsafe fn notch_scroll(&mut self, hwnd: HWND, point: LPARAM, delta: i16) {
        let Some(i) = self.surfaces.iter().position(|surface| {
            surface.top == hwnd && surface.expanded && surface.notch_view.uses_focus()
        }) else {
            return;
        };
        let layout = self.notch_layout(i, self.surfaces[i].notch_view);
        let s = &mut self.surfaces[i];
        let mut p = POINT {
            x: point as i16 as i32,
            y: (point >> 16) as i16 as i32,
        };
        ScreenToClient(hwnd, &mut p);
        let dpi = s.monitor.scale;
        let width = (s.monitor.rect.right - s.monitor.rect.left) as f32 / dpi;
        let (x, y) = layout.point(
            width,
            self.config.bar_height,
            p.x as f32 / dpi,
            p.y as f32 / dpi,
        );
        if !layout.contains(x, y) {
            return;
        }
        match s.notch_view {
            NotchView::Clipboard => s.clipboard.scroll(delta, x, y),
            NotchView::Notifications => s.notifications.scroll(delta),
            NotchView::Notes => {
                s.notes
                    .scroll(&self.config.note_text, self.config.note_style, delta < 0)
            }
            NotchView::Calendar => {
                let (x, _) = calendar::content_point(x, y);
                s.calendar
                    .scroll(x, delta < 0, &self.config.calendar_events);
            }
            _ => return,
        }
        self.draw_top(i);
    }

    unsafe fn tray(&mut self) {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, 1, wide("Umay Dock ayarları").as_ptr());
        if self.config.command_palette_enabled {
            AppendMenuW(menu, MF_STRING, 3, wide("Hızlı Komut Paleti · Alt+Space").as_ptr());
        }
        if self.config.winss_enabled {
            AppendMenuW(menu, MF_STRING, 4, wide("Ekran görüntüsü al · WinSS").as_ptr());
            AppendMenuW(menu, MF_STRING, 5, wide("Ekran görüntüsü ayarları").as_ptr());
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(
            menu,
            MF_STRING,
            2,
            wide("Çıkış · Windows çubuğunu geri getir").as_ptr(),
        );
        let mut pt: POINT = zeroed();
        GetCursorPos(&mut pt);
        SetForegroundWindow(self.controller);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            self.controller,
            null(),
        );
        DestroyMenu(menu);
        match cmd {
            1 => self.show_settings(),
            3 => self.palette.toggle(),
            4 => self.screenshot.capture(),
            5 => self.screenshot.settings(),
            2 => {
                PostMessageW(self.controller, WM_CLOSE, 0, 0);
            }
            _ => {}
        }
    }
    fn control_press(&self, hwnd: HWND) -> Option<(i32, i32)> {
        self.pressed_control
            .as_ref()
            .filter(|press| press.hwnd == hwnd)
            .map(|press| press.point)
    }

    unsafe fn redraw_control(&self, hwnd: HWND) {
        if hwnd == self.settings {
            if IsWindowVisible(hwnd) != 0 {
                self.draw_settings();
            }
        } else if hwnd == self.panel.hwnd {
            self.draw_panel();
        } else if let Some(i) = self
            .surfaces
            .iter()
            .position(|surface| surface.top == hwnd && surface.top_open)
        {
            self.draw_top(i);
        } else if let Some(i) = self
            .surfaces
            .iter()
            .position(|surface| surface.dock == hwnd && surface.dock_open)
        {
            self.draw_dock(i);
        }
    }

    unsafe fn press_control(&mut self, hwnd: HWND, x: i32, y: i32) {
        if hwnd != self.settings
            && hwnd != self.panel.hwnd
            && !self
                .surfaces
                .iter()
                .any(|surface| surface.top == hwnd || surface.dock == hwnd)
        {
            return;
        }
        let previous = self.pressed_control.replace(ControlPress {
            hwnd,
            point: (x, y),
            until: Instant::now() + std::time::Duration::from_millis(115),
        });
        if let Some(press) = previous.filter(|press| press.hwnd != hwnd) {
            self.redraw_control(press.hwnd);
        }
        self.redraw_control(hwnd);
    }

    unsafe fn expire_control_press(&mut self) {
        if self
            .pressed_control
            .as_ref()
            .is_some_and(|press| Instant::now() >= press.until)
        {
            let hwnd = self.pressed_control.take().unwrap().hwnd;
            self.redraw_control(hwnd);
        }
    }

    unsafe fn cleanup(&mut self) {
        self.palette.stop();
        self.screenshot.stop();
        self.stop_tray_receiver();
        self.win_start_hook = None;
        self.widgets.detach();
        self.preview.hide();
        restore_taskbars(&self.hidden_taskbars);
        self.workspace.restore();
        self.hidden_taskbars.clear();
        if !self.hook.is_null() {
            UnhookWinEvent(self.hook);
            self.hook = null_mut();
        }
        let mut n: NOTIFYICONDATAW = zeroed();
        n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        n.hWnd = self.controller;
        n.uID = 1;
        Shell_NotifyIconW(NIM_DELETE, &n);
        UnregisterHotKey(self.controller, 1);
        self.config.save();
    }
}
fn shorten(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!("{}…", s.chars().take(n - 1).collect::<String>())
    } else {
        s.into()
    }
}
fn media_time(t: i64) -> String {
    let sec = t.max(0) / 10_000_000;
    format!("{}:{:02}", sec / 60, sec % 60)
}
unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // A COM call can dispatch a nested WM_CLOSE while the app is already borrowed.
    // Request normal shutdown without letting DefWindowProc destroy the controller.
    if msg == WM_CLOSE && !CONTROLLER_WINDOW.is_null() && hwnd == CONTROLLER_WINDOW {
        PostQuitMessage(0);
        return 0;
    }
    if msg == start_key::OPEN_START && hwnd == CONTROLLER_WINDOW && BUSY && !APP.is_null() {
        DEFERRED_WIN_START.fetch_xor(true, Ordering::Relaxed);
        return 0;
    }
    if APP.is_null() || BUSY {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    if hwnd == (*APP).settings
        && ((msg == WM_NCLBUTTONDOWN && wp == HTCAPTION as usize)
            || (msg == WM_SYSCOMMAND && wp & 0xfff0 == SC_MOVE as usize))
    {
        // The native drag loop dispatches position updates before returning.
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    BUSY = true;
    let _dispatch = DispatchGuard;
    let app = &mut *APP;
    match msg {
        WM_WINDOWPOSCHANGED if hwnd == app.settings => {
            let position = &*(lp as *const WINDOWPOS);
            if app.settings_open && position.flags & SWP_NOMOVE == 0 {
                app.settings_window_moved(position.x, position.y);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        pip::RESULT if hwnd == app.controller => {
            app.open_pip_notice((lp as usize) / 2, wp as HWND, lp & 1 != 0);
            0
        }
        WM_TIMER => {
            if hwnd == app.controller {
                if wp == 3 {
                    app.animate_visibility();
                } else if wp == 2 {
                    app.animate();
                } else {
                    app.tick(false);
                    if DEFERRED_WIN_START.swap(false, Ordering::Relaxed) {
                        app.open_start_with_key();
                    }
                    app.update_tick();
                    app.poll_display_preview();
                    app.pulse_panel_caret();
                    app.expire_control_press();
                    app.palette.poll();
                    app.screenshot.poll();
                }
            }
            0
        }
        WORKSPACE_CHECK => {
            app.workspace_check();
            0
        }
        FOREGROUND => {
            app.tick(true);
            0
        }
        taskbar_widgets::LOCATION_CHANGED if hwnd == app.controller => {
            app.taskbar_widget_moved(wp as HWND);
            0
        }
        WM_SETTINGCHANGE if wp == SPI_SETWORKAREA as usize => 0,
        WM_DWMCOLORIZATIONCOLORCHANGED | WM_SETTINGCHANGE => {
            if hwnd == app.controller {
                app.refresh_system_theme();
            }
            0
        }
        RUNNING_CHECK => {
            app.running_check();
            0
        }
        ACTIVATION_CHECK => {
            app.preview.check_activate(wp as HWND);
            0
        }
        PREVIEW_CHECK => {
            app.preview_check();
            0
        }
        SETTINGS_SCROLL_RENDER if hwnd == app.settings => {
            app.settings_adwaita_flush_scroll();
            0
        }
        WM_MOUSEWHEEL => {
            if hwnd == app.settings && app.settings_adwaita_wheel((wp >> 16) as i16) {
                return 0;
            }
            if hwnd == app.panel.hwnd {
                app.panel_scroll((wp >> 16) as i16);
                return 0;
            }
            if app.preview.owns(hwnd) {
                app.preview.wheel(((wp >> 16) & 0xffff) as i16);
            }
            app.notch_scroll(hwnd, lp, (wp >> 16) as i16);
            if hwnd == app.settings && app.page == 3 {
                let delta = ((wp >> 16) & 0xffff) as i16;
                if delta < 0 {
                    app.app_scroll = (app.app_scroll + 1).min(
                        app.pins
                            .iter()
                            .filter(|p| !p.transient)
                            .count()
                            .saturating_sub(7),
                    );
                } else {
                    app.app_scroll = app.app_scroll.saturating_sub(1);
                }
                app.draw_settings();
            }
            if hwnd == app.settings && app.page == taskbar_widgets::PAGE {
                let delta = (wp >> 16) as i16;
                app.scroll_taskbar_widgets(delta);
            }
            0
        }
        WM_DROPFILES => {
            let drop = wp as HDROP;
            let count = DragQueryFileW(drop, u32::MAX, null_mut(), 0).min(48);
            let mut files = Vec::new();
            for n in 0..count {
                let len = DragQueryFileW(drop, n, null_mut(), 0);
                let mut path = vec![0u16; len as usize + 1];
                let copied = DragQueryFileW(drop, n, path.as_mut_ptr(), len + 1);
                if copied != 0 {
                    files.push(String::from_utf16_lossy(&path[..copied as usize]));
                }
            }
            DragFinish(drop);
            if hwnd == app.panel.hwnd {
                app.receive_start_pins(
                    files.into_iter().map(drop_target::DropItem::File).collect(),
                );
            } else {
                for path in files {
                    app.add_pin(path);
                }
            }
            0
        }
        DROP_ITEMS => {
            let items = Box::from_raw(lp as *mut Vec<drop_target::DropItem>);
            match wp {
                drop_target::SHELF => {
                    app.receive_shelf_files(*items);
                    return 0;
                }
                drop_target::START => {
                    app.receive_start_pins(*items);
                    return 0;
                }
                _ => {}
            }
            for item in *items {
                match item {
                    drop_target::DropItem::File(path) => app.add_pin(path),
                    drop_target::DropItem::Shell(item) => {
                        if let Some(path) = drop_target::persist_shell(&item) {
                            app.add_pin(path);
                        }
                    }
                }
            }
            0
        }
        file_shelf::HOVER_DROP if hwnd == app.controller => {
            app.shelf_drop_state(wp != 0);
            0
        }
        WM_DISPLAYCHANGE => {
            if hwnd == app.controller {
                app.sync_display_surfaces();
                if app.page == 0 {app.refresh_display_cache();}
                if IsWindowVisible(app.settings) != 0 {
                    app.show_settings();
                }
            }
            0
        }
        WM_HOTKEY if hwnd == app.controller && wp == 1 => {
            app.show_settings();
            0
        }
        start_key::OPEN_START if hwnd == app.controller => {
            app.open_start_with_key();
            0
        }
        start_key::LAUNCH_HELPER if hwnd == app.controller => {
            app.launch_win_helper(wp == 1);
            0
        }

        WM_SETCURSOR if hwnd == app.panel.hwnd && app.panel_text_cursor() => 1,
        WM_SETCURSOR if hwnd == app.settings && app.settings_search_cursor() => 1,
        TRAY => {
            match lp as u32 {
                WM_RBUTTONUP => app.tray(),
                WM_LBUTTONUP => app.show_settings(),
                NIN_BALLOONUSERCLICK if app.calendar_notice => {
                    app.calendar_notice = false;
                    if let Some(monitor) = app
                        .surfaces
                        .iter()
                        .position(|s| s.monitor.primary)
                        .or_else(|| (!app.surfaces.is_empty()).then_some(0))
                    {
                        app.select_notch_tab(monitor, Some(NotchView::Calendar));
                    }
                }
                NIN_BALLOONUSERCLICK => {
                    app.settings_jump(6, None);
                    app.show_settings();
                }
                _ => {}
            }
            0
        }
        WM_LBUTTONDOWN if hwnd == app.panel.start_context_hwnd => 0,
        WM_LBUTTONDOWN => {
            app.close_start_context(false);
            let px = (lp as u32 & 0xffff) as i16 as f32;
            let py = ((lp as u32 >> 16) & 0xffff) as i16 as f32;
            app.press_control(hwnd, px as i32, py as i32);
            if hwnd == app.shelf.hwnd {
                app.press_shelf(px as i32, py as i32);
            } else if hwnd == app.panel.hwnd {
                let scale = app.panel.scale();
                if !app.start_press(px / scale, py / scale) {
                    app.panel_click(px / scale, py / scale);
                }
            } else if app.preview.owns(hwnd) {
                app.preview.click(px, py);
            } else if hwnd == app.settings {
                app.settings_click(px / app.settings_scale, py / app.settings_scale);
            } else if let Some(i) = app.surfaces.iter().position(|s| s.dock == hwnd) {
                app.press_dock(i, hwnd, px, py);
            } else if let Some(i) = app.surfaces.iter().position(|s| s.top == hwnd) {
                app.top_click(
                    i,
                    px / app.surfaces[i].monitor.scale,
                    py / app.surfaces[i].monitor.scale,
                );
            }
            0
        }
        WM_MOUSEMOVE if hwnd == app.panel.start_context_hwnd => {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut track);
            app.start_context_hover(lp as i16 as f32, (lp >> 16) as i16 as f32);
            0
        }
        WM_MOUSEMOVE => {
            if app.drag_note_selection(hwnd, lp as i16 as f32, (lp >> 16) as i16 as f32, false) {
                return 0;
            }
            if hwnd == app.shelf.hwnd {
                app.move_shelf(lp as i16 as i32, (lp >> 16) as i16 as i32);
                return 0;
            }
            app.move_dock_press(hwnd, lp as i16 as f32, (lp >> 16) as i16 as f32);
            app.notch_volume_move(hwnd, lp as i16 as f32);
            if hwnd == app.panel.hwnd {
                let x = lp as i16 as f32 / app.panel.scale();
                let y = (lp >> 16) as i16 as f32 / app.panel.scale();
                app.tray_move(x, y);
                app.panel_move(x, y);
                app.mixer_move(x);
            }
            if hwnd == app.settings {
                let x = (lp as u32 & 0xffff) as i16 as f32 / app.settings_scale;
                let y = ((lp as u32 >> 16) & 0xffff) as i16 as f32 / app.settings_scale;
                if app.move_display_drag(x,y) {
                    return 0;
                } else if app.slider != 0 {
                    app.slide(x);
                } else {
                    app.settings_adwaita_hover(x, y);
                }
            }
            0
        }
        windows::Win32::UI::Controls::WM_MOUSELEAVE if hwnd == app.panel.start_context_hwnd => {
            app.start_context_hover(-1., -1.);
            0
        }
        windows::Win32::UI::Controls::WM_MOUSELEAVE if hwnd == app.panel.hwnd => {
            app.panel_mouse_leave();
            0
        }
        WM_LBUTTONUP if hwnd == app.panel.start_context_hwnd => {
            app.start_context_click(lp as i16 as f32, (lp >> 16) as i16 as f32);
            0
        }
        WM_LBUTTONUP => {
            if hwnd == app.settings && app.end_display_drag(
                (lp as i16 as f32)/app.settings_scale,
                ((lp >> 16) as i16 as f32)/app.settings_scale) {
                return 0;
            }
            if app.drag_note_selection(hwnd, lp as i16 as f32, (lp >> 16) as i16 as f32, true) {
                return 0;
            }
            if hwnd == app.shelf.hwnd {
                app.cancel_shelf_press();
                return 0;
            }
            if app.release_dock(hwnd, lp as i16 as f32, (lp >> 16) as i16 as f32) {
                return 0;
            }
            app.notch_volume_move(hwnd, lp as i16 as f32);
            app.notch_volume.end_drag(hwnd);
            if hwnd == app.panel.hwnd {
                let x = lp as i16 as f32 / app.panel.scale();
                let y = (lp >> 16) as i16 as f32 / app.panel.scale();
                app.power_release(x, y);
                app.tray_release(x, y);
                app.start_release(x, y);
                app.mixer_release(x);
            }
            if app.slider != 0 {
                app.slider = 0;
                ReleaseCapture();
                app.config.save();
            }
            0
        }
        WM_RBUTTONUP if hwnd == app.panel.start_context_hwnd => 0,
        WM_RBUTTONUP => {
            app.close_start_context(false);
            let x = lp as i16 as f32;
            let y = (lp >> 16) as i16 as f32;
            const MK_SHIFT: usize = 0x0004;
            let shift = wp & MK_SHIFT != 0;
            if hwnd == app.panel.hwnd {
                app.tray_right_click(x / app.panel.scale(), y / app.panel.scale(), shift);
                app.start_right_click(x / app.panel.scale(), y / app.panel.scale());
            } else if let Some(i) = app.surfaces.iter().position(|s| s.top == hwnd) {
                let scale = app.surfaces[i].monitor.scale;
                let input = if shift {
                    panels::TrayPinInput::Unpin
                } else {
                    panels::TrayPinInput::Context
                };
                if !app.click_tray_pin(i, x / scale, y / scale, input) {
                    app.show_settings();
                }
            } else if let Some(i) = app.surfaces.iter().position(|s| s.dock == hwnd) {
                app.dock_right_click(i, x, y);
            } else if hwnd != app.settings {
                app.show_settings();
            }
            0
        }
        WM_CAPTURECHANGED if app.notes_surface(hwnd).is_some() => {
            if let Some(i) = app.notes_surface(hwnd) {
                app.surfaces[i].notes.end_selection();
            }
            0
        }
        WM_CAPTURECHANGED if hwnd == app.settings => {
            app.cancel_display_drag();
            if app.slider != 0 {
                app.slider = 0;
                app.config.save();
                app.draw_settings();
            }
            0
        }
        WM_CAPTURECHANGED if hwnd == app.panel.hwnd => {
            app.cancel_tray_drag();
            app.cancel_start_drag();
            app.cancel_mixer_drag();
            0
        }
        WM_CAPTURECHANGED if hwnd == app.shelf.hwnd => {
            app.cancel_shelf_press();
            0
        }
        WM_CAPTURECHANGED
            if app
                .dock_press
                .as_ref()
                .is_some_and(|press| press.hwnd == hwnd) =>
        {
            app.cancel_dock_press();
            app.tick(true);
            0
        }
        WM_CAPTURECHANGED if app.notch_volume.dragging(hwnd) => {
            app.notch_volume.end_drag(hwnd);
            0
        }
        WM_KEYDOWN => {
            if hwnd == app.settings && app.display_pending.is_some() {
                if wp == VK_RETURN as usize {
                    app.confirm_display_change(true);
                } else if wp == VK_ESCAPE as usize {
                    app.confirm_display_change(false);
                }
                // Keep shortcuts/search from getting behind the confirmation.
                return 0;
            }
            if hwnd == app.settings && app.settings_display_editor_key(wp as u16) {
                return 0;
            }
            if hwnd == app.panel.hwnd
                && wp == VK_RETURN as usize
                && matches!(app.panel.open, Some((_, panels::Kind::PipNotice)))
            {
                if lp & (1 << 30) == 0 {
                    app.install_pip_extension();
                }
                return 0;
            }
            if (hwnd == app.panel.start_context_hwnd || hwnd == app.panel.hwnd)
                && app.start_context_key(wp as u16)
            {
                return 0;
            }
            if hwnd == app.panel.hwnd && app.start_group_rename_key(wp as u16) {
                return 0;
            }
            if hwnd == app.panel.hwnd && app.power_key(wp as u16, lp & (1 << 30) != 0) {
                return 0;
            }
            if let Some(i) = app.calendar_surface(hwnd) {
                app.calendar_key(i, wp as u16, lp & (1 << 30) != 0);
                return 0;
            }
            if let Some(i) = app.notes_surface(hwnd) {
                if wp == VK_ESCAPE as usize {
                    app.select_notch_tab(i, None);
                } else {
                    let before = app.config.note_text.clone();
                    app.surfaces[i].notes.key(
                        hwnd,
                        &mut app.config.note_text,
                        app.config.note_style,
                        wp as u16,
                    );
                    app.note_dirty |= app.config.note_text != before;
                    app.draw_top(i);
                }
                return 0;
            }
            if hwnd == app.settings && app.settings_key(wp as u16) {
                return 0;
            }
            if wp == VK_ESCAPE as usize {
                if hwnd == app.panel.hwnd {
                    if !app.start_back() && !app.mixer_back() {
                        app.close_panel();
                    }
                } else if hwnd == app.settings {
                    app.hide_settings();
                } else if let Some(i) = app
                    .surfaces
                    .iter()
                    .position(|s| s.top == hwnd && s.expanded)
                {
                    app.select_notch_tab(i, None);
                }
            } else if hwnd == app.panel.hwnd
                && !app.search_edit_key(wp as u16)
                && !app.start_key(wp as u16)
            {
                app.mixer_key(wp as u16);
            }
            0
        }
        WM_CHAR if hwnd == app.panel.hwnd => {
            app.panel_char(wp);
            0
        }
        WM_CHAR if hwnd == app.settings => {
            app.settings_char(wp);
            0
        }
        WM_CHAR => {
            if let Some(i) = app.calendar_surface(hwnd) {
                if app.surfaces[i].calendar.character(wp) {
                    app.draw_top(i);
                }
            } else if let Some(i) = app.notes_surface(hwnd) {
                let before = app.config.note_text.clone();
                app.surfaces[i].notes.character(
                    &mut app.config.note_text,
                    app.config.note_style,
                    wp,
                );
                app.note_dirty |= app.config.note_text != before;
                app.draw_top(i);
            }
            0
        }
        WM_CLOSE => {
            if hwnd == app.settings {
                app.hide_settings();
            }
            0
        }
        WM_QUERYENDSESSION => 1,
        WM_ENDSESSION if hwnd == app.controller && wp != 0 => {
            app.cleanup();
            PostQuitMessage(0);
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            if hwnd == app.preview.hwnd {
                app.preview.paint(dc);
            }
            EndPaint(hwnd, &ps);
            0
        }
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
fn dock_data_dir() -> PathBuf {
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default());
    let current = local.join("UmayDock");
    // Preserve existing preferences and companion data on upgrade.
    if !current.exists() {
        let legacy = local.join("KenarAlpha");
        if legacy.is_dir() && std::fs::rename(&legacy, &current).is_err() && !current.exists() {
            return legacy;
        }
    }
    current
}
unsafe fn find_dock_controller() -> HWND {
    let class = wide("UmayDockWindow");
    let current = FindWindowW(class.as_ptr(), wide("Umay Dock Controller").as_ptr());
    if current.is_null() {
        FindWindowW(wide("KenarAlphaWindow").as_ptr(), wide("Umay Dock Controller").as_ptr())
    } else {
        current
    }
}

fn main() {
    let launch_started = Instant::now();
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let args: Vec<String> = std::env::args().collect();
        if args.get(1).is_some_and(|arg| arg == "--command-palette") {
            let _ = command_palette::run();
            return;
        }
        if let Some(winss_arg) = args.get(1).and_then(|arg| arg.strip_prefix("--winss-")) {
            let first = format!("--{winss_arg}");
            let remaining = std::iter::once(first).chain(args.iter().skip(2).cloned());
            let _ = winss::run_command(remaining);
            return;
        }
        if args.get(1).is_some_and(|arg| arg.starts_with("--veloapp-")) {
            updates::run(false);
            return;
        }
        if args.get(1).is_some_and(|s| s == "--running-check") {
            let h = find_dock_controller();
            if !h.is_null() {
                PostMessageW(h, RUNNING_CHECK, 0, 0);
            }
            return;
        }
        if args.get(1).is_some_and(|s| s == "--activation-check") {
            if let Some(source) = args.get(2).and_then(|s| s.parse::<usize>().ok()) {
                let controller = find_dock_controller();
                if !controller.is_null() {
                    PostMessageW(controller, ACTIVATION_CHECK, source, 0);
                }
            }
            return;
        }
        if args.get(1).is_some_and(|s| s == "--workspace-report") {
            if let Some(path) = args.get(2) {
                workspace::report(std::path::Path::new(path));
            }
            return;
        }
        if args.get(1).is_some_and(|s| s == "--preview-check") {
            let h = find_dock_controller();
            if !h.is_null() {
                PostMessageW(h, PREVIEW_CHECK, 0, 0);
            }
            return;
        }
        if args.get(1).is_some_and(|s| s == "--workspace-check") {
            let hwnd = find_dock_controller();
            if !hwnd.is_null() {
                PostMessageW(hwnd, WORKSPACE_CHECK, 0, 0);
            }
            return;
        }
        if args.get(1).is_some_and(|s| s == "--watch") {
            watchdog(&args);
            return;
        }
        if args.get(1).is_some_and(|s| s == "--quit") {
            let h = find_dock_controller();
            if !h.is_null() {
                PostMessageW(h, WM_CLOSE, 0, 0);
            }
            return;
        }
        // The one-file elevated Win helper: this mode is reached only after
        // an explicit Windows UAC approval of this very same executable.
        // It exits without touching the normal Dock single-instance mutex.
        if args.get(1).is_some_and(|s| s == "--win-key-helper") {
            if let Some(pid) = args.get(2).and_then(|s| s.parse::<u32>().ok()) {
                if pid != 0 {
                    win_key_helper::run(pid);
                }
            }
            return;
        }
        if args.get(1).is_some_and(|s| s == "--render-check") {
            diagnostics::run(
                args.get(2)
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("preview")),
            );
            return;
        }
        let startup = args.iter().any(|arg| arg == "--startup");
        let preview = args.iter().any(|arg| arg == "--installer-preview");
        let background = startup || preview || args.iter().any(|arg| arg == "--background");
        let mutex = CreateMutexW(null(), 0, wide("Local\\UmayDock.SingleInstance").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS || !find_dock_controller().is_null() {
            let h = find_dock_controller();
            if !background && !h.is_null() {
                PostMessageW(h, WM_HOTKEY, 1, 0);
            }
            return;
        }
        let mut config = Config::load();
        if startup && !preview && !config.autostart {
            return;
        }
        let installer_appearance = if preview {
            let Some(appearance) = installer_appearance::Preview::start(&mut config) else {
                return;
            };
            Some(appearance)
        } else {
            None
        };
        updates::run(config.auto_update);
        let updater = updates::Updater::new();
        if config.autostart && !startup && !preview {
            autostart::set(true);
        }
        workspace::recover_stale();
        let mut token = 0;
        let mut gdip: GdiplusStartupInput = zeroed();
        gdip.GdiplusVersion = 1;
        if GdiplusStartup(&mut token, &gdip, null_mut()) != 0 {
            return;
        }
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = GetModuleHandleW(null());
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        let icon_resource = APP_ICON_RESOURCE as *const u16;
        let app_icon = LoadIconW(wc.hInstance, icon_resource);
        wc.hIcon = app_icon;
        let small_icon = LoadImageW(
            wc.hInstance,
            icon_resource,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_SHARED,
        );
        let class = wide("UmayDockWindow");
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let controller = window("Umay Dock Controller", false, false);
        CONTROLLER_WINDOW = controller;
        let settings = window("Umay Dock · Ayarlar", true, true);
        SendMessageW(settings, WM_SETICON, ICON_BIG as usize, app_icon as LPARAM);
        SendMessageW(
            settings,
            WM_SETICON,
            ICON_SMALL as usize,
            small_icon as LPARAM,
        );
        let ole_initialized = windows::Win32::System::Ole::OleInitialize(None).is_ok();
        let (media_rx, media_commands) = media::start(config.media_priority);
        let pins = apps::load(&config.pins);
        DragAcceptFiles(settings, 1);
        drop_target::register(settings, controller);
        let mut app = Box::new(App {
            panel: panels::Panel::new(window("Umay Dock · Panel", true, true)),
            controller,
            settings,
            palette: palette_host::PaletteHost::new(config.command_palette_enabled),
            screenshot: winss_host::WinSsHost::new(config.winss_enabled),
            preview: previews::Preview::new(window(
                "Umay Dock · Pencere önizlemeleri",
                false,
                false,
            )),
            logo: Artwork::icon(include_bytes!("../assets/umay-dock-logo.png")),
            surfaces: Vec::new(),
            pins,
            running: running::State::default(),
            config,
            selected: 0,
            settings_scale: 1.,
            settings_pos: POINT { x: 200, y: 150 },
            settings_reveal: reveal::Reveal::default(),
            settings_open: false,
            settings_frame: std::cell::RefCell::default(),
            settings_backdrop: std::cell::RefCell::default(),
            settings_hover_targets: std::cell::RefCell::default(),
            display_cache: settings::DisplayCache::default(),
            display_pending: None,
            display_status: String::new(),
            display_probe_due: Instant::now()+std::time::Duration::from_secs(4),
            display_overlays: Vec::new(),
            display_overlay_font: null_mut(),
            display_overlays_until: None,
            clock: String::new(),
            status: status::Status::read(),
            last_clock_tick: None,
            calendar_notice: false,
            note_dirty: false,
            hook: null_mut(),
            hidden_taskbars: Vec::new(),
            guard_started: false,
            playing: false,
            slider: 0,
            media: media::Media::default(),
            media_rx,
            media_commands,
            notch_volume: mixer::NotchVolume::default(),
            artwork: None,
            media_received: Instant::now(),
            media_play_started: Instant::now(),
            dancer: dancer::Dancer::default(),
            weather: weather::State::default(),
            started: Instant::now(),
            animation_timer: false,
            visibility_timer: false,
            page: settings::QUICK,
            settings_nav: settings::Navigation::default(),
            updater,
            widgets: taskbar_widgets::Widgets::default(),
            maximized: running::MaximizedState::default(),
            app_scroll: 0,
            last_second: 0,
            installer_appearance,
            usage_dirty: false,
            render_dir: None,
            workspace: workspace::Workspace::capture(),
            frost: frost::Frost::default(),
            dock_press: None,
            win_start_hook: None,
            win_helper: start_key::HelperLink::new(GetCurrentProcessId()),
            pressed_control: None,
            shelf: file_shelf::Shelf::new(controller),
        });
        APP = &mut *app;
        if args
            .iter()
            .any(|argument| argument == "--tray-receiver-test")
        {
            if let Err(error) = app.start_tray_receiver() {
                let message = format!("Deneysel tepsi alıcısı başlatılamadı. {error}");
                MessageBoxW(
                    controller,
                    wide(&message).as_ptr(),
                    wide("Umay Dock").as_ptr(),
                    MB_OK | MB_ICONWARNING,
                );
            }
        }
        app.setup_surfaces();
        if startup {
            let path = Config::path().with_file_name("startup.txt");
            if let Some(folder) = path.parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            let _ = std::fs::write(
                path,
                format!(
                    "Desktop panels initialized in {} ms. Windows taskbars managed: {}.\r\n",
                    launch_started.elapsed().as_millis(),
                    app.hidden_taskbars.len(),
                ),
            );
        }
        app.prepare_tray();
        app.configure_win_start();
        app.hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            null_mut(),
            Some(foreground_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        let mut ni: NOTIFYICONDATAW = zeroed();
        ni.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        ni.hWnd = controller;
        ni.uID = 1;
        ni.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        ni.uCallbackMessage = TRAY;
        ni.hIcon = if small_icon.is_null() {
            app_icon
        } else {
            small_icon
        };
        let tip = wide("Umay Dock · Ayarlar: Ctrl+Alt+K");
        ni.szTip[..tip.len()].copy_from_slice(&tip);
        Shell_NotifyIconW(NIM_ADD, &ni);
        RegisterHotKey(
            controller,
            1,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            b'K' as u32,
        );
        SetTimer(controller, 1, 40, None);
        app.request_tray_icons();
        app.prepare_start();
        if !background {
            app.show_settings();
        }
        BUSY = false;
        if let Some(preview) = &app.installer_appearance {
            preview.mark_ready();
        }
        let approval = preview && args.iter().any(|arg| arg == "--installer-win-key-approval");
        if approval {
            PostMessageW(controller, start_key::LAUNCH_HELPER, 1, 0);
        } else if !background && app.config.win_start && app.win_helper.is_some() {
            // Post to the normal message pump after initialisation rather than
            // requesting UAC while the Dock's windows are still being built.
            PostMessageW(controller, start_key::LAUNCH_HELPER, 0, 0);
        }
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        BUSY = true;
        app.cleanup();
        for s in &app.surfaces {
            drop_target::revoke(s.dock);
            DestroyWindow(s.top);
            DestroyWindow(s.dock);
            DestroyWindow(s.motion);
            DestroyWindow(s.wave);
        }
        drop_target::revoke(settings);
        drop_target::revoke(app.panel.hwnd);
        DestroyWindow(app.preview.frame);
        DestroyWindow(app.preview.hwnd);
        DestroyWindow(app.panel.hwnd);
        drop_target::revoke(app.shelf.hwnd);
        DestroyWindow(app.shelf.hwnd);
        DestroyWindow(settings);
        DestroyWindow(controller);
        for p in &app.pins {
            if !p.icon.is_null() {
                DestroyIcon(p.icon);
            }
        }
        APP = null_mut();
        CONTROLLER_WINDOW = null_mut();
        drop(app);
        settings::release_gnome_settings_artwork();
        GdiplusShutdown(token);
        if ole_initialized {
            windows::Win32::System::Ole::OleUninitialize();
        }
        if !mutex.is_null() {
            CloseHandle(mutex);
        }
    }
}
