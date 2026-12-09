use super::*;
#[cfg(test)]
use crate::win_key_logic::STALE_WIN_PRESS_MS;
use crate::win_key_logic::{KeyAction, WinPress};
use std::{cell::Cell, sync::mpsc, thread};

pub const OPEN_START: u32 = WM_APP + 26;
pub const LAUNCH_HELPER: u32 = WM_APP + 82;
const REARM_HOOK: u32 = WM_APP + 81;
// A low-level hook can be silently removed by Windows after a timeout.
// Reinstall it occasionally on its owning thread instead of treating a live
// thread as proof that the hook is still registered.
const HOOK_REARM_SECS: u64 = 15;
const INPUT_MARK: usize = 0x4b45_4e41;
const KEYBOARD_MODIFIERS: [u16; 3] = [VK_SHIFT, VK_CONTROL, VK_MENU];

fn helper_should_own_win(enabled: bool, live: bool, granted: bool, win_held: bool) -> bool {
    enabled && live && (granted || !win_held)
}

/// Two named Windows events coordinate the normal Dock and the separately
/// approved helper. No ordinary keyboard input is sent over this channel.
/// READY is an auto-reset heartbeat (helper -> Dock); ACK is manual-reset
/// (Dock -> helper) and is signaled ONLY after the normal hook is stopped.
pub struct HelperLink {
    ready: HANDLE,
    ack: HANDLE,
    last_heartbeat: Option<Instant>,
    granted: bool,
}

fn event_name(role: &str, pid: u32) -> Vec<u16> {
    wide(&format!("Local\\UmayDock.WinKey.{role}.{pid}"))
}

impl HelperLink {
    pub unsafe fn new(pid: u32) -> Option<Self> {
        let ready = CreateEventW(null(), 0, 0, event_name("Ready", pid).as_ptr());
        if ready.is_null() {
            return None;
        }
        let ack = CreateEventW(null(), 1, 0, event_name("Ack", pid).as_ptr());
        if ack.is_null() {
            CloseHandle(ready);
            return None;
        }
        Some(Self {
            ready,
            ack,
            last_heartbeat: None,
            granted: false,
        })
    }

    pub unsafe fn live(&mut self) -> bool {
        if WaitForSingleObject(self.ready, 0) == WAIT_OBJECT_0 {
            self.last_heartbeat = Some(Instant::now());
        }
        self.last_heartbeat
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(1_500))
    }

    pub unsafe fn allow_helper(&mut self, allow: bool) {
        if self.granted == allow {
            return;
        }
        self.granted = allow;
        if allow {
            SetEvent(self.ack);
        } else {
            ResetEvent(self.ack);
        }
    }

    pub fn owns_win(&self) -> bool {
        self.granted
    }
}

impl Drop for HelperLink {
    fn drop(&mut self) {
        unsafe {
            ResetEvent(self.ack);
            CloseHandle(self.ready);
            CloseHandle(self.ack);
        }
    }
}

thread_local! {
    static TARGET: Cell<HWND> = const { Cell::new(null_mut()) };
    static PRESS: Cell<WinPress> = const { Cell::new(WinPress { held: 0, delayed: 0, solo: false }) };
    static LAST_WIN_EVENT: Cell<u64> = const { Cell::new(0) };
}

pub struct HookThread {
    id: u32,
    worker: Option<thread::JoinHandle<()>>,
    last_rearm_request: Instant,
}

