//! Optional, narrow high-integrity mode of the SAME Umay-Dock.exe for Win.
//!
//! The primary process remains non-elevated. An explicit Shell runas launch
//! starts this restricted code path in a separate elevated process, subject
//! to normal UAC consent. No second executable is installed.

use std::{
    cell::Cell,
    mem::size_of,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use crate::win_key_logic::{KeyAction, WinPress};
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount64, Threading::*},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const OPEN_START: u32 = WM_APP + 26;
const INPUT_MARK: usize = 0x4b45_4e41;
const HEARTBEAT_MS: u32 = 100;
const REARM_SECS: u64 = 15;

thread_local! {
    static TARGET: Cell<HWND> = const { Cell::new(null_mut()) };
    static PRESS: Cell<WinPress> = const { Cell::new(WinPress { held: 0, delayed: 0, solo: false }) };
    static LAST_WIN: Cell<u64> = const { Cell::new(0) };
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn event_name(role: &str, pid: u32) -> Vec<u16> {
    wide(&format!("Local\\UmayDock.WinKey.{role}.{pid}"))
}

/// Refuse to bind this elevated mode to a lookalike window or a different EXE.
/// Elevation is explicitly approved by the user in the Windows UAC prompt.
unsafe fn belongs_to_this_package(dock_pid: u32) -> bool {
    let Ok(expected) = std::env::current_exe() else {
        return false;
    };
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, dock_pid);
    if process.is_null() {
        return false;
    }
    let mut path = vec![0u16; 32768];
    let mut size = path.len() as u32;
    let valid = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut size) != 0;
    CloseHandle(process);
    valid && String::from_utf16_lossy(&path[..size as usize])
        .eq_ignore_ascii_case(expected.to_string_lossy().as_ref())
}

/// The mask of Win keydowns that SendInput actually queued before failure.
fn replayed_win_mask(bits: u8, inserted: usize) -> u8 {
    let mut seen = 0;
    let mut mask = 0;
    for bit in [1, 2] {
        if bits & bit != 0 {
            seen += 1;
            if inserted >= seen {
                mask |= bit;
            }
        }
    }
    mask
}

unsafe fn forward_chord(bits: u8, key: u16, scan: u32, key_flags: u32) -> (u8, bool) {
    let input = |vk, scan, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                dwExtraInfo: INPUT_MARK,
                ..Default::default()
            },
        },
    };
    let mut events = Vec::with_capacity(3);
    if bits & 1 != 0 {
        events.push(input(VK_LWIN, 0, KEYEVENTF_EXTENDEDKEY));
    }
    if bits & 2 != 0 {
        events.push(input(VK_RWIN, 0, KEYEVENTF_EXTENDEDKEY));
    }
    events.push(input(
        key,
        scan as u16,
        if key_flags & LLKHF_EXTENDED != 0 { KEYEVENTF_EXTENDEDKEY } else { 0 },
    ));
    let inserted = SendInput(
        events.len() as u32,
        events.as_ptr(),
        size_of::<INPUT>() as i32,
    ) as usize;
    (replayed_win_mask(bits, inserted), inserted == events.len())
}

