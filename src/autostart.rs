use super::*;
use std::{os::windows::process::CommandExt, process::Command};

pub fn set(on: bool) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let scheduled = std::env::var_os("SystemRoot").is_some_and(|root| {
        let mut cmd = Command::new(
            PathBuf::from(root).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe"),
        );
        cmd.args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("autostart.ps1"),
        ])
        .creation_flags(CREATE_NO_WINDOW);
        if on {
            cmd.env("UMAY_LOGON_EXE", exe.as_os_str());
        } else {
            cmd.env_remove("UMAY_LOGON_EXE");
        }
        cmd.output().is_ok_and(|output| output.status.success())
    });
    unsafe {
        if on && !scheduled {
            legacy_run(Some(&exe))
        } else {
            let legacy_removed = legacy_run(None);
            scheduled && legacy_removed
        }
    }
}

unsafe fn legacy_run(exe: Option<&std::path::Path>) -> bool {
    let mut key = null_mut();
    if RegCreateKeyExW(
        HKEY_CURRENT_USER,
        wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run").as_ptr(),
        0,
        null(),
        0,
        KEY_SET_VALUE,
        null(),
        &mut key,
        null_mut(),
    ) != 0
    {
        return false;
    }
    let name = wide("UmayDock");
    let result = if let Some(exe) = exe {
        let value = wide(&format!("\"{}\" --background --startup", exe.display()));
        RegSetValueExW(
            key,
            name.as_ptr(),
            0,
            REG_SZ,
            value.as_ptr().cast(),
            (value.len() * 2) as u32,
        )
    } else {
        RegDeleteValueW(key, name.as_ptr())
    };
    let legacy = RegDeleteValueW(key, wide("KenarAlpha").as_ptr());
    RegCloseKey(key);
    (result == ERROR_SUCCESS || exe.is_none() && result == ERROR_FILE_NOT_FOUND)
        && (legacy == ERROR_SUCCESS || legacy == ERROR_FILE_NOT_FOUND)
}
