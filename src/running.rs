//! Open top-level application windows across the entire desktop, including minimized ones.
use super::*;
use std::path::Path;
use windows::Win32::{
    Foundation::HWND as WinHwnd,
    UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};

#[derive(Clone, PartialEq)]
pub struct OpenWindow {
    pub hwnd: HWND,
    pub path: String,
    pub key: String,
    pub app_id: Option<String>,
    pub hosted: bool,
    pub title: String,
}
pub fn key(path: &str, pid: u32) -> String {
    if path.is_empty() {
        return format!("pid:{pid}");
    }
    let normalized = path
        .trim_start_matches("\\\\?\\")
        .replace('/', "\\")
        .to_lowercase();
    let exe = Path::new(&normalized);
    let Some(parent) = exe.parent() else {
        return normalized;
    };
    if let Some(version) = parent
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("app-"))
    {
        if version.starts_with(|ch: char| ch.is_ascii_digit()) && version.contains('.') {
            if let (Some(root), Some(name)) = (parent.parent(), exe.file_name()) {
                return root.join(name).to_string_lossy().into_owned();
            }
        }
    }
    if exe
        .file_name()
        .is_some_and(|name| name == "steamwebhelper.exe")
    {
        let helper_root = parent
            .ancestors()
            .find(|path| path.file_name().is_some_and(|name| name == "bin"));
        if let Some(root) = helper_root.and_then(Path::parent) {
            let steam = root.join("steam.exe");
            if steam.is_file() {
                return steam.to_string_lossy().into_owned();
            }
        }
    }
    normalized
}

fn same_executable(
    pin_key: &str,
    pin_id: Option<&str>,
    window_key: &str,
    window_id: Option<&str>,
) -> bool {
    if pin_key != window_key {
        return false;
    }
    let web_app = |id: Option<&str>| id.is_some_and(|id| id.to_ascii_lowercase().contains("_crx_"));
    let packaged = |id: Option<&str>| id.is_some_and(|id| id.contains('!'));
    // Browsers can host dedicated web apps and packages can register different apps
    // backed by one binary. Those identities must remain distinct.
    !(web_app(pin_id) || web_app(window_id) || packaged(pin_id) && packaged(window_id))
}

#[cfg(test)]
mod tests {
    use super::{key, same_executable, window_key};

    #[test]
    fn explorer_windows_use_the_same_key_as_shell_shortcuts() {
        let expected = super::apps::explorer_key();
        assert_eq!(window_key("", 42, "CabinetWClass", None), expected);
        assert_eq!(
            window_key("", 42, "", Some("microsoft.windows.explorer")),
            expected
        );
        assert_eq!(window_key("", 42, "OtherClass", None), "pid:42");
    }

    #[test]
    fn versioned_exe_matches_its_launcher_within_the_same_installation() {
        let shortcut = r"C:\Apps\Discord\Discord.exe";
        assert_eq!(
            key(shortcut, 0),
            key(r"c:\apps\discord\app-1.0.9269\Discord.exe", 10)
        );
        assert_ne!(
            key(shortcut, 0),
            key(r"D:\Other\Discord\app-1.0.9269\Discord.exe", 11)
        );
        assert_ne!(
            key(shortcut, 0),
            key(r"C:\Apps\Discord\app-beta\Discord.exe", 12)
        );
    }

    #[test]
    fn same_executable_groups_alternate_window_ids_but_preserves_independent_apps() {
        assert!(same_executable(
            "app.exe",
            Some("Vendor.Launcher"),
            "app.exe",
            Some("Vendor.Window")
        ));
        assert!(!same_executable(
            "app.exe",
            Some("Vendor.Launcher"),
            "different/app.exe",
            None
        ));
        assert!(!same_executable(
            "chrome.exe",
            None,
            "chrome.exe",
            Some("Chrome._crx_xyz")
        ));
        assert!(!same_executable(
            "shared.exe",
            Some("Package!App1"),
            "shared.exe",
            Some("Package!App2")
        ));
    }
}

unsafe extern "system" fn hosted_app(hwnd: HWND, data: LPARAM) -> BOOL {
    let mut class = [0u16; 64];
    let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
    if String::from_utf16_lossy(&class[..len]) != "Windows.UI.Core.CoreWindow" {
        return 1;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 {
        return 1;
    }
    *(data as *mut u32) = pid;
    0
}
unsafe fn task_window(hwnd: HWND) -> Option<(String, u32)> {
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    if IsWindowVisible(hwnd) == 0
        || GetWindowTextLengthW(hwnd) == 0
        || ex & WS_EX_NOACTIVATE as isize != 0
        || ex & WS_EX_APPWINDOW as isize == 0
            && (ex & WS_EX_TOOLWINDOW as isize != 0 || !GetWindow(hwnd, GW_OWNER).is_null())
    {
        return None;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == GetCurrentProcessId() {
        return None;
    }
    let mut class = [0u16; 128];
    let n = GetClassNameW(hwnd, class.as_mut_ptr(), 128);
    let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
    if [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
    ]
    .contains(&class.as_str())
    {
        return None;
    }
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, &mut cloaked as *mut _ as _, 4);
    (cloaked == 0).then_some((class, pid))
}

pub unsafe fn maximized_monitors() -> Vec<HMONITOR> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        if IsZoomed(hwnd) == 0
            || IsIconic(hwnd) != 0
            || task_window(hwnd).is_none()
            || !workspace::fullscreen_monitor(hwnd).is_null()
        {
            return 1;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
        let monitors = &mut *(data as *mut Vec<HMONITOR>);
        if !monitor.is_null() && !monitors.contains(&monitor) {
            monitors.push(monitor);
        }
        1
    }
    let mut monitors = Vec::new();
    EnumWindows(Some(collect), &mut monitors as *mut _ as LPARAM);
    monitors
}

