//! Keep Explorer's icon grid aligned with the same per-monitor work areas.
use super::*;
use windows_sys::Win32::System::{
    Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory},
    Memory::*,
};
const GET_COUNT: u32 = 4169;
const GET_AREAS: u32 = 4166;
const SET_AREAS: u32 = 4161;
pub unsafe fn sync(area: RECT) {
    EnumWindows(Some(update), &area as *const _ as isize);
}
unsafe extern "system" fn update(host: HWND, data: LPARAM) -> BOOL {
    let view = FindWindowExW(host, null_mut(), wide("SHELLDLL_DefView").as_ptr(), null());
    if view.is_null() {
        return 1;
    }
    let list = FindWindowExW(view, null_mut(), wide("SysListView32").as_ptr(), null());
    if list.is_null() {
        return 1;
    }
    let target = *(data as *const RECT);
    let mut rect = target;
    let monitor = MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST);
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(monitor, &mut info) == 0 {
        return 1;
    }
    let mut origin = POINT { x: 0, y: 0 };
    ClientToScreen(list, &mut origin);
    rect.left -= origin.x;
    rect.right -= origin.x;
    rect.top -= origin.y;
    rect.bottom -= origin.y;
    let mut pid = 0;
    GetWindowThreadProcessId(list, &mut pid);
    let process = OpenProcess(
        PROCESS_VM_OPERATION
            | PROCESS_VM_READ
            | PROCESS_VM_WRITE
            | PROCESS_QUERY_LIMITED_INFORMATION,
        0,
        pid,
    );
    if process.is_null() {
        return 1;
    }
    // List-view messages above WM_USER require their RECT array in the owner
    // process. This buffer holds geometry only and is never executable.
    let remote = VirtualAllocEx(
        process,
        null(),
        size_of::<RECT>() * 16,
        MEM_COMMIT | MEM_RESERVE,
        PAGE_READWRITE,
    );
    if !remote.is_null() {
        let mut result = 0;
        let mut count = 0u32;
        if SendMessageTimeoutW(
            list,
            GET_COUNT,
            0,
            remote as isize,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            100,
            &mut result,
        ) != 0
            && ReadProcessMemory(process, remote, &mut count as *mut _ as _, 4, null_mut()) != 0
            && (1..=16).contains(&count)
        {
            let mut areas = vec![RECT::default(); count as usize];
            if SendMessageTimeoutW(
                list,
                GET_AREAS,
                count as usize,
                remote as isize,
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                100,
                &mut result,
            ) != 0
                && ReadProcessMemory(
                    process,
                    remote,
                    areas.as_mut_ptr() as _,
                    areas.len() * size_of::<RECT>(),
                    null_mut(),
                ) != 0
            {
                let center = POINT {
                    x: (info.rcMonitor.left + info.rcMonitor.right) / 2 - origin.x,
                    y: (info.rcMonitor.top + info.rcMonitor.bottom) / 2 - origin.y,
                };
                if let Some(old) = areas.iter_mut().find(|r| {
                    center.x >= r.left
                        && center.x < r.right
                        && center.y >= r.top
                        && center.y < r.bottom
                }) {
                    if (old.left, old.top, old.right, old.bottom)
                        != (rect.left, rect.top, rect.right, rect.bottom)
                    {
                        *old = rect;
                        if WriteProcessMemory(
                            process,
                            remote,
                            areas.as_ptr() as _,
                            areas.len() * size_of::<RECT>(),
                            null_mut(),
                        ) != 0
                        {
                            SendMessageTimeoutW(
                                list,
                                SET_AREAS,
                                count as usize,
                                remote as isize,
                                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                                100,
                                &mut result,
                            );
                        }
                    }
                }
            }
        }
        VirtualFreeEx(process, remote, 0, MEM_RELEASE);
    }
    CloseHandle(process);
    1
}
