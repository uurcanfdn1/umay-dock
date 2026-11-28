use std::{
    cell::RefCell,
    io,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::mpsc::Sender,
    thread,
    time::Duration,
};

use windows_sys059::Win32::{
    Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, POINT,
        WPARAM,
    },
    Graphics::{
        Dwm::{DwmFlush, DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED},
        Gdi::{
            GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO,
            MONITOR_DEFAULTTONEAREST,
        },
    },
    System::{
        LibraryLoader::GetModuleHandleW,
        Threading::{CreateMutexW, GetCurrentThreadId},
    },
    UI::{
        HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
        Shell::*,
        WindowsAndMessaging::*,
    },
};

use super::capture::{Bounds, Mode};

const CLASS: &str = "UmayDock.WinSS.Dispatch.1";
const MESSAGE: u32 = WM_APP + 1;
const CENTER_WINDOW: u32 = WM_APP + 2;

#[derive(Clone, Copy, Debug)]
pub enum Command {
    Settings = 1,
    Area,
    Window,
    Monitor,
    Desktop,
    Quit,
}

impl Command {
    pub fn for_mode(mode: Mode) -> Self {
        match mode {
            Mode::Area => Self::Area,
            Mode::Window => Self::Window,
            Mode::Monitor => Self::Monitor,
            Mode::Desktop => Self::Desktop,
        }
    }

    fn from_id(id: usize) -> Option<Self> {
        Some(match id {
            1 => Self::Settings,
            2 => Self::Area,
            3 => Self::Window,
            4 => Self::Monitor,
            5 => Self::Desktop,
            6 => Self::Quit,
            _ => return None,
        })
    }
}

type Dispatcher = (Sender<Command>, usize);
thread_local! {
    static DISPATCHER: RefCell<Option<Dispatcher>> = const { RefCell::new(None) };
}

pub fn init_dpi() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

pub struct Instance(HANDLE);

impl Instance {
    pub fn acquire(command: Option<Command>) -> io::Result<Option<Self>> {
        let (handle, exists) = unsafe {
            let handle = CreateMutexW(null(), 0, wide("Local\\UmayDock.WinSS.Instance.1").as_ptr());
            (handle, GetLastError() == ERROR_ALREADY_EXISTS)
        };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let instance = Self(handle);
        if !exists {
            return Ok(Some(instance));
        }
        if let Some(command) = command {
            let class = wide(CLASS);
            for _ in 0..60 {
                if instance.send(&class, command) {
                    return Ok(None);
                }
                thread::sleep(Duration::from_millis(50));
            }
            return Err(io::Error::other("Çalışan WinSS örneğine ulaşılamadı."));
        }
        Ok(None)
    }

    fn send(&self, class: &[u16], command: Command) -> bool {
        unsafe {
            let hwnd = FindWindowW(class.as_ptr(), null());
            !hwnd.is_null() && PostMessageW(hwnd, MESSAGE, command as usize, 0) != 0
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub struct CommandWindow(HWND);

impl CommandWindow {
    pub fn new(tx: Sender<Command>, window: usize) -> io::Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(null());
            let class = wide(CLASS);
            let mut info: WNDCLASSW = zeroed();
            info.hInstance = instance;
            info.lpszClassName = class.as_ptr();
            info.lpfnWndProc = Some(window_proc);
            if RegisterClassW(&info) == 0 {
                return Err(io::Error::last_os_error());
            }
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                return Err(io::Error::last_os_error());
            }
            DISPATCHER.with(|handler| *handler.borrow_mut() = Some((tx, window)));
            Ok(Self(hwnd))
        }
    }
}

impl Drop for CommandWindow {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
        DISPATCHER.with(|handler| *handler.borrow_mut() = None);
    }
}

