//! Small synchronous HTTPS client for background workers.
use crate::wide;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
};
use windows_sys::Win32::Networking::WinHttp::*;
struct Handle(*mut c_void);

impl Handle {
    fn new(value: *mut c_void) -> Option<Self> {
        (!value.is_null()).then_some(Self(value))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

unsafe fn fetch(session: &Handle, host: &str, path: &str, limit: usize) -> Option<Vec<u8>> {
    let connection = Handle::new(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0))?;
    let request = Handle::new(WinHttpOpenRequest(
        connection.0,
        null(),
        wide(path).as_ptr(),
        null(),
        null(),
        null(),
        WINHTTP_FLAG_SECURE,
    ))?;
    let redirect_policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
    if WinHttpSetOption(
        request.0,
        WINHTTP_OPTION_REDIRECT_POLICY,
        (&redirect_policy as *const u32).cast(),
        4,
    ) == 0
        || WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0
        || WinHttpReceiveResponse(request.0, null_mut()) == 0
    {
        return None;
    }
    let mut status = 0u32;
    let mut size = 4;
    if WinHttpQueryHeaders(
        request.0,
        WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
        null(),
        (&mut status as *mut u32).cast(),
        &mut size,
        null_mut(),
    ) == 0
        || status != 200
    {
        return None;
    }
    let mut data = Vec::new();
    let mut buffer = [0u8; 8192];
    loop {
        let mut size = 0u32;
        if WinHttpReadData(
            request.0,
            buffer.as_mut_ptr().cast(),
            buffer.len() as u32,
            &mut size,
        ) == 0
        {
            return None;
        }
        if size == 0 {
            return Some(data);
        }
        if data.len() + size as usize > limit {
            return None;
        }
        data.extend_from_slice(&buffer[..size as usize]);
    }
}

pub struct Session(Handle);

impl Session {
    pub fn new() -> Option<Self> {
        unsafe {
            let session = Handle::new(WinHttpOpen(
                wide("Umay Dock").as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            ))?;
            (WinHttpSetTimeouts(session.0, 1500, 2000, 2500, 2500) != 0).then_some(Self(session))
        }
    }

    pub fn get(&self, host: &str, path: &str, limit: usize) -> Option<Vec<u8>> {
        unsafe { fetch(&self.0, host, path, limit) }
    }
}
