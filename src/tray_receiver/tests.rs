use super::*;
use crate::tray_icons::{Identity, Target};
use std::{mem::size_of, ptr::null};
use windows_sys::Win32::System::{StationsAndDesktops::*, Threading::*};

#[test]
fn shell_api_reaches_invisible_receiver_on_private_desktop() {
    std::thread::spawn(|| unsafe {
        let original = GetThreadDesktop(GetCurrentThreadId());
        let desktop = CreateDesktopW(
            w!("UMAY.TrayReceiverTest"),
            null(),
            null(),
            0,
            DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS,
            null(),
        );
        assert!(!desktop.is_null());
        assert_ne!(SetThreadDesktop(desktop), 0);
        assert!(explorer_taskbar().is_null());
        let receiver = Receiver::start().unwrap();
        assert_eq!(IsWindowVisible(receiver.0), 0);
        assert!(explorer_taskbar().is_null());
        let owner = CreateWindowExW(
            0,
            w!("STATIC"),
            null(),
            0,
            0,
            0,
            1,
            1,
            HWND_MESSAGE,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!owner.is_null());
        let mut refresh = tray_callbacks::RegistrationRefresh::default();
        let scan = crate::tray_icons::Scan {
            icons: Vec::new(),
            message_owners: vec![(owner as usize, GetCurrentProcessId())],
        };
        let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        refresh.request(&scan);
        refresh.request(&scan);
        let mut message = MSG::default();
        assert_ne!(
            PeekMessageW(
                &mut message,
                owner,
                taskbar_created,
                taskbar_created,
                PM_REMOVE
            ),
            0
        );
        assert_eq!(
            PeekMessageW(
                &mut message,
                owner,
                taskbar_created,
                taskbar_created,
                PM_REMOVE
            ),
            0
        );

        let id = 42;
        let callback = WM_APP + 12;
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: owner,
            uID: id,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
            uCallbackMessage: callback,
            ..Default::default()
        };
        data.szTip[..3].copy_from_slice(&[85, 77, 89]);
        assert_ne!(Shell_NotifyIconW(NIM_ADD, &data), 0);
        let identity = Identity::Window {
            owner: owner as usize as u32,
            uid: id,
        };
        let visuals = tray_callbacks::visuals(0).1;
        let visual = visuals
            .iter()
            .find(|visual| visual.identity == identity)
            .unwrap();
        assert_eq!(visual.name, "UMY");
        assert!(!visual.icon().is_null());

        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        assert_ne!(Shell_NotifyIconW(NIM_SETVERSION, &data), 0);
        let target = Target {
            identity,
            pids: vec![GetCurrentProcessId()],
        };
        let point = POINT { x: 10, y: 20 };
        assert!(tray_callbacks::deliver(
            &target,
            point,
            &[WM_LBUTTONDOWN, WM_LBUTTONUP],
            NIN_SELECT,
        ));
        assert!(tray_callbacks::deliver(
            &target,
            point,
            &[WM_LBUTTONDBLCLK, WM_LBUTTONUP],
            0,
        ));
        for expected in [
            WM_LBUTTONDOWN,
            WM_LBUTTONUP,
            NIN_SELECT,
            WM_LBUTTONDBLCLK,
            WM_LBUTTONUP,
        ] {
            assert_ne!(
                PeekMessageW(&mut message, owner, callback, callback, PM_REMOVE),
                0
            );
            assert_eq!(message.lParam as u32, expected | (id << 16));
        }
        assert!(tray_callbacks::deliver(
            &target,
            point,
            &[WM_RBUTTONUP],
            WM_CONTEXTMENU,
        ));
        assert_ne!(
            PeekMessageW(&mut message, owner, callback, callback, PM_REMOVE),
            0
        );
        assert_eq!(message.lParam as u32, WM_RBUTTONUP | (id << 16));
        assert_ne!(
            PeekMessageW(&mut message, owner, callback, callback, PM_REMOVE),
            0
        );
        assert_eq!(message.lParam as u32, WM_CONTEXTMENU | (id << 16));

        assert_ne!(Shell_NotifyIconW(NIM_DELETE, &data), 0);
        assert!(!tray_callbacks::visuals(0)
            .1
            .iter()
            .any(|visual| visual.identity == identity));
        assert_ne!(DestroyWindow(owner), 0);
        drop(receiver);
        assert!(FindWindowW(CLASS, null()).is_null());
        assert_ne!(SetThreadDesktop(original), 0);
        assert_ne!(CloseDesktop(desktop), 0);
    })
    .join()
    .unwrap();
}
