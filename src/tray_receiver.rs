use super::{tray_callbacks, tray_protocol};
use std::{io, ptr::null_mut};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        System::{DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

const CLASS: *const u16 = w!("Shell_TrayWnd");
const PROPERTY: *const u16 = w!("UMAY.TrayReceiver");

pub struct Receiver(HWND);

impl Receiver {
    pub unsafe fn start() -> io::Result<Self> {
        let module = GetModuleHandleW(null_mut());
        let class = WNDCLASSW {
            hInstance: module,
            lpszClassName: CLASS,
            lpfnWndProc: Some(receive),
            ..Default::default()
        };
        let atom = RegisterClassW(&class);
        if atom == 0 {
            return Err(io::Error::last_os_error());
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            atom as usize as *const u16,
            null_mut(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            module,
            null_mut(),
        );
        if hwnd.is_null() {
            let error = io::Error::last_os_error();
            UnregisterClassW(CLASS, module);
            return Err(error);
        }
        if SetPropW(hwnd, PROPERTY, hwnd) == 0 {
            let error = io::Error::last_os_error();
            DestroyWindow(hwnd);
            UnregisterClassW(CLASS, module);
            return Err(error);
        }
        let receiver = Self(hwnd);
        if !receiver.maintain() {
            return Err(io::Error::other("Windows tepsi alıcısını seçmedi."));
        }
        tray_callbacks::initialize();
        Ok(receiver)
    }

    pub unsafe fn maintain(&self) -> bool {
        if IsWindow(self.0) == 0 {
            return false;
        }
        if FindWindowW(CLASS, null_mut()) != self.0 {
            SetWindowPos(
                self.0,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
        FindWindowW(CLASS, null_mut()) == self.0
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        unsafe {
            if is_receiver(self.0) {
                RemovePropW(self.0, PROPERTY);
                DestroyWindow(self.0);
            }
            UnregisterClassW(CLASS, GetModuleHandleW(null_mut()));
        }
    }
}

pub unsafe fn is_receiver(hwnd: HWND) -> bool {
    !hwnd.is_null() && GetPropW(hwnd, PROPERTY) == hwnd
}

pub unsafe fn request_current_icons() {
    let message = RegisterWindowMessageW(w!("TaskbarCreated"));
    if message != 0 {
        SendNotifyMessageW(HWND_BROADCAST, message, 0, 0);
    }
}

pub unsafe fn explorer_taskbar() -> HWND {
    let mut hwnd = null_mut();
    loop {
        hwnd = FindWindowExW(null_mut(), hwnd, CLASS, null_mut());
        if hwnd.is_null() || !is_receiver(hwnd) {
            return hwnd;
        }
    }
}

unsafe extern "system" fn receive(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_WINDOWPOSCHANGING if lparam != 0 => {
            let position = &mut *(lparam as *mut WINDOWPOS);
            position.flags &= !SWP_SHOWWINDOW;
        }
        WM_COPYDATA if lparam != 0 => {
            let copy = &*(lparam as *const COPYDATASTRUCT);
            let mut result = 0;
            let explorer = explorer_taskbar();
            if !explorer.is_null() && explorer != hwnd {
                SendMessageTimeoutW(
                    explorer,
                    message,
                    wparam,
                    lparam,
                    SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
                    150,
                    &mut result,
                );
            }
            if copy.dwData == 1 && !copy.lpData.is_null() && (28..=2048).contains(&copy.cbData) {
                let packet = std::slice::from_raw_parts(copy.lpData.cast(), copy.cbData as usize);
                if let Some(mut event) = tray_protocol::registration(packet) {
                    GetWindowThreadProcessId(event.owner as usize as HWND, &mut event.owner_pid);
                    if event.owner_pid != 0 {
                        let locally_handled =
                            event.operation == NIM_ADD || tray_callbacks::has_registration(&event);
                        if result != 0 || locally_handled {
                            event.accepted = 1;
                            tray_callbacks::record_registration(event);
                            return if locally_handled {
                                1
                            } else {
                                result as LRESULT
                            };
                        }
                    }
                }
            }
            return result as LRESULT;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, message, wparam, lparam)
}

#[cfg(test)]
mod tests;
