//! Shared state machine for the normal and explicitly elevated Win-key hooks.
//! Stores only the current Win key state; never records ordinary keystrokes.
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_LWIN, VK_RWIN};

pub const STALE_WIN_PRESS_MS: u64 = 5_000;

#[derive(Clone, Copy, Default)]
pub struct WinPress {
    pub held: u8,
    pub delayed: u8,
    pub solo: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum KeyAction {
    Pass,
    Block,
    Open,
    /// Replay the suppressed Win DOWN together with the real chord key.
    ForwardWin(u8),
}

impl WinPress {
    pub fn reset_if_stale(&mut self, since_last_win_ms: u64) {
        if self.held != 0 && since_last_win_ms >= STALE_WIN_PRESS_MS {
            *self = Self::default();
        }
    }

    pub fn key(&mut self, key: u16, down: bool, unmodified: bool) -> KeyAction {
        let bit = match key {
            VK_LWIN => 1,
            VK_RWIN => 2,
            _ => {
                if down {
                    self.solo = false;
                    if self.delayed != 0 {
                        let pending = std::mem::take(&mut self.delayed);
                        return KeyAction::ForwardWin(pending);
                    }
                }
                return KeyAction::Pass;
            }
        };
        if down {
            if self.held & bit != 0 {
                return if self.delayed & bit != 0 {
                    KeyAction::Block
                } else {
                    KeyAction::Pass
                };
            }
            let first = self.held == 0;
            self.held |= bit;
            if first && unmodified {
                self.solo = true;
                self.delayed |= bit;
                return KeyAction::Block;
            }
            self.solo = false;
            if self.delayed != 0 {
                // Holding both Win keys alone is not a useful chord.
                self.delayed |= bit;
                return KeyAction::Block;
            }
            return KeyAction::Pass;
        }
        if self.held & bit == 0 {
            return KeyAction::Pass;
        }
        self.held &= !bit;
        if self.delayed & bit != 0 {
            self.delayed &= !bit;
            let open = self.held == 0 && self.solo && unmodified;
            if self.held == 0 {
                self.solo = false;
            }
            return if open { KeyAction::Open } else { KeyAction::Block };
        }
        if self.held == 0 {
            self.solo = false;
        }
        KeyAction::Pass
    }
}