unsafe extern "system" fn keyboard(code: i32, message: WPARAM, info: LPARAM) -> LRESULT {
    if code != HC_ACTION as i32 {
        return CallNextHookEx(null_mut(), code, message, info);
    }
    let raw_info = info;
    let info = &*(info as *const KBDLLHOOKSTRUCT);
    if info.dwExtraInfo == INPUT_MARK {
        return CallNextHookEx(null_mut(), code, message, raw_info);
    }
    let target = TARGET.get();
    if target.is_null() || IsWindow(target) == 0 {
        return CallNextHookEx(null_mut(), code, message, raw_info);
    }
    let key = info.vkCode as u16;
    let down = matches!(message as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
    let mut press = PRESS.get();
    if matches!(key, VK_LWIN | VK_RWIN) {
        let now = GetTickCount64();
        let last = LAST_WIN.get();
        if last != 0 {
            press.reset_if_stale(now.saturating_sub(last));
        }
        LAST_WIN.set(now);
    }
    let unmodified = matches!(key, VK_LWIN | VK_RWIN)
        && [VK_SHIFT, VK_CONTROL, VK_MENU]
            .into_iter()
            .all(|mod_key| GetAsyncKeyState(mod_key as i32) >= 0);
    let action = press.key(key, down, unmodified);
    PRESS.set(press);
    match action {
        KeyAction::Block => return 1,
        KeyAction::Open => {
            // A normal-integrity Dock may not be permitted to take keyboard
            // focus from an elevated Task Manager on its own. Try Windows'
            // documented foreground permission handoff for the user-triggered
            // Win press; failure is harmless and no focus is forced.
            let mut pid = 0;
            GetWindowThreadProcessId(target, &mut pid);
            if pid != 0 {
                AllowSetForegroundWindow(pid);
            }
            PostMessageW(target, OPEN_START, 0, 0);
            return 1;
        }
        KeyAction::ForwardWin(bits) => {
            let (inserted, all) = forward_chord(bits, key, info.scanCode, info.flags);
            if inserted != bits {
                let mut press = PRESS.get();
                press.delayed |= bits & !inserted;
                PRESS.set(press);
            }
            if all {
                return 1;
            }
        }
        KeyAction::Pass => {}
    }
    CallNextHookEx(null_mut(), code, message, raw_info)
}

unsafe fn show_error(reason: &str) {
    MessageBoxW(
        null_mut(),
        wide(reason).as_ptr(),
        wide("Umay Dock - Win Yardımcısı").as_ptr(),
        MB_OK | MB_ICONWARNING,
    );
}

pub unsafe fn run(expected_pid: u32) {
    let target = FindWindowW(
        wide("UmayDockWindow").as_ptr(),
        wide("Umay Dock Controller").as_ptr(),
    );
    if target.is_null() {
        show_error("Önce Umay Dock'un normal oturumunu başlatmalısın.");
        return;
    }
    let mut dock_pid = 0u32;
    GetWindowThreadProcessId(target, &mut dock_pid);
    if dock_pid == 0 || dock_pid != expected_pid || !belongs_to_this_package(dock_pid) {
        show_error("Win yardımcısı yalnızca kendisini başlatan Umay Dock'a bağlanabilir.");
        return;
    }
    // One elevated helper per Dock instance. Never stack global hooks.
    let lock = CreateMutexW(
        null(),
        0,
        wide(&format!("Local\\UmayDock.WinKey.Helper.{dock_pid}")).as_ptr(),
    );
    if lock.is_null() {
        return;
    }
    if GetLastError() == ERROR_ALREADY_EXISTS {
        CloseHandle(lock);
        return;
    }
    let ready = OpenEventW(EVENT_MODIFY_STATE, 0, event_name("Ready", dock_pid).as_ptr());
    const SYNCHRONIZE_ACCESS: u32 = 0x0010_0000;
    let ack = OpenEventW(SYNCHRONIZE_ACCESS, 0, event_name("Ack", dock_pid).as_ptr());
    if ready.is_null() || ack.is_null() {
        show_error("Win tuşu yardımcı bağlantısı kurulamadı; normal Umay Dock çalışmaya devam edecek.");
        if !ready.is_null() { CloseHandle(ready); }
        if !ack.is_null() { CloseHandle(ack); }
        CloseHandle(lock);
        return;
    }
    TARGET.set(target);
    let timer = SetTimer(null_mut(), 1, HEARTBEAT_MS, None);
    if timer == 0 {
        show_error("Win tuşu yardımcı zamanlayıcısı başlatılamadı.");
        CloseHandle(ready);
        CloseHandle(ack);
        CloseHandle(lock);
        return;
    }
    let mut hook: HHOOK = null_mut();
    let mut last_rearm = Instant::now();
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if msg.message == WM_TIMER && msg.wParam == timer {
            let mut current_pid = 0;
            if IsWindow(target) == 0
                || GetWindowThreadProcessId(target, &mut current_pid) == 0
                || current_pid != dock_pid
            {
                break;
            }
            // A healthy, non-privileged Dock will stop its own hook first,
            // and only then signal ACK. The high-integrity hook never races
            // its normal counterpart during a deliberate handoff.
            SetEvent(ready);
            let allowed = WaitForSingleObject(ack, 0) == WAIT_OBJECT_0;
            if !allowed {
                if !hook.is_null() {
                    UnhookWindowsHookEx(hook);
                    hook = null_mut();
                    PRESS.set(WinPress::default());
                }
            } else if hook.is_null() {
                hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), GetModuleHandleW(null()), 0);
                last_rearm = Instant::now();
                if hook.is_null() {
                    // Restore normal behavior if Windows refuses installation.
                    break;
                }
            } else if last_rearm.elapsed() >= Duration::from_secs(REARM_SECS) {
                last_rearm = Instant::now();
                let clear = GetAsyncKeyState(VK_LWIN as i32) >= 0
                    && GetAsyncKeyState(VK_RWIN as i32) >= 0;
                if clear {
                    let mut press = PRESS.get();
                    let last = LAST_WIN.get();
                    if last != 0 {
                        press.reset_if_stale(GetTickCount64().saturating_sub(last));
                    }
                    PRESS.set(press);
                    if press.held == 0 {
                        let replacement = SetWindowsHookExW(
                            WH_KEYBOARD_LL, Some(keyboard), GetModuleHandleW(null()), 0
                        );
                        if !replacement.is_null() {
                            UnhookWindowsHookEx(hook);
                            hook = replacement;
                            PRESS.set(WinPress::default());
                        }
                    }
                }
            }
        } else {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    if !hook.is_null() {
        UnhookWindowsHookEx(hook);
    }
    KillTimer(null_mut(), timer);
    CloseHandle(ready);
    CloseHandle(ack);
    CloseHandle(lock);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rapid_solo_win_remains_blocked() {
        let mut press = WinPress::default();
        for _ in 0..1000 {
            assert_eq!(press.key(VK_LWIN, true, true), KeyAction::Block);
            assert_eq!(press.key(VK_LWIN, false, true), KeyAction::Open);
        }
        assert_eq!(press.held, 0);
    }
    #[test]
    fn real_chords_are_forwarded_as_one_batch() {
        let mut press = WinPress::default();
        assert_eq!(press.key(VK_LWIN, true, true), KeyAction::Block);
        assert_eq!(press.key(b'E' as u16, true, false), KeyAction::ForwardWin(1));
        assert_eq!(replayed_win_mask(1, 1), 1);
        assert_eq!(press.key(VK_LWIN, false, true), KeyAction::Pass);
    }
}