/// A maximized-window scan walks every top-level window. Keep foreground
/// changes immediate, but avoid doing the same scan on every 40 ms UI tick.
#[derive(Default)]
pub struct MaximizedState {
    last_scan: Option<u64>,
    monitors: Vec<HMONITOR>,
}

impl MaximizedState {
    fn scan_due(&self, now: u64, force: bool) -> bool {
        force || self.last_scan.is_none_or(|last| now.saturating_sub(last) >= 200)
    }

    pub unsafe fn refresh(&mut self, now: u64, force: bool) -> &[HMONITOR] {
        if self.scan_due(now, force) {
            self.last_scan = Some(now);
            self.monitors = maximized_monitors();
        }
        &self.monitors
    }
}

#[cfg(test)]
#[test]
fn maximized_scan_throttles_ui_ticks_but_honors_forced_refresh() {
    let mut state = MaximizedState::default();
    assert!(state.scan_due(0, false));
    state.last_scan = Some(1000);
    assert!(!state.scan_due(1040, false));
    assert!(!state.scan_due(1199, false));
    assert!(state.scan_due(1200, false));
    assert!(state.scan_due(1040, true));
}

pub unsafe fn minimize_on_monitor(monitor: HMONITOR) {
    unsafe extern "system" fn minimize(hwnd: HWND, target: LPARAM) -> BOOL {
        if IsIconic(hwnd) == 0
            && MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) == target as HMONITOR
            && task_window(hwnd).is_some()
        {
            ShowWindowAsync(hwnd, SW_MINIMIZE);
        }
        1
    }
    if !monitor.is_null() {
        EnumWindows(Some(minimize), monitor as LPARAM);
    }
}

unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
    let Some((class, pid)) = task_window(hwnd) else {
        return 1;
    };
    let list = &mut *(data as *mut Vec<OpenWindow>);
    let mut hosted_pid = 0u32;
    if class == "ApplicationFrameWindow" {
        EnumChildWindows(hwnd, Some(hosted_app), &mut hosted_pid as *mut _ as LPARAM);
    }
    let hosted = hosted_pid != 0 && hosted_pid != pid;
    let app_pid = if hosted { hosted_pid } else { pid };
    let path = tray_icons::process_path(app_pid).unwrap_or_default();
    let app_id = SHGetPropertyStoreForWindow::<IPropertyStore>(WinHwnd(hwnd))
        .ok()
        .and_then(|store| apps::store_app_id(&store))
        .or_else(|| apps::process_app_id(app_pid));
    let mut text = vec![0u16; GetWindowTextLengthW(hwnd) as usize + 1];
    let n = GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32);
    list.push(OpenWindow {
        hwnd,
        key: window_key(&path, app_pid, &class, app_id.as_deref()),
        app_id,
        hosted,
        path,
        title: String::from_utf16_lossy(&text[..n.max(0) as usize]),
    });
    1
}

