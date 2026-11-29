//! Temporary, per-monitor work areas. No registry/taskbar preference is changed.
use super::*;
use windows_sys::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
impl From<RECT> for Area {
    fn from(r: RECT) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}
impl From<Area> for RECT {
    fn from(r: Area) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}
impl Area {
    fn width(self) -> i32 {
        self.right - self.left
    }
    fn height(self) -> i32 {
        self.bottom - self.top
    }
}
#[derive(Clone, Serialize, Deserialize)]
struct Snapshot {
    id: String,
    monitor: Area,
    original: Area,
}
struct Record {
    snapshot: Snapshot,
    managed: bool,
    applied: Option<Area>,
}
#[derive(Serialize, Deserialize)]
struct Journal {
    monitors: Vec<Snapshot>,
    taskbars: Vec<usize>,
    pid: u32,
    boot_hint: u64,
}
pub struct Workspace {
    records: Vec<Record>,
    journal: PathBuf,
    pub guard_ready: bool,
    last_check: u64,
}

pub fn release_taskbar(mut work: Area, monitor: Area, bar: Area) -> Area {
    let wide = bar.width() > monitor.width() / 2;
    let tall = bar.height() > monitor.height() / 2;
    if wide
        && bar.top >= monitor.top + monitor.height() / 2
        && bar.bottom >= monitor.bottom - 2
        && bar.top <= monitor.bottom
    {
        // Only remove the native bar's own strip; preserve unrelated reserved areas.
        if (work.bottom - bar.top).abs() <= 4 {
            work.bottom = monitor.bottom;
        }
    } else if wide
        && bar.bottom <= monitor.top + monitor.height() / 2
        && bar.top <= monitor.top + 2
        && bar.bottom >= monitor.top
    {
        if (work.top - bar.bottom).abs() <= 4 {
            work.top = monitor.top;
        }
    } else if tall
        && bar.left >= monitor.left + monitor.width() / 2
        && bar.right >= monitor.right - 2
    {
        if (work.right - bar.left).abs() <= 4 {
            work.right = monitor.right;
        }
    } else if tall
        && bar.right <= monitor.left + monitor.width() / 2
        && bar.left <= monitor.left + 2
    {
        if (work.left - bar.right).abs() <= 4 {
            work.left = monitor.left;
        }
    }
    work
}
pub fn reserve_top(mut base: Area, height: i32) -> Area {
    base.top = (base.top + height.max(0)).min(base.bottom - 64);
    base
}

fn reserve_bottom(mut base: Area, monitor: Area, clearance: i32) -> Area {
    if clearance > 0 {
        let dock_top = monitor.bottom - clearance;
        base.bottom = base.bottom.min(dock_top.max(base.top + 64));
    }
    base
}

pub fn panel_clearance(bar: f32, dpi: f32, visible: bool) -> i32 {
    if visible {
        (bar * dpi).ceil() as i32
    } else {
        0
    }
}
fn same(a: Area, b: Area, t: i32) -> bool {
    (a.left - b.left).abs() <= t
        && (a.top - b.top).abs() <= t
        && (a.right - b.right).abs() <= t
        && (a.bottom - b.bottom).abs() <= t
}
unsafe fn current(id: &str) -> Option<(Area, Area)> {
    monitors()
        .into_iter()
        .find(|m| m.id == id)
        .map(|m| (m.rect.into(), m.work.into()))
}
unsafe fn set_area(area: Area) -> bool {
    let mut rect: RECT = area.into();
    if SystemParametersInfoW(SPI_SETWORKAREA, 0, &mut rect as *mut _ as _, 0) == 0 {
        return false;
    }
    desktop::sync(rect);
    true
}
unsafe fn visible_frame(hwnd: HWND) -> Area {
    let mut r: RECT = zeroed();
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS as u32,
        &mut r as *mut _ as _,
        size_of::<RECT>() as u32,
    ) != 0
        || r.right <= r.left
        || r.bottom <= r.top
    {
        GetWindowRect(hwnd, &mut r);
    }
    r.into()
}

