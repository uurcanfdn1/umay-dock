use super::*;
use std::{collections::HashMap, mem::size_of, path::Path};
use windows_sys::{core::GUID, Win32::System::Com::CLSIDFromString};

pub struct TrayIcon {
    pub name: String,
    pub app: String,
    pub image: Vec<u8>,
    path: String,
    pub target: Target,
}

pub struct Scan {
    pub icons: Vec<TrayIcon>,
    pub message_owners: Vec<(usize, u32)>,
}

struct OwnerWindow {
    hwnd: HWND,
    path: String,
    message_only: bool,
}

#[derive(Clone)]
pub struct Target {
    pub identity: Identity,
    pub pids: Vec<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Identity {
    Window { owner: u32, uid: u32 },
    Guid([u8; 16]),
}

impl Identity {
    pub fn from_registration(event: &tray_protocol::Registration) -> Self {
        if event.guid != [0; 16] {
            Self::Guid(event.guid)
        } else {
            Self::Window {
                owner: event.owner,
                uid: event.uid,
            }
        }
    }

    pub unsafe fn is_active(self) -> bool {
        match self {
            Self::Window { owner, uid } => registered(owner as usize as HWND, uid, zeroed()),
            Self::Guid(guid) => {
                registered(null_mut(), 0, std::mem::transmute::<[u8; 16], GUID>(guid))
            }
        }
    }
}

impl TrayIcon {
    /// Request the large application icon separately from the 16px Windows
    /// notification snapshot. Some apps provide only a tiny tray bitmap even
    /// though their executable contains a crisp 32px icon.
    pub unsafe fn large_app_image(&self) -> Option<TrayImage> {
        if self.path.is_empty() || !Path::new(&self.path).is_file() {
            return None;
        }
        let mut info: SHFILEINFOW = zeroed();
        let result = SHGetFileInfoW(
            wide(&self.path).as_ptr(),
            0,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        let image = if result != 0 {
            TrayImage::from_icon(info.hIcon)
        } else {
            None
        };
        if !info.hIcon.is_null() {
            DestroyIcon(info.hIcon);
        }
        // A 16px fallback returned by Windows has no additional detail.
        image.filter(|image| image.width() >= 24)
    }

    pub unsafe fn fallback_image(&self) -> Option<TrayImage> {
        if let Some(image) = TrayImage::from_png(&self.image) {
            return Some(image);
        }
        if self.path.is_empty() {
            return None;
        }
        let mut info: SHFILEINFOW = zeroed();
        SHGetFileInfoW(
            wide(&self.path).as_ptr(),
            0,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        let image = TrayImage::from_icon(info.hIcon);
        if !info.hIcon.is_null() {
            DestroyIcon(info.hIcon);
        }
        image
    }
}

pub struct TrayImage {
    pub bitmap: *mut GpBitmap,
    _stream: Option<windows::core::IUnknown>,
    _pixels: Vec<u8>,
}

impl Drop for TrayImage {
    fn drop(&mut self) {
        unsafe {
            GdipDisposeImage(self.bitmap.cast());
        }
    }
}

impl TrayImage {
    pub unsafe fn width(&self) -> u32 {
        let mut width = 0;
        if GdipGetImageWidth(self.bitmap.cast(), &mut width) == 0 { width } else { 0 }
    }

    unsafe fn from_png(bytes: &[u8]) -> Option<Self> {
        use windows::core::Interface;
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return None;
        }
        let raw = SHCreateMemStream(bytes.as_ptr(), bytes.len() as u32);
        if raw.is_null() {
            return None;
        }
        let stream = windows::core::IUnknown::from_raw(raw);
        let mut bitmap = null_mut();
        if GdipCreateBitmapFromStream(raw, &mut bitmap) != 0 {
            return None;
        }
        let icon = Self {
            bitmap,
            _stream: Some(stream),
            _pixels: Vec::new(),
        };
        let mut width = 0;
        let mut height = 0;
        GdipGetImageWidth(bitmap.cast(), &mut width);
        GdipGetImageHeight(bitmap.cast(), &mut height);
        if !(1..=256).contains(&width) || !(1..=256).contains(&height) {
            return None;
        }
        for y in 0..height as i32 {
            for x in 0..width as i32 {
                let mut pixel = 0;
                if GdipBitmapGetPixel(bitmap, x, y, &mut pixel) == 0 && pixel >> 24 != 0 {
                    return Some(icon);
                }
            }
        }
        None
    }

    pub unsafe fn from_icon(icon: HICON) -> Option<Self> {
        let (width, height) = icon_dimensions(icon)?;
        let mut pixels = rasterize_icon(icon, width, height)?;
        let mut bitmap = null_mut();
        const PIXEL_FORMAT_32BPP_PARGB: i32 = 0xE200B;
        if GdipCreateBitmapFromScan0(
            width,
            height,
            width * 4,
            PIXEL_FORMAT_32BPP_PARGB,
            pixels.as_mut_ptr(),
            &mut bitmap,
        ) != 0
        {
            return None;
        }
        Some(Self {
            bitmap,
            _stream: None,
            _pixels: pixels,
        })
    }
}

unsafe fn icon_dimensions(icon: HICON) -> Option<(i32, i32)> {
    let mut info: ICONINFO = zeroed();
    if icon.is_null() || GetIconInfo(icon, &mut info) == 0 {
        return None;
    }
    let monochrome = info.hbmColor.is_null();
    let source = if monochrome {
        info.hbmMask
    } else {
        info.hbmColor
    };
    let mut bitmap: BITMAP = zeroed();
    let result = GetObjectW(
        source,
        size_of::<BITMAP>() as i32,
        (&mut bitmap as *mut BITMAP).cast(),
    );
    for handle in [info.hbmMask, info.hbmColor]
        .into_iter()
        .filter(|handle| !handle.is_null())
    {
        DeleteObject(handle);
    }
    let height = if monochrome {
        bitmap.bmHeight / 2
    } else {
        bitmap.bmHeight
    };
    (result != 0 && (1..=256).contains(&bitmap.bmWidth) && (1..=256).contains(&height))
        .then_some((bitmap.bmWidth, height))
}

// Drawing on black and white recovers alpha for both modern alpha icons and
// older icons whose transparency is stored in the AND mask.
unsafe fn rasterize_icon(icon: HICON, width: i32, height: i32) -> Option<Vec<u8>> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..zeroed()
        },
        ..zeroed()
    };
    let dc = CreateCompatibleDC(null_mut());
    if dc.is_null() {
        return None;
    }
    let mut raw = null_mut();
    let dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut raw, null_mut(), 0);
    if dib.is_null() || raw.is_null() {
        if !dib.is_null() {
            DeleteObject(dib);
        }
        DeleteDC(dc);
        return None;
    }
    let old = SelectObject(dc, dib);
    let pixels = std::slice::from_raw_parts_mut(raw.cast::<u8>(), (width * height * 4) as usize);
    let draw = || {
        let result = DrawIconEx(dc, 0, 0, icon, width, height, 0, null_mut(), DI_NORMAL);
        GdiFlush();
        result != 0
    };
    pixels.fill(0);
    let black_ok = draw();
    let mut black = pixels.to_vec();
    pixels.fill(255);
    let white_ok = draw();
    let mut has_pixels = false;
    for (black, white) in black.chunks_exact_mut(4).zip(pixels.chunks_exact(4)) {
        let alpha = 255 - white[1].saturating_sub(black[1]);
        has_pixels |= alpha != 0;
        black[3] = alpha;
        for channel in &mut black[..3] {
            *channel = (*channel).min(alpha);
        }
    }
    SelectObject(dc, old);
    DeleteObject(dib);
    DeleteDC(dc);
    (black_ok && white_ok && has_pixels).then_some(black)
}

