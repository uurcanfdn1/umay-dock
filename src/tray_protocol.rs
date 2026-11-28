use windows_sys::{core::w, Win32::UI::Shell::*};

pub const OBSERVER_PROPERTY: *const u16 = w!("Kenar.TrayObserver");
pub const REGISTRATION: usize = 0x4b54_5241;
pub const NO_STATE: u32 = u32::MAX;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Registration {
    pub operation: u32,
    pub accepted: u32,
    pub owner: u32,
    pub owner_pid: u32,
    pub uid: u32,
    pub callback: u32,
    pub version: u32,
    pub icon: u32,
    pub hidden: u32,
    pub tip_len: u32,
    pub tip: [u16; 128],
    pub guid: [u8; 16],
}

const NO_VERSION: u32 = u32::MAX;

// Explorer transports NOTIFYICONDATA using 32-bit handles on both architectures.
pub fn registration(data: &[u8]) -> Option<Registration> {
    let word = |offset| {
        Some(u32::from_le_bytes(
            data.get(offset..offset + 4)?.try_into().ok()?,
        ))
    };
    if word(0)? != 0x3475_3423 {
        return None;
    }
    let operation = word(4)?;
    let flags = word(20)?;
    let mut registration = Registration {
        operation,
        accepted: 0,
        owner: word(12)?,
        owner_pid: 0,
        uid: word(16)?,
        callback: 0,
        version: NO_VERSION,
        icon: 0,
        hidden: NO_STATE,
        tip_len: 0,
        tip: [0; 128],
        guid: [0; 16],
    };
    if flags & NIF_GUID != 0 {
        registration.guid.copy_from_slice(data.get(944..960)?);
    }
    match operation {
        NIM_ADD | NIM_MODIFY => {
            if flags & NIF_MESSAGE != 0 {
                registration.callback = word(24)?;
            }
            if flags & NIF_ICON != 0 {
                registration.icon = word(28)?;
            }
            if flags & NIF_STATE != 0 && word(292)? & NIS_HIDDEN != 0 {
                registration.hidden = u32::from(word(288)? & NIS_HIDDEN != 0);
            }
            if flags & NIF_TIP != 0 {
                let end = data.len().min(288);
                for (unit, bytes) in registration
                    .tip
                    .iter_mut()
                    .zip(data.get(32..end)?.chunks_exact(2))
                {
                    *unit = u16::from_le_bytes([bytes[0], bytes[1]]);
                    if *unit == 0 {
                        break;
                    }
                    registration.tip_len += 1;
                }
            }
            if operation == NIM_MODIFY
                && registration.callback == 0
                && registration.icon == 0
                && registration.hidden == NO_STATE
                && registration.tip_len == 0
            {
                return None;
            }
        }
        NIM_SETVERSION => registration.version = word(808)?,
        NIM_DELETE => {}
        _ => return None,
    }
    Some(registration)
}
