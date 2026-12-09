use super::*;
use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

pub const PAGE: usize = 7;
pub const ROWS: usize = 8;
pub const LOCATION_CHANGED: u32 = WM_APP + 18;

static CONTROLLER: AtomicUsize = AtomicUsize::new(0);
static WATCHED_WIDGETS: OnceLock<Mutex<HashSet<usize>>> = OnceLock::new();

fn watched_widgets() -> &'static Mutex<HashSet<usize>> {
    WATCHED_WIDGETS.get_or_init(|| Mutex::new(HashSet::new()))
}

unsafe extern "system" fn widget_moved(
    _: HWINEVENTHOOK,
    _: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if !hwnd.is_null()
        && watched_widgets().lock().is_ok_and(|windows| windows.contains(&(hwnd as usize)))
        && object == OBJID_WINDOW
        && child == 0
    {
        let controller = CONTROLLER.load(Ordering::Relaxed) as HWND;
        PostMessageW(controller, LOCATION_CHANGED, hwnd as usize, 0);
    }
}

impl Widget {
    pub unsafe fn monitor(&self) -> HMONITOR {
        MonitorFromWindow(self.parent, MONITOR_DEFAULTTONULL)
    }
}

#[derive(Clone)]
pub struct Widget {
    pub(super) hwnd: HWND,
    parent: HWND,
    pid: u32,
    app: Option<String>,
    app_id: Option<String>,
    class: String,
    pub name: String,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Selection {
    pub app: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    pub class: String,
    pub monitor: String,
    pub name: String,
}

impl Selection {
    fn from_widget(widget: &Widget, monitor: String) -> Self {
        Self {
            app: widget.app.clone(),
            app_id: widget.app_id.clone(),
            class: widget.class.clone(),
            monitor,
            name: widget.name.clone(),
        }
    }

    fn match_rank(&self, widget: &Widget) -> Option<u8> {
        let same_class = self.class == widget.class;
        let same_path = self.app.is_some() && self.app == widget.app;
        let same_id = self
            .app_id
            .as_deref()
            .zip(widget.app_id.as_deref())
            .is_some_and(|(saved, current)| saved.eq_ignore_ascii_case(current));
        let same_exe =
            self.app
                .as_deref()
                .zip(widget.app.as_deref())
                .is_some_and(|(saved, current)| {
                    std::path::Path::new(saved).file_name()
                        == std::path::Path::new(current).file_name()
                });
        match (same_class, same_path || same_id, same_exe) {
            (true, true, _) => Some(0),
            (false, true, _) => Some(1),
            (true, false, true) => Some(2),
            (true, false, false)
                if (self.app.is_none() || widget.app.is_none()) && self.name == widget.name =>
            {
                Some(3)
            }
            _ => None,
        }
    }
}

fn next_widget_left(right: f32, physical_width: i32, scale: f32, left_limit: f32) -> Option<f32> {
    if physical_width <= 0 || !scale.is_finite() || scale <= 0. {
        return None;
    }
    let left = right - physical_width as f32 / scale;
    (left >= left_limit).then_some(left)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_a_legacy_selection_after_the_widget_install_path_changes() {
        let saved: Selection = serde_json::from_str(
            r#"{"app":"c:\\old\\batteryhub.exe","class":"BatteryWidget","monitor":"display1","name":"batteryhub"}"#,
        )
        .unwrap();
        let mut widget = Widget {
            hwnd: null_mut(),
            parent: null_mut(),
            pid: 1,
            app: Some(r"c:\new\batteryhub.exe".into()),
            app_id: None,
            class: "BatteryWidget".into(),
            name: "batteryhub".into(),
        };
        assert_eq!(saved.match_rank(&widget), Some(2));
        widget.app = Some(r"c:\new\other.exe".into());
        assert_eq!(saved.match_rank(&widget), None);
    }

    #[test]
    fn legacy_single_widget_migrates_without_losing_new_multiple_selections() {
        let legacy = r#"{"taskbar_widget":{"app":"c:\\old\\battery.exe","class":"Battery","monitor":"display1","name":"Battery"}}"#;
        let mut config: Config = serde_json::from_str(legacy).unwrap();
        config.migrate_taskbar_widgets();
        assert_eq!(config.taskbar_widgets.len(), 1);
        assert_eq!(config.taskbar_widgets[0].name, "Battery");
        assert!(config.taskbar_widget.is_none());
        let mut second = config.taskbar_widgets[0].clone();
        second.name = "Weather".into();
        second.class = "WeatherWidget".into();
        config.taskbar_widgets.push(second);
        let saved = serde_json::to_string(&config).unwrap();
        assert!(!saved.contains("\"taskbar_widget\":"));
        let mut restored: Config = serde_json::from_str(&saved).unwrap();
        restored.migrate_taskbar_widgets();
        assert_eq!(restored.taskbar_widgets.len(), 2);
        assert_eq!(restored.taskbar_widgets[0].name, "Battery");
        assert_eq!(restored.taskbar_widgets[1].name, "Weather");
    }

    #[test]
    fn multiple_widgets_pack_without_overlapping_or_covering_center() {
        let mut right = 1000.;
        let limit = 300.;
        let mut positions = Vec::new();
        for width in [160, 120, 200] {
            let left = next_widget_left(right, width, 1.25, limit).unwrap();
            assert!(left >= limit);
            positions.push((left, right));
            right = left - 6.;
        }
        for pair in positions.windows(2) {
            assert!(pair[1].1 < pair[0].0);
        }
        assert_eq!(next_widget_left(360., 160, 1., limit), None);
        assert_eq!(next_widget_left(360., 0, 1., limit), None);
    }
}

struct Attached {
    widget: Widget,
    selection: Selection,
    top: HWND,
    host: HWND,
    origin: POINT,
    native_monitor: HMONITOR,
    viewport: Option<Viewport>,
    location_hook: HWINEVENTHOOK,
}

#[derive(PartialEq, Eq)]
struct Viewport {
    offset: (i32, i32),
    size: (i32, i32),
    clip: (i32, i32, i32, i32),
}

#[derive(Default)]
pub struct Widgets {
    pub candidates: Vec<Widget>,
    pub offset: usize,
    pub status: &'static str,
    attached: Vec<Attached>,
    next_layout: u64,
    next_restore: u64,
}

unsafe fn taskbars() -> Vec<HWND> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        let mut class = [0u16; 64];
        let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        if matches!(
            String::from_utf16_lossy(&class[..len]).as_str(),
            "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            (*(data as *mut Vec<HWND>)).push(hwnd);
        }
        1
    }
    let mut result: Vec<HWND> = Vec::new();
    EnumWindows(Some(collect), &mut result as *mut _ as LPARAM);
    result
}