pub unsafe fn fullscreen_monitor(hwnd: HWND) -> HMONITOR {
    if hwnd.is_null() || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
        return null_mut();
    }
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    if IsZoomed(hwnd) != 0 && (style & WS_CAPTION == WS_CAPTION || style & WS_THICKFRAME != 0) {
        return null_mut();
    }
    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    if monitor.is_null()
        || GetMonitorInfoW(monitor, &mut info) == 0
        || !same(visible_frame(hwnd), info.rcMonitor.into(), 2)
    {
        return null_mut();
    }
    monitor
}
pub(super) unsafe fn fit_window(hwnd: HWND, target: Area) {
    let mut raw: RECT = zeroed();
    GetWindowRect(hwnd, &mut raw);
    let raw = Area::from(raw);
    let frame = visible_frame(hwnd);
    if same(frame, target, 1) {
        return;
    }
    let l = (frame.left - raw.left).clamp(0, 32);
    let t = (frame.top - raw.top).clamp(0, 32);
    let r = (raw.right - frame.right).clamp(0, 32);
    let b = (raw.bottom - frame.bottom).clamp(0, 32);
    SetWindowPos(
        hwnd,
        null_mut(),
        target.left - l,
        target.top - t,
        target.width() + l + r,
        target.height() + t + b,
        SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS,
    );
}
struct FitRequest {
    monitor: Area,
    target: Option<Area>,
    windows: Vec<HWND>,
}
unsafe extern "system" fn fit_callback(hwnd: HWND, param: LPARAM) -> BOOL {
    let request = &mut *(param as *mut FitRequest);
    if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 || IsZoomed(hwnd) == 0 {
        return 1;
    }
    if !fullscreen_monitor(hwnd).is_null() {
        return 1;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == GetCurrentProcessId() {
        return 1;
    }
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, &mut cloaked as *mut _ as _, 4);
    if cloaked != 0 {
        return 1;
    }
    let handle = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(handle, &mut info);
    if Area::from(info.rcMonitor) == request.monitor {
        if let Some(target) = request.target {
            fit_window(hwnd, target);
        }
        request.windows.push(hwnd);
    }
    1
}
unsafe fn find_maximized(monitor: Area, target: Option<Area>) -> Vec<HWND> {
    let mut request = FitRequest {
        monitor,
        target,
        windows: Vec::new(),
    };
    EnumWindows(Some(fit_callback), &mut request as *mut _ as isize);
    request.windows
}
unsafe fn fit_maximized(monitor: Area, target: Area) -> Vec<HWND> {
    find_maximized(monitor, Some(target))
}
fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
unsafe fn boot_hint() -> u64 {
    unix_ms().saturating_sub(GetTickCount64())
}

