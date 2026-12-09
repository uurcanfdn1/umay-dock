use super::*;
pub struct Palette {
    pub surface: u32,
    pub accent: u32,
    pub light: bool,
}
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let mut c = 0xff000000;
    for shift in [0, 8, 16] {
        let x = ((a >> shift) & 255) as f32;
        let y = ((b >> shift) & 255) as f32;
        c |= ((x + (y - x) * t.clamp(0., 1.)).round() as u32) << shift;
    }
    c
}
pub fn alpha(c: u32, a: u8) -> u32 {
    (c & 0xffffff) | ((a as u32) << 24)
}
pub fn transparent_tint(color: u32, transparency: u8) -> u32 {
    alpha(color, ((100 - transparency.min(100)) as f32 * 2.55) as u8)
}
pub fn frost_tint(tint: u32, frosted: bool) -> u32 {
    if frosted {
        alpha(tint, ((tint >> 24) * 4 / 5) as u8)
    } else {
        tint
    }
}
pub fn bright(c: u32) -> bool {
    let r = ((c >> 16) & 255) as f32;
    let g = ((c >> 8) & 255) as f32;
    let b = (c & 255) as f32;
    r * 0.2126 + g * 0.7152 + b * 0.0722 > 155.
}
pub fn foreground(c: u32) -> u32 {
    if bright(c) {
        0xff14161b
    } else {
        0xfff2f3f7
    }
}
pub fn muted(c: u32) -> u32 {
    mix(c, foreground(c), 0.62)
}
pub fn system() -> Palette {
    unsafe {
        let mut color = 0xff0078d4;
        let mut opaque = 0;
        let _ = windows_sys::Win32::Graphics::Dwm::DwmGetColorizationColor(&mut color, &mut opaque);
        let mut light = 0u32;
        let mut size = 4;
        let _ = RegGetValueW(
            HKEY_CURRENT_USER,
            wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr(),
            wide("SystemUsesLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            &mut light as *mut _ as _,
            &mut size,
        );
        let base = if light != 0 { 0xfff4f4f6 } else { 0xff141416 };
        Palette {
            surface: mix(base, color, if light != 0 { 0.05 } else { 0.09 }),
            accent: color | 0xff000000,
            light: light != 0,
        }
    }
}

/// Set Windows' app and system light/dark preference for the current account.
/// This is only called after the user explicitly chooses Light/Dark in Umay;
/// startup and WM_SETTINGCHANGE never write Windows preferences.
pub fn set_windows_color_mode(light: bool) -> Result<(), String> {
    unsafe {
        let mut key = null_mut();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr(),
            0,
            null(),
            0,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            null(),
            &mut key,
            null_mut(),
        );
        if status != ERROR_SUCCESS {
            return Err(format!("Windows kişiselleştirme ayarları açılamadı ({}).", status));
        }

        let names = [wide("AppsUseLightTheme"), wide("SystemUsesLightTheme")];
        let read_original = |name: &[u16]| -> Option<u32> {
            let mut value = 0u32;
            let mut size = std::mem::size_of::<u32>() as u32;
            if RegGetValueW(key, null(), name.as_ptr(), RRF_RT_REG_DWORD,
                null_mut(), (&mut value as *mut u32).cast(), &mut size) == ERROR_SUCCESS {
                Some(value)
            } else { None }
        };
        let originals = [read_original(&names[0]), read_original(&names[1])];
        let chosen: u32 = u32::from(light);
        let write = |name: &[u16], value: u32| -> u32 {
            RegSetValueExW(key, name.as_ptr(), 0, REG_DWORD,
                (&value as *const u32).cast(), std::mem::size_of::<u32>() as u32)
        };
        let first = write(&names[0], chosen);
        let second = if first == ERROR_SUCCESS { write(&names[1], chosen) } else { first };
        if second != ERROR_SUCCESS {
            // A partially applied theme should not leave Windows in mixed mode.
            if first == ERROR_SUCCESS {
                if let Some(original) = originals[0] {
                    let _ = write(&names[0], original);
                } else {
                    let _ = RegDeleteValueW(key, names[0].as_ptr());
                }
            }
            RegCloseKey(key);
            return Err(format!("Windows tema tercihi kaydedilemedi ({}).", second));
        }
        RegCloseKey(key);

        // Inform Explorer and other apps. A bounded timeout prevents a
        // nonresponsive window from freezing the Umay settings interface.
        let notice = wide("ImmersiveColorSet");
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            notice.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            1000,
            null_mut(),
        );
        Ok(())
    }
}
pub fn normalize_accent(c: u32) -> u32 {
    let max = [(c >> 16) & 255, (c >> 8) & 255, c & 255]
        .into_iter()
        .max()
        .unwrap_or(255);
    if max < 120 {
        mix(c, 0xffffffff, 0.4)
    } else {
        c | 0xff000000
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blend_stays_in_rgb_channels() {
        assert_eq!(mix(0xff000000, 0xffffffff, 0.5), 0xff808080);
        assert_eq!(mix(0xff112233, 0xffffffff, 0.), 0xff112233);
    }
    #[test]
    fn text_contrast_changes_with_surface() {
        assert_eq!(foreground(0xffffffff), 0xff14161b);
        assert_eq!(foreground(0xff000000), 0xfff2f3f7);
    }
}