pub fn wake_window(window: usize) {
    unsafe {
        if window != 0 {
            // A regular repaint may wait for a visible window.
            PostMessageW(window as HWND, WM_PAINT, 0, 0);
        } else {
            // Low-level hotkeys are sent messages; post a queued message so GetMessage returns.
            PostThreadMessageW(GetCurrentThreadId(), WM_APP + 3, 0, 0);
        }
    }
}

pub fn pump_message() -> io::Result<bool> {
    unsafe {
        let mut message = zeroed();
        match GetMessageW(&mut message, null_mut(), 0, 0) {
            -1 => Err(io::Error::last_os_error()),
            0 => Ok(false),
            _ => {
                TranslateMessage(&message);
                DispatchMessageW(&message);
                Ok(true)
            }
        }
    }
}

fn dispatch(command: Command) {
    DISPATCHER.with(|handler| {
        if let Some((tx, window)) = &*handler.borrow() {
            let _ = tx.send(command);
            wake_window(*window);
        }
    });
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        MESSAGE => {
            if let Some(command) = Command::from_id(wp) {
                dispatch(command);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

pub fn cursor() -> Option<(i32, i32)> {
    let mut point = POINT { x: 0, y: 0 };
    (unsafe { GetPhysicalCursorPos(&mut point) } != 0).then_some((point.x, point.y))
}

pub fn flush_compositor() {
    unsafe {
        DwmFlush();
    }
}

pub fn set_overlay_bounds(hwnd: HWND, bounds: Bounds) {
    unsafe {
        let mut rect = zeroed();
        if GetWindowRect(hwnd, &mut rect) != 0
            && rect.left == bounds.x
            && rect.top == bounds.y
            && rect.right == bounds.right()
            && rect.bottom == bounds.bottom()
        {
            return;
        }
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            bounds.x,
            bounds.y,
            bounds.width as i32,
            bounds.height as i32,
            SWP_NOACTIVATE,
        );
    }
}

pub fn hide_window(hwnd: HWND) {
    let enabled = 1i32;
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED as u32,
            (&enabled as *const i32).cast(),
            size_of::<i32>() as u32,
        );
        ShowWindow(hwnd, SW_HIDE);
    }
}

