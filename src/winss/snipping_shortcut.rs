use std::{cell::RefCell, io, ptr::null_mut, sync::mpsc::Sender};

use windows_sys059::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RCONTROL, VK_RMENU,
            VK_RSHIFT, VK_RWIN, VK_S,
        },
        WindowsAndMessaging::{
            CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, HC_ACTION, HHOOK,
            KBDLLHOOKSTRUCT, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
        },
    },
};

const MODIFIERS: [u16; 8] = [
    VK_LWIN,
    VK_RWIN,
    VK_LSHIFT,
    VK_RSHIFT,
    VK_LCONTROL,
    VK_RCONTROL,
    VK_LMENU,
    VK_RMENU,
];

#[derive(Default)]
struct Keys {
    modifiers: u8,
    s_down: bool,
    captured: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Event {
    Pass,
    Consume,
    Trigger,
}

impl Keys {
    fn current() -> Self {
        let is_down = |key| unsafe { GetAsyncKeyState(i32::from(key)) < 0 };
        let mut state = Self {
            s_down: is_down(VK_S),
            ..Self::default()
        };
        for (index, key) in MODIFIERS.into_iter().enumerate() {
            if is_down(key) {
                state.modifiers |= 1 << index;
            }
        }
        state
    }

    fn update(&mut self, key: u16, down: bool) -> Event {
        if let Some(index) = MODIFIERS.iter().position(|&modifier| modifier == key) {
            let bit = 1 << index;
            if down {
                self.modifiers |= bit;
            } else {
                self.modifiers &= !bit;
            }
        }
        if key != VK_S {
            return Event::Pass;
        }
        if down {
            if !self.s_down {
                let win = self.modifiers & 0b0000_0011 != 0;
                let shift = self.modifiers & 0b0000_1100 != 0;
                let other = self.modifiers & 0b1111_0000 != 0;
                self.captured = win && shift && !other;
            }
            self.s_down = true;
            if self.captured {
                Event::Consume
            } else {
                Event::Pass
            }
        } else {
            self.s_down = false;
            if std::mem::take(&mut self.captured) {
                Event::Trigger
            } else {
                Event::Pass
            }
        }
    }
}

struct Binding {
    keys: Keys,
    id: u32,
    events: Sender<u32>,
    window: usize,
}

thread_local! {
    static BINDING: RefCell<Option<Binding>> = const { RefCell::new(None) };
}

pub struct SnippingShortcut(HHOOK);

impl SnippingShortcut {
    pub fn register(id: u32, events: Sender<u32>, window: usize) -> io::Result<Self> {
        let keys = Keys::current();
        let hook = unsafe {
            SetWindowsHookExW(
                WH_KEYBOARD_LL,
                Some(keyboard),
                GetModuleHandleW(std::ptr::null()),
                0,
            )
        };
        if hook.is_null() {
            return Err(io::Error::last_os_error());
        }
        BINDING.with(|slot| {
            *slot.borrow_mut() = Some(Binding {
                keys,
                id,
                events,
                window,
            })
        });
        Ok(Self(hook))
    }
}

impl Drop for SnippingShortcut {
    fn drop(&mut self) {
        unsafe {
            UnhookWindowsHookEx(self.0);
        }
        BINDING.with(|slot| *slot.borrow_mut() = None);
    }
}

unsafe extern "system" fn keyboard(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && data != 0 {
        let down = matches!(message as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        if down || matches!(message as u32, WM_KEYUP | WM_SYSKEYUP) {
            let key = (*(data as *const KBDLLHOOKSTRUCT)).vkCode as u16;
            let handled = BINDING.with(|slot| {
                let mut slot = slot.borrow_mut();
                let Some(binding) = slot.as_mut() else {
                    return false;
                };
                match binding.keys.update(key, down) {
                    Event::Pass => false,
                    Event::Consume => true,
                    Event::Trigger => {
                        let _ = binding.events.send(binding.id);
                        super::shell::wake_window(binding.window);
                        true
                    }
                }
            });
            if handled {
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), code, message, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_only_win_shift_s_and_triggers_once_on_release() {
        let mut state = Keys::default();
        assert_eq!(state.update(VK_RWIN, true), Event::Pass);
        assert_eq!(state.update(VK_LSHIFT, true), Event::Pass);
        assert_eq!(state.update(VK_LCONTROL, true), Event::Pass);
        assert_eq!(state.update(VK_S, true), Event::Pass);
        assert_eq!(state.update(VK_S, false), Event::Pass);
        state.update(VK_LCONTROL, false);
        assert_eq!(state.update(VK_S, true), Event::Consume);
        assert_eq!(state.update(VK_S, true), Event::Consume);
        state.update(VK_RWIN, false);
        assert_eq!(state.update(VK_S, false), Event::Trigger);
        assert_eq!(state.update(VK_S, false), Event::Pass);
    }

    #[test]
    fn passes_a_plain_s_that_was_already_held() {
        let mut state = Keys::default();
        assert_eq!(state.update(VK_S, true), Event::Pass);
        state.update(VK_LWIN, true);
        state.update(VK_RSHIFT, true);
        assert_eq!(state.update(VK_S, true), Event::Pass);
        assert_eq!(state.update(VK_S, false), Event::Pass);
    }
}
