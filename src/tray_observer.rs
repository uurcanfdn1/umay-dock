mod tray_protocol;

use std::{mem::size_of, ptr::null_mut};
use tray_protocol::*;
use windows_sys::Win32::{
    Foundation::*,
    System::DataExchange::COPYDATASTRUCT,
    UI::{Shell::*, WindowsAndMessaging::*},
};

unsafe fn observe(message: &CWPRETSTRUCT) {
    let listener = GetPropW(message.hwnd, OBSERVER_PROPERTY);
    if listener.is_null() || message.lParam == 0 {
        return;
    }
    let copy = &*(message.lParam as *const COPYDATASTRUCT);
    if copy.dwData != 1 || copy.lpData.is_null() || !(28..=2048).contains(&copy.cbData) {
        return;
    }
    let Some(mut registration) = registration(std::slice::from_raw_parts(
        copy.lpData.cast(),
        copy.cbData as usize,
    )) else {
        return;
    };
    registration.accepted = u32::from(message.lResult != 0);
    if registration.accepted == 0 && registration.operation != NIM_ADD {
        return;
    }
    GetWindowThreadProcessId(
        registration.owner as usize as HWND,
        &mut registration.owner_pid,
    );
    if registration.owner_pid == 0 {
        return;
    }
    let data = COPYDATASTRUCT {
        dwData: REGISTRATION,
        cbData: size_of::<Registration>() as u32,
        lpData: (&mut registration as *mut Registration).cast(),
    };
    SendMessageTimeoutW(
        listener,
        WM_COPYDATA,
        message.hwnd as WPARAM,
        &data as *const _ as LPARAM,
        SMTO_ABORTIFHUNG | SMTO_BLOCK,
        25,
        null_mut(),
    );
}

/// Observes completed tray registration messages on Explorer's taskbar thread.
///
/// # Safety
/// Called by Windows with the WH_CALLWNDPROCRET hook ABI.
#[no_mangle]
pub unsafe extern "system" fn kenar_observe_tray(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code == HC_ACTION as i32 && lparam != 0 {
        let message = &*(lparam as *const CWPRETSTRUCT);
        if message.message == WM_COPYDATA {
            observe(message);
        }
    }
    CallNextHookEx(null_mut(), code, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_version_and_guid_from_explorer_packet() {
        let mut data = [0; 964];
        data[..4].copy_from_slice(&0x3475_3423u32.to_le_bytes());
        data[4..8].copy_from_slice(&NIM_SETVERSION.to_le_bytes());
        data[12..16].copy_from_slice(&120u32.to_le_bytes());
        data[16..20].copy_from_slice(&3u32.to_le_bytes());
        data[20..24].copy_from_slice(&NIF_GUID.to_le_bytes());
        data[808..812].copy_from_slice(&NOTIFYICON_VERSION_4.to_le_bytes());
        data[944..960].fill(7);
        let event = registration(&data).unwrap();
        assert_eq!((event.owner, event.uid, event.version), (120, 3, 4));
        assert_eq!(event.guid, [7; 16]);
        assert!(registration(&data[..944]).is_none());
    }
}
