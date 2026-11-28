use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const PAGE: usize = 7;
pub const ROWS: usize = 8;
pub const LOCATION_CHANGED: u32 = WM_APP + 18;

static WATCHED_WIDGET: AtomicUsize = AtomicUsize::new(0);
static CONTROLLER: AtomicUsize = AtomicUsize::new(0);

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
        && hwnd as usize == WATCHED_WIDGET.load(Ordering::Relaxed)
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
    hwnd: HWND,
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
}

struct Attached {
    widget: Widget,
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
    attached: Option<Attached>,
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
    pub fn active_name(&self) -> Option<&str> {
        self.attached
            .as_ref()
            .map(|active| active.widget.name.as_str())
    }

    pub unsafe fn refresh(&mut self) {
        let mut candidates = Vec::new();
        for parent in taskbars() {
            let mut scan = (parent, process(parent), Vec::<Widget>::new());
            EnumChildWindows(parent, Some(collect_widget), &mut scan as *mut _ as LPARAM);
            candidates.extend(scan.2);
        }
        candidates.sort_by(|a, b| a.name.cmp(&b.name));
        self.offset = self.offset.min(candidates.len().saturating_sub(ROWS));
        self.candidates = candidates;
    }

    unsafe fn attach(
        &mut self,
        widget: Widget,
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
            wide("KenarAlphaWindow").as_ptr(),
            wide("Kenar Taskbar Widget Host").as_ptr(),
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
        WATCHED_WIDGET.store(widget.hwnd as usize, Ordering::Relaxed);
        let location_hook = SetWinEventHook(
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_LOCATIONCHANGE,
            null_mut(),
            Some(widget_moved),
            widget.pid,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        self.attached = Some(Attached {
            widget,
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
        let Some(active) = &self.attached else {
            return true;
        };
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
        WATCHED_WIDGET.store(0, Ordering::Relaxed);
        if !active.location_hook.is_null() {
            UnhookWinEvent(active.location_hook);
        }
        DestroyWindow(active.host);
        self.attached = None;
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
            Some(_) if !self.widgets.detach() => "Mevcut bileşen Windows çubuğuna geri dönemedi.",
            Some((host, monitor_id)) => {
                let saved = Selection::from_widget(&widget, monitor_id);
                if self.widgets.attach(widget, host, monitor, self.controller) {
                    self.config.taskbar_widget = Some(saved);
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
        self.config.taskbar_widget = None;
        self.widgets.status = if self.config.save() {
            ""
        } else {
            "Bileşen seçimi kaydedilemedi."
        };
        self.widgets.refresh();
    }

    unsafe fn restore_taskbar_widget(&mut self, now: u64) {
        let Some(selection) = &self.config.taskbar_widget else {
            return;
        };
        if now < self.widgets.next_restore {
            return;
        }
        self.widgets.next_restore = now.saturating_add(2500);
        let previous = self.widgets.status;
        let surface = self
            .surfaces
            .iter()
            .enumerate()
            .find(|(i, surface)| surface.monitor.id == selection.monitor && self.prefs(*i).top)
            .map(|(_, surface)| surface);
        self.widgets.status = if let Some(surface) = surface {
            let monitor = MonitorFromRect(&surface.monitor.rect, MONITOR_DEFAULTTONULL);
            let host = surface.top;
            self.widgets.refresh();
            let mut matches: Vec<_> = self
                .widgets
                .candidates
                .iter()
                .filter_map(|widget| {
                    let rank = selection.match_rank(widget)?;
                    Some(((rank, widget.monitor() != monitor), widget))
                })
                .collect();
            matches.sort_unstable_by_key(|(rank, _)| *rank);
            match matches.as_slice() {
                [] => "Kayıtlı bileşenin açılması bekleniyor.",
                [(best, _), (second, _), ..] if best == second => {
                    "Birden fazla eşleşme var. Bileşeni listeden seç."
                }
                [(_, widget), ..] => {
                    let widget = (*widget).clone();
                    let native_monitor = widget.monitor();
                    let saved = Selection::from_widget(&widget, selection.monitor.clone());
                    if self
                        .widgets
                        .attach(widget, host, native_monitor, self.controller)
                    {
                        self.widgets.refresh();
                        if &saved != selection {
                            self.config.taskbar_widget = Some(saved);
                            if self.config.save() {
                                ""
                            } else {
                                "Bileşen bağlandı, ayar kaydedilemedi."
                            }
                        } else {
                            ""
                        }
                    } else {
                        "Bileşen yeniden bağlanıyor…"
                    }
                }
            }
        } else {
            "Kayıtlı bileşenin ekranı veya üst çubuğu kapalı."
        };
        if self.page == PAGE
            && IsWindowVisible(self.settings) != 0
            && (previous != self.widgets.status || self.widgets.attached.is_some())
        {
            self.draw_settings();
        }
    }

    pub unsafe fn taskbar_widget_moved(&mut self, widget: HWND) {
        if self
            .widgets
            .attached
            .as_ref()
            .is_some_and(|active| active.widget.hwnd == widget)
        {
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
        if self.widgets.attached.is_none() {
            self.restore_taskbar_widget(now);
        }
        if now < self.widgets.next_layout {
            return;
        }
        let Some(active) = &self.widgets.attached else {
            return;
        };
        self.widgets.next_layout = now.saturating_add(200);
        let child = active.widget.hwnd;
        if process(child) != active.widget.pid || GetParent(child) != active.host {
            self.widgets.detach();
            self.widgets.status = "Uygulama bileşeni yeniden oluşturmuş veya kapatmış olabilir.";
            self.widgets.refresh();
            if self.page == PAGE && IsWindowVisible(self.settings) != 0 {
                self.draw_settings();
            }
            return;
        }
        let Some((index, surface)) = self
            .surfaces
            .iter()
            .enumerate()
            .find(|(_, s)| s.top == active.top)
        else {
            return;
        };
        let prefs = self.prefs(index);
        if !prefs.top {
            self.widgets.detach();
            return;
        }
        if !surface.top_open {
            return;
        }
        let mut bounds: RECT = zeroed();
        if GetWindowRect(child, &mut bounds) == 0 {
            return;
        }
        let width = bounds.right - bounds.left;
        let height = bounds.bottom - bounds.top;
        let scale = surface.monitor.scale;
        let screen_width = (surface.monitor.rect.right - surface.monitor.rect.left) as f32 / scale;
        let center = hover::CenterControls::new(
            screen_width,
            self.config.bar_height,
            self.config.compact_scale,
            self.status.slots(),
        );
        let right = self.tray_pins_left_edge(screen_width) - 6.;
        let left = right - width as f32 / scale;
        let limit = center.right(prefs.notch) + 6.;
        let active = self.widgets.attached.as_mut().unwrap();
        if left < limit {
            if active.viewport.take().is_some() {
                ShowWindow(active.host, SW_HIDE);
            }
            return;
        }
        let x = (left * scale).round() as i32;
        let bar_height = (self.config.bar_height * scale).ceil() as i32;
        let y = (bar_height - height).div_euclid(2);
        let mut origin = POINT {
            x: bounds.left,
            y: bounds.top,
        };
        if ScreenToClient(active.host, &mut origin) == 0 {
            return;
        }
        let viewport = Viewport {
            offset: (x - origin.x, y - origin.y),
            size: ((origin.x + width).max(1), (origin.y + height).max(1)),
            clip: (
                origin.x,
                origin.y + (-y).max(0),
                origin.x + width,
                origin.y + height.min(bar_height - y),
            ),
        };
        if active.viewport.as_ref() == Some(&viewport) {
            return;
        }
        let (left, top, right, bottom) = viewport.clip;
        let region = CreateRectRgn(left, top, right, bottom);
        if region.is_null() {
            return;
        }
        if SetWindowRgn(active.host, region, 0) == 0 {
            DeleteObject(region);
            return;
        }
        if SetWindowPos(
            active.host,
            null_mut(),
            viewport.offset.0,
            viewport.offset.1,
            viewport.size.0,
            viewport.size.1,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
        ) != 0
        {
            active.viewport = Some(viewport);
        }
    }
}