impl HookThread {
    fn start(controller: HWND) -> Option<Self> {
        let controller = controller as usize;
        let (ready, result) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("umay-win-key".into())
            .spawn(move || unsafe {
                let mut message = MSG::default();
                // Create the queue before publishing the thread ID to the UI.
                PeekMessageW(&mut message, null_mut(), 0, 0, PM_NOREMOVE);
                TARGET.set(controller as HWND);
                let mut hook =
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), GetModuleHandleW(null()), 0);
                if hook.is_null() {
                    let _ = ready.send(None);
                    return;
                }
                if ready.send(Some(GetCurrentThreadId())).is_ok() {
                    while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                        if message.message == REARM_HOOK {
                            // Never swap hooks while this thread is tracking a
                            // suppressed key press or Windows considers Win held.
                            // The next periodic attempt can safely retry.
                            let no_win_pressed = GetAsyncKeyState(VK_LWIN as i32) >= 0
                                && GetAsyncKeyState(VK_RWIN as i32) >= 0;
                            if no_win_pressed {
                                let mut press = PRESS.get();
                                let last = LAST_WIN_EVENT.get();
                                if last != 0 {
                                    press.reset_if_stale(GetTickCount64().saturating_sub(last));
                                    PRESS.set(press);
                                }
                            }
                            if no_win_pressed && PRESS.get().held == 0 {
                                let new_hook = SetWindowsHookExW(
                                    WH_KEYBOARD_LL,
                                    Some(keyboard),
                                    GetModuleHandleW(null()),
                                    0,
                                );
                                if !new_hook.is_null() {
                                    UnhookWindowsHookEx(hook);
                                    hook = new_hook;
                                    PRESS.set(WinPress::default());
                                }
                            }
                        } else {
                            DispatchMessageW(&message);
                        }
                    }
                }
                UnhookWindowsHookEx(hook);
            })
            .ok()?;
        match result.recv().ok().flatten() {
            Some(id) => Some(Self {
                id,
                worker: Some(worker),
                last_rearm_request: Instant::now(),
            }),
            None => {
                let _ = worker.join();
                None
            }
        }
    }

    fn maybe_rearm(&mut self) -> bool {
        if self.last_rearm_request.elapsed().as_secs() < HOOK_REARM_SECS {
            return true;
        }
        self.last_rearm_request = Instant::now();
        unsafe { PostThreadMessageW(self.id, REARM_HOOK, 0, 0) != 0 }
    }
}