unsafe fn process(hwnd: HWND) -> u32 {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    pid
}

unsafe extern "system" fn collect_widget(hwnd: HWND, data: LPARAM) -> BOOL {
    let (parent, shell_pid, entries) = &mut *(data as *mut (HWND, u32, Vec<Widget>));
    if GetParent(hwnd) != *parent {
        return 1;
    }
    let pid = process(hwnd);
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    let mut bounds: RECT = zeroed();
    if pid == 0
        || pid == *shell_pid
        || pid == GetCurrentProcessId()
        || style & (WS_CHILD | WS_VISIBLE) != (WS_CHILD | WS_VISIBLE)
        || GetWindowRect(hwnd, &mut bounds) == 0
        || bounds.right - bounds.left < 8
        || bounds.bottom - bounds.top < 8
    {
        return 1;
    }
    let mut class = [0u16; 128];
    let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
    let class = String::from_utf16_lossy(&class[..len]);
    if class.is_empty() {
        return 1;
    }
    let path = tray_icons::process_path(pid);
    let app = path.as_deref().map(|path| running::key(path, pid));
    let name = path
        .as_deref()
        .and_then(|path| {
            std::path::Path::new(path)
                .file_stem()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| class.clone());
    entries.push(Widget {
        hwnd,
        parent: *parent,
        pid,
        app,
        app_id: apps::process_app_id(pid),
        class,
        name,
    });
    1
}

impl Widgets {
    pub fn active_count(&self) -> usize {
        self.attached.len()
    }

    pub fn is_attached(&self, hwnd: HWND) -> bool {
        self.attached.iter().any(|active| active.widget.hwnd == hwnd)
    }

    pub unsafe fn refresh(&mut self) {
        // Show already-attached items too so clicking a checked row can remove
        // that one item without replacing any of the others.
        let mut candidates: Vec<_> = self.attached.iter().map(|a| a.widget.clone()).collect();
        for parent in taskbars() {
            let mut scan = (parent, process(parent), Vec::<Widget>::new());
            EnumChildWindows(parent, Some(collect_widget), &mut scan as *mut _ as LPARAM);
            candidates.extend(scan.2);
        }
        let mut seen = HashSet::new();
        candidates.retain(|widget| seen.insert(widget.hwnd as usize));
        candidates.sort_by(|a, b| a.name.cmp(&b.name));
        self.offset = self.offset.min(candidates.len().saturating_sub(ROWS));
        self.candidates = candidates;
    }

    unsafe fn attach(
        &mut self,
        widget: Widget,
        selection: Selection,
        top: HWND,
        monitor: HMONITOR,
        controller: HWND,
    ) -> bool {
        if process(widget.hwnd) != widget.pid || GetParent(widget.hwnd) != widget.parent {
            return false;
        }
        let mut bounds: RECT = zeroed();
        if GetWindowRect(widget.hwnd, &mut bounds) == 0 {
            return false;
        }
        let mut origin = POINT {
            x: bounds.left,
            y: bounds.top,
        };
        if ScreenToClient(widget.parent, &mut origin) == 0 {
            return false;
        }
        // Keep the widget's native client coordinates inside a movable, clipped host.
        // Some widgets reapply those coordinates when they repaint on hover.
        let host = CreateWindowExW(
            WS_EX_NOACTIVATE,
            wide("UmayDockWindow").as_ptr(),
            wide("Umay Taskbar Widget Host").as_ptr(),
            WS_CHILD | WS_CLIPCHILDREN,
            0,
            0,
            0,
            0,
            top,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if host.is_null() {
            return false;
        }
        SetParent(widget.hwnd, host);
        if GetParent(widget.hwnd) != host {
            DestroyWindow(host);
            return false;
        }
        SetWindowPos(
            widget.hwnd,
            null_mut(),
            origin.x,
            origin.y,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE,
        );
        CONTROLLER.store(controller as usize, Ordering::Relaxed);
        if let Ok(mut watched) = watched_widgets().lock() {
            watched.insert(widget.hwnd as usize);
        }
        let location_hook = SetWinEventHook(
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_LOCATIONCHANGE,
            null_mut(),
            Some(widget_moved),
            widget.pid,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        self.attached.push(Attached {
            widget,
            selection,
            top,
            host,
            origin,
            native_monitor: monitor,
            viewport: None,
            location_hook,
        });
        self.next_layout = 0;
        true
    }

    pub unsafe fn detach(&mut self) -> bool {
        let handles: Vec<_> = self.attached.iter().map(|active| active.widget.hwnd).collect();
        let mut all_restored = true;
        for hwnd in handles {
            all_restored &= self.detach_widget(hwnd);
        }
        all_restored
    }

    unsafe fn detach_widget(&mut self, hwnd: HWND) -> bool {
        let Some(index) = self.attached.iter().position(|active| active.widget.hwnd == hwnd) else {
            return true;
        };
        let active = &self.attached[index];
        let child = active.widget.hwnd;
        if process(child) == active.widget.pid && GetParent(child) == active.host {
            let old = active.widget.parent;
            let parent = if IsWindow(old) != 0 {
                old
            } else {
                taskbars()
                    .into_iter()
                    .find(|&bar| {
                        MonitorFromWindow(bar, MONITOR_DEFAULTTONULL) == active.native_monitor
                    })
                    .unwrap_or_default()
            };
            if parent.is_null() {
                return false;
            }
            SetParent(child, parent);
            if GetParent(child) != parent {
                return false;
            }
            SetWindowPos(
                child,
                null_mut(),
                active.origin.x,
                active.origin.y,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE,
            );
        }
        if let Ok(mut watched) = watched_widgets().lock() {
            watched.remove(&(active.widget.hwnd as usize));
        }
        if !active.location_hook.is_null() {
            UnhookWinEvent(active.location_hook);
        }
        DestroyWindow(active.host);
        self.attached.remove(index);
        self.next_restore = 0;
        true
    }
}

impl App {
    pub unsafe fn choose_taskbar_widget(&mut self, row: usize) {
        let Some(widget) = self
            .widgets
            .candidates
            .get(self.widgets.offset + row)
            .cloned()
        else {
            return;
        };
        if let Some(saved) = self.widgets.attached.iter()
            .find(|active| active.widget.hwnd == widget.hwnd)
            .map(|active| active.selection.clone())
        {
            self.widgets.status = if self.widgets.detach_widget(widget.hwnd) {
                self.config.taskbar_widgets.retain(|selection| selection != &saved);
                if self.config.save() { "" } else { "Bileşen kaldırıldı, ayar kaydedilemedi." }
            } else {
                "Bileşen Windows çubuğuna geri dönemedi."
            };
            self.widgets.refresh();
            self.layout_taskbar_widget(self.started.elapsed().as_millis() as u64);
            return;
        }
        let monitor = widget.monitor();
        let host = self
            .surfaces
            .iter()
            .enumerate()
            .find(|(index, surface)| {
                self.prefs(*index).top
                    && MonitorFromRect(&surface.monitor.rect, MONITOR_DEFAULTTONULL) == monitor
            })
            .map(|(_, surface)| (surface.top, surface.monitor.id.clone()));
        self.widgets.status = match host {
            None => "Bu ekranda Umay Dock üst panelini etkinleştir.",
            Some((host, monitor_id)) => {
                let saved = Selection::from_widget(&widget, monitor_id);
                if self.widgets.attach(widget, saved.clone(), host, monitor, self.controller) {
                    if !self.config.taskbar_widgets.contains(&saved) {
                        self.config.taskbar_widgets.push(saved);
                    }
                    if self.config.save() {
                        ""
                    } else {
                        "Bileşen taşındı, ayar kaydedilemedi."
                    }
                } else {
                    "Bu bileşen taşınamadı. Listeyi yenileyip tekrar dene."
                }
            }
        };
        self.widgets.refresh();
        self.layout_taskbar_widget(self.started.elapsed().as_millis() as u64);
    }

    pub unsafe fn clear_taskbar_widget(&mut self) {
        if !self.widgets.detach() {
            self.widgets.status = "Bileşen Windows çubuğuna geri dönemedi.";
            return;
        }
        self.config.taskbar_widgets.clear();
        self.widgets.status = if self.config.save() {
            ""
        } else {
            "Bileşen seçimi kaydedilemedi."
        };
        self.widgets.refresh();
    }

    unsafe fn restore_taskbar_widget(&mut self, now: u64) {
        if now < self.widgets.next_restore {
            return;
        }
        self.widgets.next_restore = now.saturating_add(2500);
        // With no saved or attached widgets, only the settings picker needs
        // the expensive cross-process taskbar child-window enumeration.
        // Opening the picker explicitly refreshes its candidates.
        if self.config.taskbar_widgets.is_empty()
            && self.widgets.attached.is_empty()
            && (self.page != PAGE || IsWindowVisible(self.settings) == 0)
        {
            return;
        }
        let previous = self.widgets.status;
        self.widgets.refresh();
        let mut changed = false;
        let selections = self.config.taskbar_widgets.clone();
        for (position, selection) in selections.iter().enumerate() {
            if self.widgets.attached.iter().any(|a| &a.selection == selection) {
                continue;
            }
            let Some(surface) = self
                .surfaces
                .iter()
                .enumerate()
                .find(|(i, surface)| surface.monitor.id == selection.monitor && self.prefs(*i).top)
                .map(|(_, surface)| surface)
            else {
                self.widgets.status = "Kayıtlı bileşenin ekranı veya üst çubuğu kapalı.";
                continue;
            };
            let monitor = MonitorFromRect(&surface.monitor.rect, MONITOR_DEFAULTTONULL);
            let host = surface.top;
            let mut matches: Vec<_> = self.widgets.candidates.iter()
                .filter(|widget| !self.widgets.is_attached(widget.hwnd))
                .filter_map(|widget| selection.match_rank(widget).map(|rank|
                    ((rank, widget.monitor() != monitor), widget)))
                .collect();
            matches.sort_unstable_by_key(|(rank, _)| *rank);
            if matches.is_empty() {
                self.widgets.status = "Kayıtlı bileşenlerden bazılarının açılması bekleniyor.";
                continue;
            }
            if matches.len() > 1 && matches[0].0 == matches[1].0 {
                self.widgets.status = "Birden fazla eşleşme var. Bileşeni listeden seç.";
                continue;
            }
            let widget = matches[0].1.clone();
            let native_monitor = widget.monitor();
            let saved = Selection::from_widget(&widget, selection.monitor.clone());
            if self.widgets.attach(widget, saved.clone(), host, native_monitor, self.controller) {
                if saved != *selection {
                    self.config.taskbar_widgets[position] = saved;
                    changed = true;
                }
                self.widgets.status = "";
            } else {
                self.widgets.status = "Bileşen yeniden bağlanıyor…";
            }
        }
        if changed && !self.config.save() {
            self.widgets.status = "Bileşenler bağlandı, ayarlar kaydedilemedi.";
        }
        self.widgets.refresh();
        if self.page == PAGE
            && IsWindowVisible(self.settings) != 0
            && (previous != self.widgets.status || !self.widgets.attached.is_empty())
        {
            self.draw_settings();
        }
    }

    pub unsafe fn taskbar_widget_moved(&mut self, widget: HWND) {
        if self.widgets.is_attached(widget) {
            self.widgets.next_layout = 0;
            self.layout_taskbar_widget(self.started.elapsed().as_millis() as u64);
        }
    }

    pub unsafe fn scroll_taskbar_widgets(&mut self, delta: i16) {
        let max = self.widgets.candidates.len().saturating_sub(ROWS);
        self.widgets.offset = if delta < 0 {
            (self.widgets.offset + 1).min(max)
        } else {
            self.widgets.offset.saturating_sub(1)
        };
        self.draw_settings();
    }

    pub unsafe fn layout_taskbar_widget(&mut self, now: u64) {
        self.restore_taskbar_widget(now);
        if now < self.widgets.next_layout {
            return;
        }
        self.widgets.next_layout = now.saturating_add(200);
        let stale: Vec<_> = self.widgets.attached.iter()
            .filter(|active| process(active.widget.hwnd) != active.widget.pid
                || GetParent(active.widget.hwnd) != active.host)
            .map(|active| active.widget.hwnd).collect();
        for hwnd in stale.iter().copied() {
            self.widgets.detach_widget(hwnd);
        }
        if !stale.is_empty() {
            self.widgets.status = "Bazı bileşenler yeniden oluşturulmuş veya kapatılmış olabilir.";
            self.widgets.refresh();
            if self.page == PAGE && IsWindowVisible(self.settings) != 0 {
                self.draw_settings();
            }
        }
        for surface_index in 0..self.surfaces.len() {
            let surface = &self.surfaces[surface_index];
            if !self.prefs(surface_index).top {
                let handles: Vec<_> = self.widgets.attached.iter()
                    .filter(|a| a.top == surface.top).map(|a| a.widget.hwnd).collect();
                for hwnd in handles {
                    self.widgets.detach_widget(hwnd);
                }
                continue;
            }
            if !surface.top_open { continue; }
            let top = surface.top;
            let scale = surface.monitor.scale;
            let screen_width = (surface.monitor.rect.right - surface.monitor.rect.left) as f32 / scale;
            let center = hover::CenterControls::new(
                screen_width, self.config.bar_height,
                self.config.compact_scale, self.status.slots(),
            );
            let limit = center.right(self.prefs(surface_index).notch) + 6.;
            let mut right = self.tray_pins_left_edge(screen_width) - 6.;
            let ordered: Vec<_> = self.config.taskbar_widgets.iter()
                .filter_map(|selection| self.widgets.attached.iter()
                    .position(|a| a.top == top && &a.selection == selection)).collect();
            for index in ordered {
                let active = &mut self.widgets.attached[index];
                let child = active.widget.hwnd;
                let mut bounds: RECT = zeroed();
                if GetWindowRect(child, &mut bounds) == 0 { continue; }
                let width = bounds.right - bounds.left;
                let height = bounds.bottom - bounds.top;
                if width <= 0 || height <= 0 { continue; }
                let Some(left) = next_widget_left(right, width, scale, limit) else {
                    if active.viewport.take().is_some() { ShowWindow(active.host, SW_HIDE); }
                    continue;
                };
                // Pack widgets from right to left with a fixed gap, while
                // preserving native interaction and per-widget clipping.
                right = left - 6.;
                let x = (left * scale).round() as i32;
                let bar_height = (self.config.bar_height * scale).ceil() as i32;
                let y = (bar_height - height).div_euclid(2);
                let mut origin = POINT { x: bounds.left, y: bounds.top };
                if ScreenToClient(active.host, &mut origin) == 0 { continue; }
                let viewport = Viewport {
                    offset: (x - origin.x, y - origin.y),
                    size: ((origin.x + width).max(1), (origin.y + height).max(1)),
                    clip: (
                        origin.x, origin.y + (-y).max(0),
                        origin.x + width, origin.y + height.min(bar_height - y),
                    ),
                };
                if active.viewport.as_ref() == Some(&viewport) { continue; }
                let (left, top, right, bottom) = viewport.clip;
                let region = CreateRectRgn(left, top, right, bottom);
                if region.is_null() { continue; }
                if SetWindowRgn(active.host, region, 0) == 0 {
                    DeleteObject(region);
                    continue;
                }
                if SetWindowPos(
                    active.host, null_mut(), viewport.offset.0, viewport.offset.1,
                    viewport.size.0, viewport.size.1,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
                ) != 0 {
                    active.viewport = Some(viewport);
                }
            }
        }
    }
}