fn window_key(path: &str, pid: u32, class: &str, app_id: Option<&str>) -> String {
    if apps::is_explorer_id(app_id)
        || path.is_empty() && matches!(class, "CabinetWClass" | "ExploreWClass")
    {
        apps::explorer_key()
    } else {
        key(path, pid)
    }
}
#[derive(Default)]
pub struct State {
    last_scan: Option<u64>,
    pub windows: Vec<OpenWindow>,
}
impl State {
    pub unsafe fn refresh(&mut self, now: u64, force: bool) -> bool {
        if !force
            && self
                .last_scan
                .is_some_and(|last| now.saturating_sub(last) < 750)
        {
            return false;
        }
        self.last_scan = Some(now);
        let mut next = Vec::new();
        EnumWindows(Some(collect), &mut next as *mut _ as isize);
        if next == self.windows {
            return false;
        }
        self.windows = next;
        true
    }
}
pub unsafe fn window_icon(hwnd: HWND) -> HICON {
    let mut icon = 0usize;
    SendMessageTimeoutW(
        hwnd,
        WM_GETICON,
        ICON_BIG as usize,
        0,
        SMTO_ABORTIFHUNG | SMTO_BLOCK,
        30,
        &mut icon,
    );
    if icon == 0 {
        icon = GetClassLongPtrW(hwnd, GCLP_HICON);
    }
    if icon == 0 {
        icon = GetClassLongPtrW(hwnd, GCLP_HICONSM);
    }
    if icon == 0 {
        null_mut()
    } else {
        CopyIcon(icon as HICON)
    }
}
impl App {
    pub unsafe fn sync_running_apps(&mut self, force: bool) -> bool {
        let changed = self
            .running
            .refresh(self.started.elapsed().as_millis() as u64, force);
        if !changed && !force {
            return false;
        }
        let list = &self.running.windows;
        let old_keys = self.pins.iter().map(|p| p.key.clone()).collect::<Vec<_>>();
        // Assign each window once while retaining pinned and temporary icon order.
        let mut next = std::mem::take(&mut self.pins);
        for pin in &mut next {
            pin.running.clear();
        }
        for window in list {
            let ids_match = |pin: &Pin| {
                pin.app_id
                    .as_deref()
                    .zip(window.app_id.as_deref())
                    .is_some_and(|(pin_id, window_id)| pin_id.eq_ignore_ascii_case(window_id))
            };
            let path_matches = |pin: &Pin| {
                same_executable(
                    &pin.key,
                    pin.app_id.as_deref(),
                    &window.key,
                    window.app_id.as_deref(),
                )
            };
            let matched = next
                .iter()
                .position(|pin| !pin.transient && ids_match(pin))
                .or_else(|| {
                    next.iter()
                        .position(|pin| !pin.transient && path_matches(pin))
                })
                .or_else(|| {
                    next.iter()
                        .position(|pin| pin.transient && (ids_match(pin) || path_matches(pin)))
                });
            if let Some(index) = matched {
                next[index].running.push(window.hwnd);
                continue;
            }
            let mut pin = apps::load(&[window.path.clone()]).pop().unwrap_or_else(|| {
                let icon = window_icon(window.hwnd);
                Pin {
                    icon_source: "window",
                    package_checked: false,
                    key: window.key.clone(),
                    app_id: window.app_id.clone(),
                    name: window.title.clone(),
                    target: window.path.clone(),
                    process: String::new(),
                    icon,
                    image: AppIcon::from_icon(icon),
                    transient: true,
                    running: Vec::new(),
                }
            });
            pin.transient = true;
            pin.key.clone_from(&window.key);
            pin.app_id.clone_from(&window.app_id);
            if window.hosted {
                pin.name.clone_from(&window.title);
            }
            pin.running.push(window.hwnd);
            next.push(pin);
        }
        next.retain(|pin| {
            let keep = !pin.transient || !pin.running.is_empty();
            if !keep && !pin.icon.is_null() {
                DestroyIcon(pin.icon);
            }
            keep
        });
        let new_keys = next.iter().map(|p| p.key.clone()).collect::<Vec<_>>();
        for pin in &mut next {
            if !pin.package_checked
                && !pin.running.is_empty()
                && !["shortcut", "shell-target"].contains(&pin.icon_source)
            {
                pin.package_checked = true;
                let app_id = list
                    .iter()
                    .find(|window| window.hwnd == pin.running[0])
                    .and_then(|window| window.app_id.as_deref());
                if let Some(icon) = app_id.and_then(|id| apps::app_id_icon(id)) {
                    if let Some(image) = AppIcon::from_icon(icon) {
                        if !pin.icon.is_null() {
                            DestroyIcon(pin.icon);
                        }
                        pin.icon = icon;
                        pin.image = Some(image);
                        pin.icon_source = "shell-package";
                    } else {
                        DestroyIcon(icon);
                    }
                }
            }
        }
        if old_keys != new_keys {
            self.cancel_dock_press();
            self.preview.hide();
        }
        self.pins = next;
        true
    }
    pub unsafe fn running_check(&mut self) {
        self.sync_running_apps(true);
        let report = serde_json::json!({"items":self.pins.iter().map(|p|serde_json::json!({"name":p.name,"key":p.key,"temporary":p.transient,"window_count":p.running.len(),"native_icon":!p.icon.is_null(),"icon_source":p.icon_source})).collect::<Vec<_>>(),"windows":self.running.windows.iter().map(|w|serde_json::json!({"handle":w.hwnd as usize,"path":w.path,"title":w.title,"key":w.key})).collect::<Vec<_>>(),"tray":self.tray_image_report(),"media":{"source":self.media.source,"title":self.media.title,"session":self.media.session,"playing":self.media.playing,"cover_bytes":self.media.cover.len(),"cover_color":self.artwork.as_ref().map(|image| image.color)}});
        let _ = std::fs::write(
            Config::path().with_file_name("running-check.json"),
            serde_json::to_vec_pretty(&report).unwrap_or_default(),
        );
        self.tick(true);
    }
}