impl Drop for HookThread {
    fn drop(&mut self) {
        unsafe {
            PostThreadMessageW(self.id, WM_QUIT, 0, 0);
        }
        // Do not enable a second Win hook until the old one has unhooked.
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

// SendInput may insert fewer events than requested (including only the first
// Win DOWN). Track the exact prefix so physical Win UP is never suppressed
// for an already-inserted Win DOWN, which would leave Windows thinking it is
// held. This helper is also regression-tested without injecting real keys.
fn replayed_win_mask(bits: u8, inserted: usize) -> u8 {
    let mut n = 0;
    let mut mask = 0;
    for (bit, _) in [(1, VK_LWIN), (2, VK_RWIN)] {
        if bits & bit != 0 {
            n += 1;
            if inserted >= n {
                mask |= bit;
            }
        }
    }
    mask
}

unsafe fn forward_chord(bits: u8, original_key: u16, scan_code: u32, flags: u32) -> (u8, bool) {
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
    // The original keydown is still inside WH_KEYBOARD_LL. Reinject it
    // immediately after Win DOWN in the SAME batch, and then swallow the
    // original keydown. Otherwise the real keydown can beat the replayed Win
    // to the shell and Win+E/R/L shortcuts stop working intermittently.
    events.push(input(
        original_key,
        scan_code as u16,
        if flags & LLKHF_EXTENDED != 0 {
            KEYEVENTF_EXTENDEDKEY
        } else {
            0
        },
    ));
    let inserted = SendInput(
        events.len() as u32,
        events.as_ptr(),
        size_of::<INPUT>() as i32,
    ) as usize;
    (replayed_win_mask(bits, inserted), inserted == events.len())
}

unsafe extern "system" fn keyboard(code: i32, message: WPARAM, info: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let info = &*(info as *const KBDLLHOOKSTRUCT);
        if info.dwExtraInfo != INPUT_MARK {
            let down = matches!(message as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let key = info.vkCode as u16;
            let mut press = PRESS.get();
            if matches!(key, VK_LWIN | VK_RWIN) {
                let now = GetTickCount64();
                let last = LAST_WIN_EVENT.get();
                if last != 0 {
                    press.reset_if_stale(now.saturating_sub(last));
                }
                LAST_WIN_EVENT.set(now);
            }
            // Mouse buttons are not keyboard modifiers. A held left/right click
            // must not let a standalone Win press fall through to Explorer.
            let unmodified = matches!(key, VK_LWIN | VK_RWIN)
                && KEYBOARD_MODIFIERS
                    .into_iter()
                    .all(|modifier| GetAsyncKeyState(modifier as i32) >= 0);
            let action = press.key(key, down, unmodified);
            PRESS.set(press);
            match action {
                KeyAction::Block => return 1,
                KeyAction::Open => {
                    PostMessageW(TARGET.get(), OPEN_START, 0, 0);
                    return 1;
                }
                KeyAction::ForwardWin(bits) => {
                    let (replayed, chord_replayed) =
                        forward_chord(bits, key, info.scanCode, info.flags);
                    if replayed != bits {
                        // An unsuccessful or partial SendInput must only
                        // keep keys suppressed that were NOT inserted.
                        let mut press = PRESS.get();
                        press.delayed |= bits & !replayed;
                        PRESS.set(press);
                    }
                    if chord_replayed {
                        return 1;
                    }
                }
                KeyAction::Pass => {}
            }
        }
    }
    CallNextHookEx(null_mut(), code, message, info)
}

impl App {
    pub unsafe fn launch_win_helper(&self, setup_approval: bool) {
        if self.installer_appearance.is_some() != setup_approval {
            return;
        }
        let started = self.request_win_helper();
        if let Some(preview) = &self.installer_appearance {
            preview.mark_approval_result(started);
        }
    }

    unsafe fn request_win_helper(&self) -> bool {
        if !self.config.win_start || self.win_helper.is_none() {
            return false;
        }
        let Ok(path) = std::env::current_exe() else {
            return false;
        };
        let command = format!("--win-key-helper {}", GetCurrentProcessId());
        (ShellExecuteW(
            self.controller,
            wide("runas").as_ptr(),
            wide(&path.to_string_lossy()).as_ptr(),
            wide(&command).as_ptr(),
            null(),
            SW_HIDE,
        ) as isize)
            > 32
    }

    pub unsafe fn keep_win_start_hook_alive(&mut self) {
        // Poll the privileged companion's liveness each regular Dock tick.
        // If it disappears, fall back to the normal hook automatically.
        if self.win_helper.is_some() {
            self.configure_win_start();
        }
        if self.config.win_start
            && self
                .win_start_hook
                .as_mut()
                .is_some_and(|hook| !hook.maybe_rearm())
        {
            // The hook thread itself is gone. Retry registration without
            // requiring a settings toggle or an app restart.
            self.win_start_hook = None;
            self.configure_win_start();
        }
    }

    pub unsafe fn configure_win_start(&mut self) -> bool {
        let helper_live = self.win_helper.as_mut().is_some_and(|helper| helper.live());
        let physical_win_down =
            GetAsyncKeyState(VK_LWIN as i32) < 0 || GetAsyncKeyState(VK_RWIN as i32) < 0;
        let helper_already_owns_win = self.win_helper.as_ref().is_some_and(|h| h.owns_win());
        // Initial handoff waits until Win is released. Once the helper owns
        // it, keep ACK asserted while the user holds Win; otherwise a 40 ms
        // UI tick could start a second low-integrity hook mid-keystroke.
        if helper_should_own_win(
            self.config.win_start,
            helper_live,
            helper_already_owns_win,
            physical_win_down,
        ) {
            self.win_start_hook = None;
            if let Some(helper) = &mut self.win_helper {
                helper.allow_helper(true);
            }
            return true;
        }
        if let Some(helper) = &mut self.win_helper {
            helper.allow_helper(false);
        }
        if !self.config.win_start {
            self.win_start_hook = None;
        } else if self.win_start_hook.is_none() {
            self.win_start_hook = HookThread::start(self.controller);
            if self.win_start_hook.is_none() {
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
            // A swallowed Win key does not necessarily give the controller's
            // thread permission to take foreground focus. SetForegroundWindow
            // in toggle_panel may therefore leave the previous app receiving
            // the user's next characters even though Start is visible.
            if self.panel.open == Some((i, panels::Kind::Start)) {
                self.focus_start_after_win_key();
            }
        }
    }

    unsafe fn focus_start_after_win_key(&mut self) {
        let panel = self.panel.hwnd;
        if GetForegroundWindow() != panel {
            let foreground = GetForegroundWindow();
            if !foreground.is_null() {
                let foreground_thread = GetWindowThreadProcessId(foreground, null_mut());
                let dock_thread = GetCurrentThreadId();
                // This is a direct response to the user's Win key. Briefly
                // sharing the foreground input queue permits activation if
                // Windows rejected the first attempt. Always detach before
                // processing more input, including on activation failure.
                if foreground_thread != 0
                    && foreground_thread != dock_thread
                    && AttachThreadInput(dock_thread, foreground_thread, 1) != 0
                {
                    BringWindowToTop(panel);
                    SetForegroundWindow(panel);
                    AttachThreadInput(dock_thread, foreground_thread, 0);
                }
            }
        }
        // SetFocus alone only changes focus within our own input queue. It
        // cannot redirect typing unless Start is really the foreground window.
        if GetForegroundWindow() == panel {
            SetFocus(panel);
            self.draw_panel();
        }
    }
}

#[cfg(test)]
#[test]
fn win_chords_and_dual_win_keys_do_not_open_start_or_spoil_the_next_press() {
    let mut press = WinPress::default();
    assert_eq!(press.key(VK_LWIN, true, true), KeyAction::Block);
    assert_eq!(
        press.key(b'E' as u16, true, false),
        KeyAction::ForwardWin(1)
    );
    assert_eq!(press.key(VK_LWIN, false, true), KeyAction::Pass);
    assert_eq!(press.key(VK_LWIN, true, true), KeyAction::Block);
    assert_eq!(press.key(VK_RWIN, true, true), KeyAction::Block);
    assert_eq!(press.key(VK_LWIN, false, true), KeyAction::Block);
    assert_eq!(press.key(VK_RWIN, false, true), KeyAction::Block);
    assert_eq!(press.key(VK_RWIN, true, true), KeyAction::Block);
    assert_eq!(press.key(VK_RWIN, true, true), KeyAction::Block);
    assert_eq!(press.key(VK_RWIN, false, true), KeyAction::Open);
}

#[cfg(test)]
#[test]
fn win_press_while_mouse_is_held_still_opens_start() {
    // unmodified represents keyboard modifiers only, independently of mouse state.
    assert!(!KEYBOARD_MODIFIERS.contains(&VK_LBUTTON));
    assert!(!KEYBOARD_MODIFIERS.contains(&VK_RBUTTON));
    let mut press = WinPress::default();
    assert_eq!(press.key(VK_LWIN, true, true), KeyAction::Block);
    assert_eq!(press.key(VK_LWIN, false, true), KeyAction::Open);

    // A real keyboard chord remains a chord even if the mouse is held.
    assert_eq!(press.key(VK_LWIN, true, true), KeyAction::Block);
    assert_eq!(
        press.key(b'E' as u16, true, false),
        KeyAction::ForwardWin(1)
    );
    assert_eq!(press.key(VK_LWIN, false, true), KeyAction::Pass);
}

#[cfg(test)]
#[test]
fn rapid_win_presses_never_forward_a_standalone_win_event() {
    let mut press = WinPress::default();
    for _ in 0..1000 {
        assert_eq!(press.key(VK_LWIN, true, true), KeyAction::Block);
        assert_eq!(press.key(VK_LWIN, true, true), KeyAction::Block);
        assert_eq!(press.key(VK_LWIN, false, true), KeyAction::Open);
        assert_eq!(press.key(VK_LWIN, false, true), KeyAction::Pass);
    }
    assert_eq!(press.held, 0);
    assert_eq!(press.delayed, 0);
}

#[cfg(test)]
#[test]
fn keyboard_modifier_chords_are_passed_through() {
    let mut press = WinPress::default();
    assert_eq!(press.key(VK_LWIN, true, false), KeyAction::Pass);
    assert_eq!(press.key(VK_LWIN, false, false), KeyAction::Pass);
    assert_eq!(press.key(VK_LWIN, true, true), KeyAction::Block);
    assert_eq!(press.key(VK_CONTROL, true, false), KeyAction::ForwardWin(1));
    assert_eq!(press.key(VK_LWIN, false, true), KeyAction::Pass);
}

#[cfg(test)]
#[test]
fn dual_win_keys_are_suppressed_but_a_real_chord_can_replay_both() {
    let mut press = WinPress::default();
    assert_eq!(press.key(VK_LWIN, true, true), KeyAction::Block);
    assert_eq!(press.key(VK_RWIN, true, true), KeyAction::Block);
    assert_eq!(
        press.key(b'E' as u16, true, false),
        KeyAction::ForwardWin(3)
    );
    assert_eq!(press.key(VK_LWIN, false, true), KeyAction::Pass);
    assert_eq!(press.key(VK_RWIN, false, true), KeyAction::Pass);
}

#[cfg(test)]
#[test]
fn unsuccessful_chord_replay_does_not_let_win_up_through() {
    let mut press = WinPress::default();
    assert_eq!(press.key(VK_LWIN, true, true), KeyAction::Block);
    assert_eq!(
        press.key(b'E' as u16, true, false),
        KeyAction::ForwardWin(1)
    );
    // The hook restores delayed when SendInput fails.
    press.delayed |= 1;
    assert_eq!(press.key(VK_LWIN, false, true), KeyAction::Block);
    assert_eq!(press.held, 0);
}

#[cfg(test)]
#[test]
fn partial_chord_replay_only_blocks_keys_not_injected() {
    assert_eq!(replayed_win_mask(1, 0), 0);
    assert_eq!(replayed_win_mask(1, 1), 1);
    assert_eq!(replayed_win_mask(1, 2), 1);
    assert_eq!(replayed_win_mask(3, 0), 0);
    assert_eq!(replayed_win_mask(3, 1), 1);
    assert_eq!(replayed_win_mask(3, 2), 3);
    assert_eq!(replayed_win_mask(3, 3), 3);
}

#[cfg(test)]
#[test]
fn missed_win_release_recovers_before_next_separate_press() {
    let mut press = WinPress::default();
    assert_eq!(press.key(VK_LWIN, true, true), KeyAction::Block);
    // The release was missed during a desktop/focus transition.
    press.reset_if_stale(STALE_WIN_PRESS_MS - 1);
    assert_eq!(press.held, 1);
    press.reset_if_stale(STALE_WIN_PRESS_MS);
    assert_eq!(press.held, 0);
    assert_eq!(press.delayed, 0);
    assert_eq!(press.key(VK_LWIN, true, true), KeyAction::Block);
    assert_eq!(press.key(VK_LWIN, false, true), KeyAction::Open);
}

#[cfg(test)]
#[test]
fn privileged_helper_handoff_never_restarts_normal_hook_mid_win_press() {
    assert!(!helper_should_own_win(true, true, false, true));
    assert!(helper_should_own_win(true, true, false, false));
    // Once ownership has changed, Win being held must not undo the handoff.
    assert!(helper_should_own_win(true, true, true, true));
    assert!(!helper_should_own_win(true, false, true, true));
    assert!(!helper_should_own_win(false, true, true, false));
}
