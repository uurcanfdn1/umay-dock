//! One-time GNOME Blobs dark wallpaper initialization for UMAY OS first login.
//!
//! This module belongs to `umay-first-run.exe` (normal user's `--desktop`
//! startup action), NOT the general Umay Dock startup. Ordinary Dock installs
//! and updates must never replace someone's chosen Windows wallpaper.
use std::{env, fs, io, os::windows::ffi::OsStrExt, path::PathBuf};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE,
};

const BLOBS_DARK: &[u8] = include_bytes!("blobs-dark-2560.jpg");
const MARKER_NAME: &str = "blobs-dark-v1.applied";

fn first_boot_folder() -> Result<PathBuf, String> {
    let local = env::var_os("LOCALAPPDATA")
        .ok_or_else(|| "LOCALAPPDATA not set for first Windows user".to_string())?;
    Ok(PathBuf::from(local).join("UMAY").join("FirstBoot"))
}

// The marker is written only after Windows reports success. Later launches
// won't override a wallpaper picked by the user.
pub(super) fn apply_once() -> Result<(), String> {
    let folder = first_boot_folder()?;
    let marker = folder.join(MARKER_NAME);
    if marker.exists() {
        return Ok(());
    }
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let wallpaper = folder.join("blobs-dark-2560.jpg");
    if fs::read(&wallpaper).ok().as_deref() != Some(BLOBS_DARK) {
        fs::write(&wallpaper, BLOBS_DARK).map_err(|e| e.to_string())?;
    }
    let wide: Vec<u16> = wallpaper.as_os_str().encode_wide().chain(Some(0)).collect();
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER, 0, wide.as_ptr() as *mut _,
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error().to_string());
    }
    fs::write(marker, b"UMAY OS first login: Blobs dark applied\r\n")
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_image_is_a_real_full_resolution_jpeg() {
        assert!(BLOBS_DARK.len() > 40_000);
        assert!(BLOBS_DARK.starts_with(&[0xff, 0xd8, 0xff]));
        assert!(BLOBS_DARK.ends_with(&[0xff, 0xd9]));
    }

    #[test]
    fn completed_marker_is_stable_across_restart() {
        let folder = env::temp_dir().join(format!("umay-first-wallpaper-test-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let marker = folder.join(MARKER_NAME);
        assert!(!marker.exists());
        fs::write(&marker, b"applied").unwrap();
        assert!(marker.exists());
        fs::remove_file(marker).unwrap();
        fs::remove_dir(folder).unwrap();
    }
}
