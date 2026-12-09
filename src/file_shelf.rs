use super::*;
use std::ffi::c_void;
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::HWND as NativeHwnd,
        System::{
            Com::{CoTaskMemFree, IDataObject},
            Ole::DROPEFFECT_COPY,
        },
        UI::Shell::{
            Common::ITEMIDLIST, SHCreateDataObject, SHDoDragDrop, SHGetSpecialFolderLocation,
            SHParseDisplayName, CSIDL_DESKTOP,
        },
    },
};

pub const HOVER_DROP: u32 = WM_APP + 27;
const MAX_FILES: usize = 8;
const OPEN_WIDTH: f32 = 340.;
const HEADER: f32 = 36.;
const ROW: f32 = 31.;
thread_local! { pub static SENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Edge,
    Handle,
    Open,
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::{
        Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL},
        Ole::{OleInitialize, OleUninitialize, CF_HDROP},
    };

    #[test]
    fn shelf_can_drag_two_files_from_different_folders() {
        unsafe {
            OleInitialize(None).unwrap();
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
            let paths = [root.join("Cargo.toml"), root.join("assets/umay-dock.ico")]
                .map(|path| path.to_string_lossy().into_owned());
            let data = shell_data(&paths).unwrap();
            assert!(data
                .QueryGetData(&FORMATETC {
                    cfFormat: CF_HDROP.0,
                    dwAspect: DVASPECT_CONTENT.0 as u32,
                    lindex: -1,
                    tymed: TYMED_HGLOBAL.0 as u32,
                    ..Default::default()
                })
                .is_ok());
            let found: Vec<_> = drop_target::collect_for(&data, true)
                .into_iter()
                .filter_map(|item| match item {
                    drop_target::DropItem::File(path) => Some(path),
                    drop_target::DropItem::Shell(_) => None,
                })
                .collect();
            drop(data);
            OleUninitialize();
            assert_eq!(found.len(), paths.len());
            assert!(paths.iter().all(|path| found
                .iter()
                .any(|item| { item.eq_ignore_ascii_case(&path.replace('/', "\\")) })));
        }
    }
}

#[derive(Default)]
pub struct Shelf {
    pub hwnd: HWND,
    paths: Vec<String>,
    shown: Option<(usize, Mode, i32, i32, i32, i32)>,
    radius: f32,
    dirty: bool,
    inbound: bool,
    mouse_start: Option<POINT>,
    press: Option<(Option<usize>, i32, i32)>,
    open_until: u64,
}

impl Shelf {
    pub unsafe fn new(controller: HWND) -> Self {
        let hwnd = window("Umay Dock · Dosya Rafı", true, false);
        if !hwnd.is_null() && !drop_target::register_shelf(hwnd, controller) {
            DestroyWindow(hwnd);
            return Self::default();
        }
        Self {
            hwnd,
            ..Default::default()
        }
    }

