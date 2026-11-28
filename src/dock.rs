use super::*;

pub(super) unsafe fn moving_window() -> HWND {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..zeroed()
    };
    if GetGUIThreadInfo(0, &mut info) == 0 || info.flags & GUI_INMOVESIZE == 0 {
        return null_mut();
    }
    let hwnd = info.hwndMoveSize;
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 || pid == GetCurrentProcessId() || IsZoomed(hwnd) != 0 {
        null_mut()
    } else {
        hwnd
    }
}

pub(super) unsafe fn set_layer(dock: HWND, moving: HWND) -> bool {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    if moving.is_null() {
        return SetWindowPos(dock, HWND_TOPMOST, 0, 0, 0, 0, flags) != 0;
    }
    SetWindowPos(dock, HWND_NOTOPMOST, 0, 0, 0, 0, flags) != 0
        && SetWindowPos(dock, moving, 0, 0, 0, 0, flags) != 0
}

#[cfg(test)]
#[test]
fn dock_goes_behind_a_moving_window_and_returns_to_the_front() {
    use windows_sys::Win32::System::StationsAndDesktops::*;
    std::thread::spawn(|| unsafe {
        let previous = GetThreadDesktop(GetCurrentThreadId());
        let desktop = CreateDesktopW(
            wide("UMAY.DockLayerTest").as_ptr(),
            null(),
            null(),
            0,
            DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS,
            null(),
        );
        assert!(!desktop.is_null());
        assert_ne!(SetThreadDesktop(desktop), 0);
        let create = |style| {
            CreateWindowExW(
                style,
                wide("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        let window = create(0);
        let dock = create(WS_EX_TOPMOST | WS_EX_TOOLWINDOW);
        assert!(!window.is_null() && !dock.is_null());
        assert!(set_layer(dock, window));
        assert_eq!(GetWindow(dock, GW_HWNDPREV), window);
        assert_eq!(
            GetWindowLongPtrW(dock, GWL_EXSTYLE) & WS_EX_TOPMOST as isize,
            0
        );
        assert!(set_layer(dock, null_mut()));
        assert_eq!(GetWindow(window, GW_HWNDPREV), dock);
        assert_ne!(
            GetWindowLongPtrW(dock, GWL_EXSTYLE) & WS_EX_TOPMOST as isize,
            0
        );
        DestroyWindow(dock);
        DestroyWindow(window);
        assert_ne!(SetThreadDesktop(previous), 0);
        assert_ne!(CloseDesktop(desktop), 0);
    })
    .join()
    .unwrap();
}

pub struct Press {
    pub hwnd: HWND,
    pub index: usize,
    start: (f32, f32),
    physical_button: bool,
    pub dragging: bool,
    pub over: Option<usize>,
}
impl Press {
    pub unsafe fn button_released(&self) -> bool {
        self.physical_button && GetAsyncKeyState(VK_LBUTTON as i32) >= 0
    }
}

impl App {
    fn layout_on(&self, i: usize) -> behavior::DockLayout {
        let monitor = &self.surfaces[i].monitor;
        self.dock_layout((monitor.rect.right - monitor.rect.left) as f32 / monitor.scale)
    }

    unsafe fn dock_content_x(&self, i: usize) -> f32 {
        let surface = &self.surfaces[i];
        let monitor = &surface.monitor;
        let mut rect = RECT::default();
        if GetWindowRect(surface.dock, &mut rect) == 0 {
            return 0.;
        }
        let compact_width = self.layout_on(i).width;
        let compact_pixels = (compact_width * monitor.scale).ceil() as i32;
        let compact_left =
            monitor.rect.left + (monitor.rect.right - monitor.rect.left - compact_pixels) / 2;
        ((compact_left - rect.left) as f32) / monitor.scale
    }

    pub unsafe fn press_dock(&mut self, i: usize, hwnd: HWND, x: f32, y: f32) {
        let Some(index) = self.dock_icon_at(i, x, y) else {
            return;
        };
        self.preview.hide();
        SetCapture(hwnd);
        self.dock_press = Some(Press {
            hwnd,
            index,
            start: (x, y),
            physical_button: GetAsyncKeyState(VK_LBUTTON as i32) < 0,
            dragging: false,
            over: Some(index),
        });
    }

    pub(super) unsafe fn dock_icon_at(&self, i: usize, x: f32, y: f32) -> Option<usize> {
        let scale = self.surfaces[i].monitor.scale;
        self.layout_on(i)
            .click_index(x / scale - self.dock_content_x(i), y / scale)
    }

    pub(super) unsafe fn remove_dock_pin(&mut self, target: &str) {
        let Some(index) = self.config.pins.iter().position(|path| path == target) else {
            return;
        };
        let mut config = self.config.clone();
        config.pins.remove(index);
        if !config.save() {
            MessageBoxW(
                self.controller,
                wide("Kısayol kaldırılamadı.").as_ptr(),
                wide("Umay Dock").as_ptr(),
                MB_OK | MB_ICONERROR,
            );
            return;
        }
        self.config = config;
        self.reload_pins();
        self.app_scroll = self
            .app_scroll
            .min(self.config.pins.len().saturating_sub(7));
        if self.settings_open {
            self.draw_settings();
        }
    }

    pub unsafe fn move_dock_press(&mut self, hwnd: HWND, x: f32, y: f32) {
        let Some(press) = &self.dock_press else {
            return;
        };
        if press.hwnd != hwnd {
            return;
        }
        let Some(i) = self
            .surfaces
            .iter()
            .position(|surface| surface.dock == hwnd)
        else {
            return;
        };
        let dpi = GetDpiForWindow(hwnd).max(96);
        let dragging = press.dragging
            || (x - press.start.0).abs() >= GetSystemMetricsForDpi(SM_CXDRAG, dpi) as f32
            || (y - press.start.1).abs() >= GetSystemMetricsForDpi(SM_CYDRAG, dpi) as f32;
        if !dragging {
            return;
        }
        let scale = self.surfaces[i].monitor.scale;
        let over = self
            .layout_on(i)
            .drop_index(x / scale - self.dock_content_x(i), y / scale);
        if !press.dragging || press.over != over {
            if let Some(press) = &mut self.dock_press {
                press.dragging = true;
                press.over = over;
            }
            self.draw_dock(i);
        }
    }

    pub unsafe fn cancel_dock_press(&mut self) {
        if let Some(press) = self.dock_press.take() {
            if GetCapture() == press.hwnd {
                ReleaseCapture();
            }
        }
    }

    pub unsafe fn release_dock(&mut self, hwnd: HWND, x: f32, y: f32) -> bool {
        if self
            .dock_press
            .as_ref()
            .is_none_or(|press| press.hwnd != hwnd)
        {
            return false;
        }
        self.move_dock_press(hwnd, x, y);
        let Some(press) = self.dock_press.take() else {
            return false;
        };
        if GetCapture() == hwnd {
            ReleaseCapture();
        }
        if press.dragging {
            if let Some(over) = press.over.filter(|&over| over != press.index) {
                self.reorder_dock(press.index, over);
            }
            self.tick(true);
        } else if self
            .surfaces
            .iter()
            .position(|surface| surface.dock == hwnd)
            .is_some_and(|i| {
                let scale = self.surfaces[i].monitor.scale;
                self.layout_on(i)
                    .click_index(x / scale - self.dock_content_x(i), y / scale)
                    == Some(press.index)
            })
        {
            if let Some(window) = self.running_window(press.index) {
                let foreground = GetForegroundWindow();
                if IsIconic(window) == 0
                    && (window == foreground || window == GetAncestor(foreground, GA_ROOTOWNER))
                {
                    ShowWindowAsync(window, SW_MINIMIZE);
                } else {
                    activation::activate(window);
                }
            } else {
                self.launch(&self.pins[press.index].target);
            }
        }
        true
    }

    unsafe fn reorder_dock(&mut self, from: usize, to: usize) {
        if from >= self.pins.len() || to >= self.pins.len() {
            return;
        }
        let pin = self.pins.remove(from);
        self.pins.insert(to, pin);
        let visible_pins: Vec<_> = self
            .pins
            .iter()
            .filter(|pin| !pin.transient)
            .map(|pin| pin.target.as_str())
            .collect();
        let mut order = visible_pins.iter();
        for path in &mut self.config.pins {
            // Retain entries for shortcuts that might be on an offline drive.
            if visible_pins.contains(&path.as_str()) {
                if let Some(next) = order.next() {
                    *path = (*next).to_owned();
                }
            }
        }
        self.config.save();
        self.draw_settings();
    }
}
