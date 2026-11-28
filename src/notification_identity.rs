use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::ERROR_INSUFFICIENT_BUFFER, Storage::Packaging::Appx::GetCurrentPackageFullName,
    System::Threading::CREATE_NO_WINDOW,
};

fn directory() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    (dir.join("Kenar.Identity.msix").is_file() && dir.join("Kenar.Identity.json").is_file())
        .then(|| dir.to_owned())
}

pub fn bundled() -> bool {
    directory().is_some()
}

pub fn register() -> bool {
    deploy(false, false)
}

pub fn register_after_install_or_update() {
    let mut length = 0;
    let packaged = unsafe { GetCurrentPackageFullName(&mut length, std::ptr::null_mut()) }
        == ERROR_INSUFFICIENT_BUFFER;
    deploy(false, packaged);
}

pub fn unregister() {
    deploy(true, true);
}

fn deploy(remove: bool, wait_for_process_exit: bool) -> bool {
    let (Some(dir), Some(system_root)) = (directory(), std::env::var_os("SystemRoot")) else {
        return false;
    };
    let Ok(identity) = std::fs::read_to_string(dir.join("Kenar.Identity.json")) else {
        return false;
    };
    let parent = if wait_for_process_exit {
        std::process::id()
    } else {
        0
    };
    let child = Command::new(
        PathBuf::from(system_root).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe"),
    )
    .args([
        "-NoLogo",
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        include_str!("notification_identity.ps1"),
    ])
    .env("KENAR_IDENTITY_DIRECTORY", dir)
    .env("KENAR_IDENTITY_METADATA", identity)
    .env("KENAR_IDENTITY_WAIT_PID", parent.to_string())
    .env("KENAR_IDENTITY_REMOVE", if remove { "1" } else { "0" })
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .creation_flags(CREATE_NO_WINDOW)
    .spawn();
    let Ok(mut child) = child else { return false };
    if wait_for_process_exit {
        return true;
    }
    // Velopack allows up to 15 seconds for the post-update callback.
    let deadline = Instant::now() + Duration::from_secs(11);
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(75)),
            Err(_) => break,
        }
    }
    if child.kill().is_ok() {
        let _ = child.wait();
    }
    false
}