pub fn hide_taskbar_button(hwnd: HWND) {
    unsafe {
        SetWindowSubclass(hwnd, Some(tool_window_proc), 1, 0);
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        SetWindowLongW(hwnd, GWL_EXSTYLE, taskbar_style(style) as i32);
        SetWindowPos(
            hwnd,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

fn taskbar_style(style: u32) -> u32 {
    (style | WS_EX_TOOLWINDOW) & !WS_EX_APPWINDOW
}

unsafe extern "system" fn tool_window_proc(
    hwnd: HWND,
    message: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if message == CENTER_WINDOW {
        center_on_work_area(hwnd);
        return 0;
    }
    if message == WM_STYLECHANGING && wp as i32 == GWL_EXSTYLE && lp != 0 {
        // Winit rebuilds this style when switching between the settings, overlay and editor.
        let styles = &mut *(lp as *mut STYLESTRUCT);
        styles.styleNew = taskbar_style(styles.styleNew);
    } else if message == WM_NCDESTROY {
        RemoveWindowSubclass(hwnd, Some(tool_window_proc), id);
    }
    DefSubclassProc(hwnd, message, wp, lp)
}

pub fn center_after_layout(window: usize) {
    if window != 0 {
        unsafe {
            PostMessageW(window as HWND, CENTER_WINDOW, 0, 0);
        }
    }
}

unsafe fn center_on_work_area(hwnd: HWND) {
    let monitor = match cursor() {
        Some((x, y)) => MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST),
        None => MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
    };
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    let mut window = zeroed();
    if GetMonitorInfoW(monitor, &mut info) == 0 || GetWindowRect(hwnd, &mut window) == 0 {
        return;
    }
    let (x, y) = centered_position(info.rcWork, window);
    SetWindowPos(
        hwnd,
        null_mut(),
        x,
        y,
        0,
        0,
        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
    );
}

fn centered_position(
    work: windows_sys059::Win32::Foundation::RECT,
    window: windows_sys059::Win32::Foundation::RECT,
) -> (i32, i32) {
    (
        work.left + ((work.right - work.left) - (window.right - window.left)).max(0) / 2,
        work.top + ((work.bottom - work.top) - (window.bottom - window.top)).max(0) / 2,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys059::Win32::Foundation::RECT;

    #[test]
    fn a_large_window_is_windowed_until_its_edges_cover_the_monitor() {
        let monitor = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        let windowed = RECT {
            left: -1919,
            top: 1,
            right: -1,
            bottom: 1038,
        };
        let borderless = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        assert!(!covers_monitor(windowed, monitor));
        assert!(covers_monitor(borderless, monitor));
    }

    #[test]
    fn centers_resized_window_on_a_monitor_with_a_nonzero_origin() {
        let monitor = RECT {
            left: -1920,
            top: -120,
            right: 0,
            bottom: 920,
        };
        let settings = RECT {
            left: 0,
            top: 0,
            right: 706,
            bottom: 559,
        };
        assert_eq!(centered_position(monitor, settings), (-1313, 120));
        let oversized = RECT {
            left: 0,
            top: 0,
            right: 3840,
            bottom: 1080,
        };
        assert_eq!(centered_position(monitor, oversized), (-1920, -120));
    }
}
#[derive(Clone, Copy)]
pub struct CaptureTarget {
    pub window: usize,
    pub monitor: Bounds,
    pub fullscreen: bool,
}

pub fn foreground_target(own_window: HWND) -> Option<CaptureTarget> {
    let foreground = unsafe { GetForegroundWindow() };
    capture_target(foreground as usize, own_window)
}

pub fn capture_target(handle: usize, own_window: HWND) -> Option<CaptureTarget> {
    unsafe {
        let window = handle as HWND;
        if window.is_null()
            || window == own_window
            || window == GetDesktopWindow()
            || window == GetShellWindow()
            || IsWindowVisible(window) == 0
            || IsIconic(window) != 0
        {
            return None;
        }
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        let mut rect = zeroed();
        if GetMonitorInfoW(monitor, &mut info) == 0 || GetWindowRect(window, &mut rect) == 0 {
            return None;
        }
        let mon = info.rcMonitor;
        let style = GetWindowLongW(window, GWL_STYLE) as u32;
        let maximized_with_frame = IsZoomed(window) != 0 && style & WS_CAPTION == WS_CAPTION;
        let fullscreen = !maximized_with_frame && covers_monitor(rect, mon);
        Some(CaptureTarget {
            window: handle,
            monitor: Bounds::between((mon.left, mon.top), (mon.right, mon.bottom)),
            fullscreen,
        })
    }
}

fn covers_monitor(
    window: windows_sys059::Win32::Foundation::RECT,
    monitor: windows_sys059::Win32::Foundation::RECT,
) -> bool {
    window.left <= monitor.left + 2
        && window.top <= monitor.top + 2
        && window.right >= monitor.right - 2
        && window.bottom >= monitor.bottom - 2
}

pub fn activate_capture(window: HWND, target: CaptureTarget) -> Option<usize> {
    unsafe {
        // Do this after showing the renderer. A tool window can remain below an already topmost app.
        SetWindowPos(
            window,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        if GetForegroundWindow() == window || SetForegroundWindow(window) != 0 {
            return None;
        }
        let game = target.window as HWND;
        if target.fullscreen
            && GetForegroundWindow() == game
            && ShowWindowAsync(game, SW_MINIMIZE) != 0
        {
            Some(target.window)
        } else {
            None
        }
    }
}

pub fn resume_fullscreen(window: usize, activate: bool) {
    unsafe {
        let window = window as HWND;
        if IsWindow(window) != 0 {
            ShowWindowAsync(
                window,
                if activate {
                    SW_RESTORE
                } else {
                    SW_SHOWNOACTIVATE
                },
            );
        }
    }
}