    pub unsafe fn hide(&mut self) {
        self.shown = None;
        self.inbound = false;
        self.press = None;
        if !self.hwnd.is_null() {
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    pub fn holds_dock(&self, i: usize, point: POINT) -> bool {
        !self.paths.is_empty()
            && self.shown.is_some_and(|(monitor, _, x, y, w, h)| {
                monitor == i
                    && (x - 5..x + w + 5).contains(&point.x)
                    && (y..y + h + 9).contains(&point.y)
            })
    }
}

impl App {
    pub unsafe fn tick_shelf(&mut self, cursor: POINT, now: u64, fullscreen: HMONITOR) {
        if self.shelf.hwnd.is_null() {
            return;
        }
        let down = GetAsyncKeyState(VK_LBUTTON as i32) < 0;
        let start = if down {
            Some(*self.shelf.mouse_start.get_or_insert(cursor))
        } else {
            self.shelf.mouse_start = None;
            None
        };
        let dragging = self.dock_press.is_none()
            && self.shelf.press.is_none()
            && start.is_some_and(|p| (cursor.x - p.x).abs().max((cursor.y - p.y).abs()) >= 5);
        let Some((i, surface)) = self.surfaces.iter().enumerate().find(|(i, s)| {
            self.prefs(*i).dock
                && s.monitor.rect.left <= cursor.x
                && cursor.x < s.monitor.rect.right
                && s.monitor.rect.top <= cursor.y
                && cursor.y < s.monitor.rect.bottom
                && (fullscreen.is_null()
                    || MonitorFromRect(&s.monitor.rect, MONITOR_DEFAULTTONULL) != fullscreen)
        }) else {
            if self.shelf.shown.is_some() {
                self.shelf.hide();
            }
            return;
        };
        let rect = surface.monitor.rect;
        let scale = surface.monitor.scale;
        let center = rect.left + (rect.right - rect.left) / 2;
        let in_edge = dragging
            && (cursor.x - center).abs() < (180. * scale) as i32
            && cursor.y >= rect.bottom - (38. * scale).ceil() as i32;
        let held = self.shelf.holds_dock(i, cursor);
        let inbound = self.shelf.inbound && down;
        let stored = !self.shelf.paths.is_empty();
        let open = inbound
            || stored && (held || self.shelf.press.is_some() || now < self.shelf.open_until);
        let mode = if open {
            Mode::Open
        } else if in_edge {
            Mode::Edge
        } else if stored && surface.dock_open {
            Mode::Handle
        } else {
            if self.shelf.shown.is_some() {
                self.shelf.hide();
            }
            return;
        };
        let layout = self.dock_layout((rect.right - rect.left) as f32 / scale);
        let dock_top =
            rect.bottom - ((layout.height + self.config.dock_bottom_offset) * scale).ceil() as i32;
        let (width, height) = match mode {
            Mode::Edge => (340., 9.),
            Mode::Handle => (124., 24.),
            Mode::Open => (
                OPEN_WIDTH,
                HEADER + ROW * self.shelf.paths.len().max(1) as f32 + 7.,
            ),
        };
        let w = ((width * scale).ceil() as i32).min(rect.right - rect.left);
        let h = (height * scale).ceil() as i32;
        let x = center - w / 2;
        // Keep the incoming edge under the pointer until Windows finishes the drop.
        let y = if inbound || mode == Mode::Edge {
            rect.bottom - h
        } else {
            (dock_top - h - 4).max(rect.top)
        };
        let geometry = (i, mode, x, y, w, h);
        let radius = match mode {
            Mode::Edge => 3.,
            Mode::Handle => 12.,
            Mode::Open => self.config.panel_radius(12.),
        };
        if self.shelf.shown == Some(geometry) && self.shelf.radius == radius && !self.shelf.dirty {
            return;
        }
        self.shelf.shown = Some(geometry);
        self.shelf.radius = radius;
        self.shelf.dirty = false;
        let canvas = Canvas::new(w, h, scale);
        let width = w as f32 / scale;
        let color = self.config.dock_color | 0xff000000;
        let fg = theme::foreground(color);
        let tone = theme::mix(color, fg, 0.14);
        canvas.rect(0., 0., width, height, radius, color);
        match mode {
            Mode::Edge => canvas.rect(2., 1., width - 4., 7., 3., theme::mix(color, fg, 0.46)),
            Mode::Handle => canvas.centered_text_line(
                &format!("Dosya rafı · {}", self.shelf.paths.len()),
                0.,
                3.,
                width,
                12.,
                fg,
                true,
            ),
            Mode::Open => {
                canvas.rect(6., 6., width - 12., HEADER - 8., 8., tone);
                canvas.text_line(
                    if stored {
                        "Tümünü sürükle"
                    } else {
                        "Dosyaları buraya bırak"
                    },
                    15.,
                    9.,
                    width - 52.,
                    14.,
                    fg,
                    true,
                );
                if stored {
                    canvas.glyph("\u{E711}", width - 30., 11., 13., fg);
                }
                for (i, path) in self.shelf.paths.iter().enumerate() {
                    let name = std::path::Path::new(path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(path);
                    let row = HEADER + i as f32 * ROW;
                    canvas.glyph("\u{E8A5}", 15., row + 7., 15., fg);
                    canvas.text_line(name, 41., row + 6., width - 56., 13., fg, false);
                }
            }
        }
        canvas.present(self.shelf.hwnd, x, y);
        SetWindowPos(
            self.shelf.hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
    }

    pub unsafe fn shelf_drop_state(&mut self, inbound: bool) {
        self.shelf.inbound = inbound;
        self.shelf.dirty = true;
        self.tick(false);
    }

    pub unsafe fn receive_shelf_files(&mut self, items: Vec<drop_target::DropItem>) {
        for item in items {
            if self.shelf.paths.len() == MAX_FILES {
                break;
            }
            if let drop_target::DropItem::File(path) = item {
                if !self.shelf.paths.contains(&path) {
                    self.shelf.paths.push(path);
                }
            }
        }
        self.shelf.inbound = false;
        self.shelf.dirty = true;
        self.shelf.open_until = self.started.elapsed().as_millis() as u64 + 1800;
        self.tick(false);
    }

    pub unsafe fn press_shelf(&mut self, x: i32, y: i32) {
        let Some((i, Mode::Open, _, _, width, _)) = self.shelf.shown else {
            return;
        };
        let scale = self.surfaces[i].monitor.scale;
        if self.shelf.paths.is_empty() {
            return;
        }
        if y as f32 / scale < HEADER && x as f32 / scale > width as f32 / scale - 38. {
            self.shelf.paths.clear();
            self.shelf.dirty = true;
            self.tick(false);
            return;
        }
        let row = ((y as f32 / scale - HEADER) / ROW).floor() as isize;
        if row < self.shelf.paths.len() as isize {
            self.shelf.press = Some(((row >= 0).then_some(row as usize), x, y));
            SetCapture(self.shelf.hwnd);
        }
    }

    pub unsafe fn cancel_shelf_press(&mut self) {
        if self.shelf.press.take().is_some() && GetCapture() == self.shelf.hwnd {
            ReleaseCapture();
        }
    }

    pub unsafe fn move_shelf(&mut self, x: i32, y: i32) {
        let Some((which, from_x, from_y)) = self.shelf.press else {
            return;
        };
        if (x - from_x).abs().max((y - from_y).abs()) < 6 {
            return;
        }
        self.cancel_shelf_press();
        let paths = which.map_or_else(
            || self.shelf.paths.clone(),
            |i| vec![self.shelf.paths[i].clone()],
        );
        let Some(data) = shell_data(paths.as_slice()) else {
            return;
        };
        SENDING.with(|sending| {
            sending.set(true);
            let result = SHDoDragDrop(
                Some(NativeHwnd(self.shelf.hwnd)),
                &data,
                None,
                DROPEFFECT_COPY,
            );
            sending.set(false);
            if result.is_ok_and(|effect| effect == DROPEFFECT_COPY) {
                self.shelf.paths.retain(|path| !paths.contains(path));
            }
        });
        self.shelf.open_until = 0;
        self.shelf.dirty = true;
        self.tick(false);
    }
}

unsafe fn shell_data(paths: &[String]) -> Option<IDataObject> {
    let desktop = SHGetSpecialFolderLocation(None, CSIDL_DESKTOP as i32).ok()?;
    let mut parsed = Vec::new();
    for path in paths {
        let mut pidl = null_mut();
        if SHParseDisplayName(
            PCWSTR(wide(&path.replace('/', "\\")).as_ptr()),
            None,
            &mut pidl,
            0,
            None,
        )
        .is_ok()
            && !pidl.is_null()
        {
            parsed.push(pidl as *const ITEMIDLIST);
        }
    }
    let data = (!parsed.is_empty() && parsed.len() == paths.len())
        .then(|| SHCreateDataObject::<_, IDataObject>(Some(desktop), Some(&parsed), None).ok())
        .flatten();
    for pidl in parsed {
        CoTaskMemFree(Some(pidl as *mut c_void));
    }
    CoTaskMemFree(Some(desktop.cast()));
    data
}
