//! Restore a selected window using its saved placement, never the dock's monitor.
use super::*;

fn relocate_normal(normal: RECT, source: MONITORINFO, destination: MONITORINFO) -> RECT {
    // WINDOWPLACEMENT stores workspace coordinates. Convert the offset between
    // workspaces, rather than passing these coordinates directly to SetWindowPos.
    let dx = destination.rcMonitor.left - source.rcMonitor.left + source.rcWork.left
        - source.rcMonitor.left
        - (destination.rcWork.left - destination.rcMonitor.left);
    let dy = destination.rcMonitor.top - source.rcMonitor.top + source.rcWork.top
        - source.rcMonitor.top
        - (destination.rcWork.top - destination.rcMonitor.top);
    RECT {
        left: normal.left + dx,
        top: normal.top + dy,
        right: normal.right + dx,
        bottom: normal.bottom + dy,
    }
}
unsafe fn monitor_info(handle: HMONITOR) -> Option<MONITORINFO> {
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(handle, &mut info) != 0 {
        Some(info)
    } else {
        None
    }
}
pub unsafe fn activate(hwnd: HWND) -> bool {
    if IsWindow(hwnd) == 0 {
        return false;
    }
    let minimized = IsIconic(hwnd) != 0;
    let original_monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
    let info = monitor_info(original_monitor);
    let mut placement: WINDOWPLACEMENT = zeroed();
    placement.length = size_of::<WINDOWPLACEMENT>() as u32;
    let saved = GetWindowPlacement(hwnd, &mut placement) != 0;
    if minimized && saved {
        let normal_monitor = MonitorFromRect(&placement.rcNormalPosition, MONITOR_DEFAULTTONEAREST);
        if normal_monitor != original_monitor
            && GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOOLWINDOW as isize == 0
        {
            if let (Some(source), Some(destination)) = (monitor_info(normal_monitor), info) {
                placement.rcNormalPosition =
                    relocate_normal(placement.rcNormalPosition, source, destination);
            }
        }
        placement.showCmd = if placement.flags & WPF_RESTORETOMAXIMIZED != 0 {
            SW_SHOWMAXIMIZED as u32
        } else {
            SW_SHOWNORMAL as u32
        };
        placement.flags &= !WPF_ASYNCWINDOWPLACEMENT;
        // Let Windows calculate the maximized origin on the saved monitor.
        placement.ptMaxPosition = POINT { x: -1, y: -1 };
        if SetWindowPlacement(hwnd, &placement) == 0 || IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
    } else if minimized {
        ShowWindow(hwnd, SW_RESTORE);
    }
    SetForegroundWindow(hwnd);
    // Some applications choose the cursor's monitor in their restore handler.
    // Correct only this explicitly selected window, using its pre-restore monitor.
    if minimized
        && !original_monitor.is_null()
        && IsIconic(hwnd) == 0
        && MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) != original_monitor
    {
        if let Some(info) = info {
            if IsZoomed(hwnd) != 0 {
                workspace::fit_window(hwnd, info.rcWork.into());
            } else if saved {
                let offset_x =
                    if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOOLWINDOW as isize == 0 {
                        info.rcWork.left - info.rcMonitor.left
                    } else {
                        0
                    };
                let offset_y =
                    if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOOLWINDOW as isize == 0 {
                        info.rcWork.top - info.rcMonitor.top
                    } else {
                        0
                    };
                let r = placement.rcNormalPosition;
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    r.left + offset_x,
                    r.top + offset_y,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
            }
        }
    }
    let final_monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
    let preserved = original_monitor.is_null() || final_monitor == original_monitor;
    let report = serde_json::json!({"window":hwnd as usize,"was_minimized":minimized,"saved_placement":saved,"monitor_preserved":preserved,"before_monitor":info.map(|m|workspace::Area::from(m.rcMonitor)),"after_monitor":monitor_info(final_monitor).map(|m|workspace::Area::from(m.rcMonitor))});
    let _ = std::fs::write(
        Config::path().with_file_name("last-activation.json"),
        serde_json::to_vec_pretty(&report).unwrap_or_default(),
    );
    preserved
}

#[cfg(test)]
mod tests {
    use super::*;
    fn monitor(x: i32, y: i32, top: i32) -> MONITORINFO {
        MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT {
                left: x,
                top: y,
                right: x + 1920,
                bottom: y + 1080,
            },
            rcWork: RECT {
                left: x,
                top: y + top,
                right: x + 1920,
                bottom: y + 1032,
            },
            dwFlags: 0,
        }
    }
    #[test]
    fn restore_normal_position_moves_between_workspace_origins() {
        let r = RECT {
            left: 100,
            top: 100,
            right: 800,
            bottom: 600,
        };
        let moved = relocate_normal(r, monitor(0, 0, 27), monitor(1920, 0, 0));
        assert_eq!(
            (moved.left, moved.top, moved.right, moved.bottom),
            (2020, 127, 2720, 627)
        );
        let back = relocate_normal(moved, monitor(1920, 0, 0), monitor(0, 0, 27));
        assert_eq!(
            (back.left, back.top, back.right, back.bottom),
            (100, 100, 800, 600)
        );
    }
    #[test]
    fn restore_supports_left_and_above_monitors() {
        let r = RECT {
            left: 100,
            top: 100,
            right: 800,
            bottom: 600,
        };
        let moved = relocate_normal(r, monitor(0, 0, 0), monitor(-1920, -1080, 0));
        assert_eq!((moved.left, moved.top), (-1820, -980));
        assert_eq!(
            (moved.right - moved.left, moved.bottom - moved.top),
            (700, 500)
        );
    }
}