struct Key(HKEY);

impl Key {
    unsafe fn open(parent: HKEY, name: &[u16]) -> Option<Self> {
        let mut key = null_mut();
        (RegOpenKeyExW(parent, name.as_ptr(), 0, KEY_READ, &mut key) == ERROR_SUCCESS)
            .then_some(Self(key))
    }

    unsafe fn value(&self, name: &str, flags: u32) -> Option<Vec<u8>> {
        let name = wide(name);
        let mut len = 0;
        if RegGetValueW(
            self.0,
            null(),
            name.as_ptr(),
            flags,
            null_mut(),
            null_mut(),
            &mut len,
        ) != ERROR_SUCCESS
            || len > 256 * 1024
        {
            return None;
        }
        let mut data = vec![0; len as usize];
        if RegGetValueW(
            self.0,
            null(),
            name.as_ptr(),
            flags,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut len,
        ) != ERROR_SUCCESS
        {
            return None;
        }
        data.truncate(len as usize);
        Some(data)
    }

    unsafe fn string(&self, name: &str) -> Option<String> {
        let data = self.value(name, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ)?;
        let units: Vec<_> = data
            .chunks_exact(2)
            .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
            .take_while(|unit| *unit != 0)
            .collect();
        let value = String::from_utf16_lossy(&units);
        (!value.trim().is_empty()).then_some(value)
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

unsafe extern "system" fn collect_window(hwnd: HWND, param: LPARAM) -> BOOL {
    (*(param as *mut Vec<HWND>)).push(hwnd);
    1
}

pub(crate) unsafe fn process_path(pid: u32) -> Option<String> {
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if process.is_null() {
        return None;
    }
    let mut path = [0; 1024];
    let mut len = path.len() as u32;
    let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
    CloseHandle(process);
    (ok != 0).then(|| String::from_utf16_lossy(&path[..len as usize]))
}

fn filename(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn app_name(path: &str) -> Option<&str> {
    let exe = filename(path);
    match exe.to_ascii_lowercase().as_str() {
        "explorer.exe" | "shellhost.exe" | "kenar-alpha.exe" | "umay-dock.exe" => None,
        "googledrivefs.exe" => Some("Google Drive"),
        "radeonsoftware.exe" => Some("AMD Software: Adrenalin Edition"),
        _ => Path::new(exe).file_stem().and_then(|stem| stem.to_str()),
    }
}

fn windows_security_label(name: &str) -> bool {
    let label = name.trim().replace('İ', "i").to_lowercase();
    ["windows security", "windows güvenliği"]
        .iter()
        .any(|prefix| {
            label.strip_prefix(prefix).is_some_and(|suffix| {
                suffix.is_empty() || suffix.starts_with([' ', '\n', '\r', ':', '-', '–', '—'])
            })
        })
}

pub unsafe fn is_windows_security(name: &str, target: Option<&Target>) -> bool {
    if windows_security_label(name) {
        return true;
    }
    if let Some(target) = target.filter(|target| !target.pids.is_empty()) {
        let mut system = [0u16; 512];
        let len = GetSystemDirectoryW(system.as_mut_ptr(), system.len() as u32) as usize;
        if len == 0 || len >= system.len() {
            return false;
        }
        let expected = format!(
            "{}\\SecurityHealthSystray.exe",
            String::from_utf16_lossy(&system[..len])
        );
        return target.pids.iter().any(|&pid| {
            process_path(pid).is_some_and(|path| path.eq_ignore_ascii_case(&expected))
        });
    }
    false
}

pub unsafe fn from_live(live: &tray_callbacks::LiveVisual) -> Option<TrayIcon> {
    if live.pid == GetCurrentProcessId() {
        return None;
    }
    let path = process_path(live.pid).unwrap_or_default();
    let app = app_name(&path);
    if app.is_none() && (!path.is_empty() || live.name.trim().is_empty()) {
        return None;
    }
    let name = if live.name.trim().is_empty() {
        app?
    } else {
        &live.name
    };
    Some(TrayIcon {
        name: name.to_owned(),
        app: app.unwrap_or(name).to_owned(),
        path,
        image: Vec::new(),
        target: Target {
            identity: live.identity,
            pids: vec![live.pid],
        },
    })
}

unsafe fn icon_windows() -> HashMap<String, Vec<OwnerWindow>> {
    let mut windows: Vec<HWND> = Vec::new();
    EnumWindows(Some(collect_window), &mut windows as *mut _ as LPARAM);
    let top_level = windows.len();
    let mut message_window = null_mut();
    loop {
        message_window = FindWindowExW(HWND_MESSAGE, message_window, null(), null());
        if message_window.is_null() {
            break;
        }
        windows.push(message_window);
    }
    let mut owners = HashMap::new();
    let mut paths = HashMap::new();
    for (index, hwnd) in windows.into_iter().enumerate() {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == GetCurrentProcessId() {
            continue;
        }
        if let Some(path) = paths.entry(pid).or_insert_with(|| process_path(pid)) {
            owners
                .entry(filename(path).to_lowercase())
                .or_insert_with(Vec::new)
                .push(OwnerWindow {
                    hwnd,
                    path: path.clone(),
                    message_only: index >= top_level,
                });
        }
    }
    owners
}

unsafe fn registered(hwnd: HWND, uid: u32, guid: GUID) -> bool {
    let identifier = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: hwnd,
        uID: uid,
        guidItem: guid,
    };
    Shell_NotifyIconGetRect(&identifier, &mut zeroed()) == 0
}

pub unsafe fn read() -> Option<Scan> {
    let root = Key::open(
        HKEY_CURRENT_USER,
        &wide(r"Control Panel\NotifyIconSettings"),
    )?;
    let owners = icon_windows();
    let mut icons = Vec::new();
    let mut message_owners = Vec::new();
    for index in 0.. {
        let mut name = [0; 256];
        let mut len = name.len() as u32;
        match RegEnumKeyExW(
            root.0,
            index,
            name.as_mut_ptr(),
            &mut len,
            null(),
            null_mut(),
            null_mut(),
            null_mut(),
        ) {
            ERROR_NO_MORE_ITEMS => break,
            ERROR_SUCCESS => {}
            _ => return None,
        }
        let Some(key) = Key::open(root.0, &name) else {
            continue;
        };
        let Some(stored_path) = key.string("ExecutablePath") else {
            continue;
        };
        let exe = filename(&stored_path).to_lowercase();
        if app_name(&stored_path).is_none() {
            continue;
        }
        let stored_is_absolute = Path::new(&stored_path).is_absolute();
        let candidates =
            owners.get(&exe).into_iter().flatten().filter(|owner| {
                !stored_is_absolute || stored_path.eq_ignore_ascii_case(&owner.path)
            });
        // Hidden icons may have no screen rectangle, even when their app still has a tray host.
        message_owners.extend(candidates.clone().filter_map(|owner| {
            if !owner.message_only {
                return None;
            }
            owner_pid(owner.hwnd).map(|pid| (owner.hwnd as usize, pid))
        }));
        let (path, identity, mut pids) = if let Some(guid) = key.string("IconGuid") {
            let mut id = zeroed();
            if CLSIDFromString(wide(&guid).as_ptr(), &mut id) != 0 || !registered(null_mut(), 0, id)
            {
                continue;
            }
            let pids = candidates
                .clone()
                .filter_map(|owner| owner_pid(owner.hwnd))
                .collect::<Vec<_>>();
            (
                candidates
                    .into_iter()
                    .next()
                    .map(|owner| owner.path.clone())
                    .unwrap_or(stored_path),
                Identity::Guid(std::mem::transmute::<GUID, [u8; 16]>(id)),
                pids,
            )
        } else {
            let Some(uid) = key
                .value("UID", RRF_RT_REG_DWORD)
                .and_then(|bytes| bytes.try_into().ok())
                .map(u32::from_le_bytes)
            else {
                continue;
            };
            let Some(owner) = candidates
                .into_iter()
                .find(|owner| registered(owner.hwnd, uid, zeroed()))
            else {
                continue;
            };
            (
                owner.path.clone(),
                Identity::Window {
                    owner: owner.hwnd as usize as u32,
                    uid,
                },
                owner_pid(owner.hwnd).into_iter().collect(),
            )
        };
        let app = Path::new(filename(&path))
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or(&exe);
        let name = key
            .string("InitialTooltip")
            .unwrap_or_else(|| app_name(&path).unwrap_or(app).to_owned());
        let image = key
            .value("IconSnapShot", RRF_RT_REG_BINARY)
            .unwrap_or_default();
        pids.sort_unstable();
        pids.dedup();
        icons.push(TrayIcon {
            name,
            app: app.to_owned(),
            image,
            path,
            target: Target { identity, pids },
        });
    }
    message_owners.sort_unstable();
    message_owners.dedup();
    Some(Scan {
        icons,
        message_owners,
    })
}

unsafe fn owner_pid(hwnd: HWND) -> Option<u32> {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    (pid != 0).then_some(pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_windows_security_tray_tooltips() {
        assert!(windows_security_label(
            "Windows Güvenliği – Eylem gerekiyor"
        ));
        assert!(windows_security_label(
            "Windows Security\nActions recommended"
        ));
        assert!(windows_security_label("WINDOWS GÜVENLİĞİ"));
        assert!(!windows_security_label("Windows SecuritySuite"));
    }

    #[test]
    fn preserves_native_rgb_and_partial_alpha() {
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: 16,
                    biHeight: -16,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..zeroed()
                },
                ..zeroed()
            };
            let mut bits = null_mut();
            let color =
                CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let mask = CreateBitmap(16, 16, 1, 1, [0u8; 32].as_ptr().cast());
            assert!(!bits.is_null() && !mask.is_null());
            let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), 256);
            pixels.fill(0x80ff0000);
            pixels[0] = 0;
            let icon = CreateIconIndirect(&ICONINFO {
                fIcon: 1,
                hbmMask: mask,
                hbmColor: color,
                ..zeroed()
            });
            DeleteObject(mask);
            DeleteObject(color);
            let pixels = rasterize_icon(icon, 16, 16);
            DestroyIcon(icon);
            let pixels = pixels.expect("valid alpha icon");
            assert_eq!(&pixels[..4], &[0, 0, 0, 0]);
            assert_eq!(&pixels[4..8], &[0, 0, 128, 128]);
        }
    }

    #[test]
    fn honors_legacy_icon_masks() {
        unsafe {
            let mut and_mask = [0xffu8; 32];
            and_mask[0] = 0x7f;
            let icon = CreateIcon(
                null_mut(),
                16,
                16,
                1,
                1,
                and_mask.as_ptr(),
                [0u8; 32].as_ptr(),
            );
            let pixels = rasterize_icon(icon, 16, 16);
            DestroyIcon(icon);
            let pixels = pixels.expect("valid masked icon");
            assert_eq!(&pixels[..4], &[0, 0, 0, 255]);
            assert_eq!(&pixels[4..8], &[0, 0, 0, 0]);
        }
    }
}