impl Workspace {
    pub unsafe fn capture() -> Self {
        let records = monitors()
            .into_iter()
            .map(|m| Record {
                snapshot: Snapshot {
                    id: m.id,
                    monitor: m.rect.into(),
                    original: m.work.into(),
                },
                managed: false,
                applied: None,
            })
            .collect();
        let journal = Config::path()
            .parent()
            .unwrap()
            .join("recovery")
            .join(format!("workspace-{}.json", GetCurrentProcessId()));
        Self {
            records,
            journal,
            guard_ready: false,
            last_check: 0,
        }
    }
    unsafe fn reconcile(&mut self) {
        for m in monitors() {
            if let Some(record) = self.records.iter_mut().find(|r| r.snapshot.id == m.id) {
                if record.snapshot.monitor != Area::from(m.rect) {
                    record.snapshot.monitor = m.rect.into();
                    record.snapshot.original = m.work.into();
                    record.applied = None;
                }
            } else {
                self.records.push(Record {
                    snapshot: Snapshot {
                        id: m.id,
                        monitor: m.rect.into(),
                        original: m.work.into(),
                    },
                    managed: false,
                    applied: None,
                });
            }
        }
    }
    pub unsafe fn prepare(
        &mut self,
        surfaces: &[Surface],
        config: &Config,
        taskbars: &[HWND],
    ) -> bool {
        self.reconcile();
        for record in &mut self.records {
            let active = surfaces.iter().any(|s| {
                s.monitor.id == record.snapshot.id
                    && config
                        .monitors
                        .get(&s.monitor.id)
                        .is_some_and(|p| p.enabled && (p.top || p.dock))
            });
            if record.managed && !active {
                if let Some((monitor, work)) = current(&record.snapshot.id) {
                    if monitor == record.snapshot.monitor && work != record.snapshot.original {
                        set_area(record.snapshot.original);
                        fit_maximized(monitor, record.snapshot.original);
                    }
                }
                record.applied = None;
            }
            record.managed = active;
        }
        let journal = Journal {
            monitors: self
                .records
                .iter()
                .filter(|r| r.managed)
                .map(|r| r.snapshot.clone())
                .collect(),
            taskbars: taskbars.iter().map(|h| *h as usize).collect(),
            pid: GetCurrentProcessId(),
            boot_hint: boot_hint(),
        };
        if journal.monitors.is_empty() {
            if self.guard_ready {
                let _ = self.write_journal(&journal);
            }
            return true;
        }
        if !self.write_journal(&journal) {
            return false;
        }
        if !self.guard_ready {
            if let Ok(exe) = std::env::current_exe() {
                self.guard_ready = std::process::Command::new(exe)
                    .arg("--watch")
                    .arg(GetCurrentProcessId().to_string())
                    .arg("--recovery")
                    .arg(&self.journal)
                    .spawn()
                    .is_ok();
            }
        }
        if !self.guard_ready {
            let _ = std::fs::remove_file(&self.journal);
        }
        self.guard_ready
    }
    fn write_journal(&self, journal: &Journal) -> bool {
        let Some(dir) = self.journal.parent() else {
            return false;
        };
        if std::fs::create_dir_all(dir).is_err() {
            return false;
        }
        let Ok(bytes) = serde_json::to_vec(journal) else {
            return false;
        };
        let tmp = self.journal.with_extension("tmp");
        std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(tmp, &self.journal).is_ok()
    }
    pub unsafe fn sync(
        &mut self,
        surfaces: &[Surface],
        config: &Config,
        taskbars: &[HWND],
        dock_items: usize,
        now: u64,
        force: bool,
    ) {
        if !self.guard_ready {
            return;
        }
        let audit = force || now.saturating_sub(self.last_check) >= 250;
        if audit {
            self.last_check = now;
        }
        for record in &mut self.records {
            if !record.managed {
                continue;
            }
            let Some(s) = surfaces.iter().find(|s| s.monitor.id == record.snapshot.id) else {
                continue;
            };
            let Some(prefs) = config.monitors.get(&record.snapshot.id) else {
                continue;
            };
            if !prefs.enabled {
                continue;
            }
            let mut base = record.snapshot.original;
            if config.hide_taskbar && prefs.dock {
                for hwnd in taskbars {
                    let mut rect: RECT = zeroed();
                    if GetWindowRect(*hwnd, &mut rect) != 0 {
                        let h = MonitorFromWindow(*hwnd, MONITOR_DEFAULTTONEAREST);
                        let mut mi: MONITORINFO = zeroed();
                        mi.cbSize = size_of::<MONITORINFO>() as u32;
                        GetMonitorInfoW(h, &mut mi);
                        if Area::from(mi.rcMonitor) == record.snapshot.monitor {
                            base = release_taskbar(base, record.snapshot.monitor, rect.into());
                        }
                    }
                }
            }
            let height =
                panel_clearance(config.bar_height, s.monitor.scale, prefs.top && s.top_open);
            // Only an always-visible dock reserves monitor work area. A
            // temporarily revealed dock overlays maximized windows instead.
            let dock_space = if behavior::dock_reserves_work_area(
                config.dock_always_visible,
                prefs.dock,
                s.dock_open || s.dock_reveal.active(),
            ) {
                let width = record.snapshot.monitor.width() as f32 / s.monitor.scale;
                config
                    .dock_layout(width, dock_items)
                    .bottom_clearance(s.monitor.scale, config.dock_bottom_offset)
            } else {
                0
            };
            let desired = reserve_bottom(
                reserve_top(base, height),
                record.snapshot.monitor,
                dock_space,
            );
            let changed = record.applied != Some(desired);
            if changed || audit {
                if let Some((monitor, work)) = current(&record.snapshot.id) {
                    if monitor != record.snapshot.monitor {
                        continue;
                    }
                    if work != desired && !set_area(desired) {
                        continue;
                    }
                    desktop::sync(desired.into());
                    record.applied = Some(desired);
                    fit_maximized(monitor, desired);
                }
            }
        }
    }
    pub unsafe fn restore(&mut self) {
        for record in &mut self.records {
            if record.managed {
                if let Some((monitor, work)) = current(&record.snapshot.id) {
                    if monitor == record.snapshot.monitor {
                        if work != record.snapshot.original {
                            set_area(record.snapshot.original);
                        }
                        fit_maximized(monitor, record.snapshot.original);
                    }
                }
                record.managed = false;
                record.applied = None;
            }
        }
        let _ = std::fs::remove_file(&self.journal);
    }
}
pub unsafe fn recover(path: &std::path::Path) {
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };
    let Ok(journal) = serde_json::from_slice::<Journal>(&bytes) else {
        return;
    };
    for handle in journal.taskbars {
        let hwnd = handle as HWND;
        let mut class = [0u16; 64];
        let len = GetClassNameW(hwnd, class.as_mut_ptr(), 64);
        let name = String::from_utf16_lossy(&class[..len.max(0) as usize]);
        if (name == "Shell_TrayWnd" || name == "Shell_SecondaryTrayWnd")
            && !tray_receiver::is_receiver(hwnd)
        {
            panels::restore_taskbar_style(hwnd);
            ShowWindow(hwnd, SW_SHOWNA);
        }
    }
    let overflow = panels::overflow_window();
    if !overflow.is_null() {
        panels::restore_taskbar_style(overflow);
    }
    for snapshot in journal.monitors {
        if let Some((monitor, work)) = current(&snapshot.id) {
            if monitor == snapshot.monitor {
                if work != snapshot.original {
                    set_area(snapshot.original);
                }
                fit_maximized(monitor, snapshot.original);
            }
        }
    }
    let _ = std::fs::remove_file(path);
}
pub unsafe fn recover_stale() {
    let dir = Config::path().parent().unwrap().join("recovery");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Ok(data) = std::fs::read(&path) else {
            continue;
        };
        let Ok(journal) = serde_json::from_slice::<Journal>(&data) else {
            continue;
        };
        let process = OpenProcess(0x00100000, 0, journal.pid);
        let alive = if process.is_null() {
            false
        } else {
            let waiting = WaitForSingleObject(process, 0) == WAIT_TIMEOUT;
            CloseHandle(process);
            waiting
        };
        if alive {
            continue;
        }
        if boot_hint().abs_diff(journal.boot_hint) < 120_000 {
            recover(&path);
        } else {
            let _ = std::fs::remove_file(path);
        }
    }
}
unsafe fn normal_rect(hwnd: HWND) -> Option<Area> {
    let mut wp: WINDOWPLACEMENT = zeroed();
    wp.length = size_of::<WINDOWPLACEMENT>() as u32;
    if GetWindowPlacement(hwnd, &mut wp) == 0 {
        None
    } else {
        Some(wp.rcNormalPosition.into())
    }
}
pub unsafe fn report(path: &std::path::Path) {
    let list=monitors().into_iter().map(|m|{let monitor=Area::from(m.rect);let windows=find_maximized(monitor,None).into_iter().map(|h|serde_json::json!({"handle":h as usize,"frame":visible_frame(h),"normal":normal_rect(h),"maximized":IsZoomed(h)!=0})).collect::<Vec<_>>();serde_json::json!({"id":m.id,"monitor":monitor,"work":Area::from(m.work),"windows":windows})}).collect::<Vec<_>>();
    let _ = std::fs::write(path, serde_json::to_vec_pretty(&list).unwrap_or_default());
}

