use super::*;

pub const OPEN_START: u32 = WM_APP + 26;
const INPUT_MARK: usize = 0x4b45_4e41;
// Windows ignores this unassigned key, but it cancels the shell's Win-only gesture.
const CANCEL_WIN: u16 = 0xff;
static mut TARGET: HWND = null_mut();
static mut WIN_DOWN: u16 = 0;
static mut SOLO: bool = false;

pub unsafe fn register(controller: HWND) -> HHOOK {
    TARGET = controller;
    WIN_DOWN = 0;
    SOLO = false;
    SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), GetModuleHandleW(null()), 0)
}

unsafe fn replace_release(key: u16) -> bool {
    let input = |vk, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: flags,
                dwExtraInfo: INPUT_MARK,
                ..Default::default()
            },
        },
    };
    let events = [
        input(CANCEL_WIN, 0),
        input(CANCEL_WIN, KEYEVENTF_KEYUP),
        input(key, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP),
    ];
    SendInput(
        events.len() as u32,
        events.as_ptr(),
        size_of::<INPUT>() as i32,
    ) == events.len() as u32
}

unsafe extern "system" fn keyboard(code: i32, message: WPARAM, info: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let info = &*(info as *const KBDLLHOOKSTRUCT);
        if info.dwExtraInfo != INPUT_MARK {
            let down = matches!(message as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let key = info.vkCode as u16;
            if matches!(key, VK_LWIN | VK_RWIN) {
                if down {
                    if WIN_DOWN == 0 {
                        WIN_DOWN = key;
                        SOLO = [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LBUTTON, VK_RBUTTON]
                            .into_iter()
                            .all(|modifier| GetAsyncKeyState(modifier as i32) >= 0);
                    } else if WIN_DOWN != key {
                        SOLO = false;
                    }
                } else if WIN_DOWN == key {
                    let solo = SOLO
                        && GetAsyncKeyState(VK_LBUTTON as i32) >= 0
                        && GetAsyncKeyState(VK_RBUTTON as i32) >= 0;
                    WIN_DOWN = 0;
                    SOLO = false;
                    if solo && !TARGET.is_null() && replace_release(key) {
                        PostMessageW(TARGET, OPEN_START, 0, 0);
                        return 1;
                    }
                }
            } else if down {
                SOLO = false;
            }
        }
    }
    CallNextHookEx(null_mut(), code, message, info)
}

impl App {
    pub unsafe fn configure_win_start(&mut self) -> bool {
        if !self.config.win_start {
            if !self.win_start_hook.is_null() {
                UnhookWindowsHookEx(self.win_start_hook);
                self.win_start_hook = null_mut();
            }
        } else if self.win_start_hook.is_null() {
            self.win_start_hook = register(self.controller);
            if self.win_start_hook.is_null() {
                self.config.win_start = false;
                return false;
            }
        }
        true
    }

    pub unsafe fn open_start_with_key(&mut self) {
        if !self.config.win_start {
            return;
        }
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONULL);
        let i = self
            .surfaces
            .iter()
            .position(|surface| {
                MonitorFromRect(&surface.monitor.rect, MONITOR_DEFAULTTONULL) == monitor
            })
            .or_else(|| {
                self.surfaces
                    .iter()
                    .position(|surface| surface.monitor.primary)
            });
        if let Some(i) = i {
            self.toggle_panel(i, panels::Kind::Start);
        }
    }
}