impl App {
    unsafe fn check_workspace_phase(
        &mut self,
        index: usize,
        open: bool,
        expanded: bool,
        label: &str,
    ) -> serde_json::Value {
        self.surfaces[index].top_open = open;
        self.surfaces[index].expanded = expanded;
        self.workspace.sync(
            &self.surfaces,
            &self.config,
            &self.hidden_taskbars,
            self.pins.len(),
            self.started.elapsed().as_millis() as u64,
            true,
        );
        let id = &self.surfaces[index].monitor.id;
        let record = self.workspace.records.iter().find(|r| &r.snapshot.id == id);
        let requested = record.and_then(|r| r.applied);
        let actual = current(id).map(|(_, a)| a);
        let monitor = Area::from(self.surfaces[index].monitor.rect);
        let windows = find_maximized(monitor, None);
        if let Some(target) = requested {
            // Foreign windows resize asynchronously; wait for a composed frame.
            let deadline = Instant::now() + std::time::Duration::from_millis(500);
            loop {
                let _ = windows_sys::Win32::Graphics::Dwm::DwmFlush();
                if windows.iter().all(|h| same(visible_frame(*h), target, 2)) {
                    break;
                }
                if Instant::now() >= deadline {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        let real_fit = requested.is_some_and(|target| {
            windows
                .iter()
                .all(|h| same(visible_frame(*h), target, 2) && IsZoomed(*h) != 0)
        });
        let hidden = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            wide("STATIC").as_ptr(),
            wide("Kenar workspace check").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_MAXIMIZE,
            monitor.left,
            monitor.top,
            100,
            100,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        let test_fit = if hidden.is_null() {
            false
        } else {
            let normal = normal_rect(hidden);
            if let Some(target) = requested {
                fit_window(hidden, target);
            }
            let fit = requested.is_some_and(|target| same(visible_frame(hidden), target, 2))
                && IsZoomed(hidden) != 0
                && normal == normal_rect(hidden);
            DestroyWindow(hidden);
            fit
        };
        let frames=windows.iter().map(|h|{let mut raw:RECT=zeroed();GetWindowRect(*h,&mut raw);serde_json::json!({"handle":*h as usize,"frame":visible_frame(*h),"raw":Area::from(raw),"maximized":IsZoomed(*h)!=0})}).collect::<Vec<_>>();
        serde_json::json!({"phase":label,"requested":requested,"actual":actual,"work_area_matches":requested.is_some()&&requested==actual,"maximized_windows_checked":windows.len(),"maximized_windows_fit":real_fit,"hidden_maximized_window_fits":test_fit,"windows":frames})
    }
    pub unsafe fn workspace_check(&mut self) {
        let Some(index) = self.surfaces.iter().position(|s| {
            self.config
                .monitors
                .get(&s.monitor.id)
                .is_some_and(|p| p.enabled && p.top)
        }) else {
            return;
        };
        let id = self.surfaces[index].monitor.id.clone();
        let old = (self.surfaces[index].top_open, self.surfaces[index].expanded);
        let other_before = monitors()
            .into_iter()
            .filter(|m| m.id != id)
            .map(|m| (m.id, Area::from(m.work)))
            .collect::<BTreeMap<_, _>>();
        let windows = find_maximized(self.surfaces[index].monitor.rect.into(), None);
        let normal_before = windows
            .iter()
            .map(|h| (*h, normal_rect(*h)))
            .collect::<Vec<_>>();
        let phases = vec![
            self.check_workspace_phase(index, false, false, "hidden"),
            self.check_workspace_phase(index, true, false, "compact"),
            self.check_workspace_phase(index, true, true, "expanded"),
        ];
        self.surfaces[index].top_open = old.0;
        self.surfaces[index].expanded = old.1;
        self.workspace.sync(
            &self.surfaces,
            &self.config,
            &self.hidden_taskbars,
            self.pins.len(),
            self.started.elapsed().as_millis() as u64,
            true,
        );
        let other_after = monitors()
            .into_iter()
            .filter(|m| m.id != id)
            .map(|m| (m.id, Area::from(m.work)))
            .collect::<BTreeMap<_, _>>();
        let normal_preserved = normal_before
            .iter()
            .all(|(h, r)| *r == normal_rect(*h) && IsZoomed(*h) != 0);
        let overlay_does_not_resize = phases[1]["actual"] == phases[2]["actual"];
        let clearance = panel_clearance(
            self.config.bar_height,
            self.surfaces[index].monitor.scale,
            true,
        );
        let only_bar_reserved = phases[1]["actual"]["top"]
            .as_i64()
            .zip(phases[0]["actual"]["top"].as_i64())
            .is_some_and(|(open, hidden)| open - hidden == clearance as i64);
        let passed = overlay_does_not_resize
            && only_bar_reserved
            && phases.iter().all(|p| {
                p["work_area_matches"] == true
                    && p["maximized_windows_fit"] == true
                    && p["hidden_maximized_window_fits"] == true
            })
            && other_before == other_after
            && normal_preserved;
        let result = serde_json::json!({"passed":passed,"only_bar_reserved":only_bar_reserved,"overlay_does_not_resize":overlay_does_not_resize,"monitor":id,"phases":phases,"other_monitors_unchanged":other_before==other_after,"restore_geometry_preserved":normal_preserved,"timestamp_ms":unix_ms()});
        let path = Config::path()
            .parent()
            .unwrap()
            .join("workspace-check.json");
        let _ = std::fs::write(path, serde_json::to_vec_pretty(&result).unwrap_or_default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn monitor() -> Area {
        Area {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        }
    }
    #[test]
    fn hidden_native_bar_gives_bottom_strip_back() {
        let original = Area {
            bottom: 1032,
            ..monitor()
        };
        assert_eq!(
            release_taskbar(
                original,
                monitor(),
                Area {
                    top: 1032,
                    ..monitor()
                }
            ),
            monitor()
        );
    }
    #[test]
    fn upper_panel_reserves_only_while_visible() {
        let base = monitor();
        let visible = reserve_top(base, 53);
        assert_eq!(visible.top, 53);
        assert_eq!(visible.bottom, 1080);
        assert_eq!(reserve_top(base, 0), base);
    }
    #[test]
    fn popup_never_adds_to_bar_reservation() {
        assert_eq!(panel_clearance(27., 1., true), 27);
        assert_eq!(panel_clearance(27., 1.5, true), 41);
        assert_eq!(panel_clearance(27., 1., false), 0);
    }
    #[test]
    fn unrelated_lower_reservation_is_preserved() {
        let original = Area {
            bottom: 990,
            ..monitor()
        };
        assert_eq!(
            release_taskbar(
                original,
                monitor(),
                Area {
                    top: 1032,
                    ..monitor()
                }
            ),
            original
        );
    }
    #[test]
    fn work_area_ends_at_the_visible_dock_and_recovers_when_it_hides() {
        let screen = monitor();
        let base = reserve_top(screen, 34);
        let layout = behavior::DockLayout::new(6, 32., 8., 58.5, 1536., 16.);
        let clearance = layout.bottom_clearance(1.25, 4.);
        assert_eq!(clearance, 79);
        assert_eq!(reserve_bottom(base, screen, clearance).bottom, 1001);
        assert_eq!(reserve_bottom(base, screen, 0), base);

        let existing = Area {
            bottom: 950,
            ..base
        };
        assert_eq!(reserve_bottom(existing, screen, clearance), existing);
    }
    #[test]
    fn secondary_screen_coordinates_are_respected() {
        let screen = Area {
            left: -1600,
            top: 0,
            right: 0,
            bottom: 900,
        };
        let old = Area {
            bottom: 852,
            ..screen
        };
        let free = release_taskbar(old, screen, Area { top: 852, ..screen });
        assert_eq!(free, screen);
        assert_eq!(reserve_top(free, 70), Area { top: 70, ..screen });
    }
}
