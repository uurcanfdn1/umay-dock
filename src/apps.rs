use super::*;
use windows::{
    core::{Interface, PCWSTR},
    Win32::{
        Foundation::PROPERTYKEY,
        System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ},
        UI::{
            Controls::IImageList,
            Shell::{
                Common::ITEMIDLIST, IShellItem, IShellItem2, IShellLinkW,
                PropertiesSystem::IPropertyStore, SHCreateItemFromIDList, SHGetImageList,
                ShellLink,
            },
        },
    },
};
const APP_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: windows::core::GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};

pub fn taskbar_pins() -> Vec<String> {
    let dir = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
        .join("Microsoft/Internet Explorer/Quick Launch/User Pinned/TaskBar");
    let mut pins = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")))
        .map(|p| p.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    pins.sort();
    if pins.is_empty() {
        pins.push(explorer_path().to_string_lossy().into_owned());
        for p in [
            format!(
                "{}\\Google\\Chrome\\Application\\chrome.exe",
                std::env::var("ProgramFiles").unwrap_or_default()
            ),
            format!(
                "{}\\Microsoft\\Edge\\Application\\msedge.exe",
                std::env::var("ProgramFiles(x86)").unwrap_or_default()
            ),
        ] {
            if std::path::Path::new(&p).exists() {
                pins.push(p);
                break;
            }
        }
    }
    pins
}
unsafe fn shell_link(target: &str) -> windows::core::Result<IShellLinkW> {
    let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
    let file: IPersistFile = link.cast()?;
    file.Load(PCWSTR(wide(target).as_ptr()), STGM_READ)?;
    Ok(link)
}

pub unsafe fn store_app_id(store: &IPropertyStore) -> Option<String> {
    use windows::Win32::System::Com::{
        CoTaskMemFree,
        StructuredStorage::{PropVariantClear, PropVariantToStringAlloc},
    };
    let mut value = store.GetValue(&APP_ID).ok()?;
    let result = PropVariantToStringAlloc(&value).ok().and_then(|id| {
        let result = id.to_string().ok();
        CoTaskMemFree(Some(id.0.cast()));
        result
    });
    let _ = PropVariantClear(&mut value);
    result.filter(|id| !id.is_empty())
}

unsafe fn resolve(target: &str, link: &IShellLinkW) -> (String, Option<String>) {
    let app_id = link
        .cast::<IPropertyStore>()
        .ok()
        .and_then(|store| store_app_id(&store));
    let mut path = [0u16; 32768];
    let resolved = if link.GetPath(&mut path, null_mut(), 0).is_ok() {
        let n = path.iter().position(|x| *x == 0).unwrap_or(path.len());
        String::from_utf16_lossy(&path[..n])
    } else {
        String::new()
    };
    if resolved.is_empty() {
        return (target.into(), app_id);
    }
    // Squirrel shortcuts run an updater with --processStart <application.exe>.
    if resolved
        .rsplit('\\')
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case("Update.exe"))
    {
        let mut args = [0u16; 4096];
        if link.GetArguments(&mut args).is_ok() {
            let n = args.iter().position(|x| *x == 0).unwrap_or(args.len());
            let args = String::from_utf16_lossy(&args[..n]);
            let mut parts = args.split_whitespace();
            if let Some(name) = parts
                .find(|part| part.eq_ignore_ascii_case("--processStart"))
                .and_then(|_| parts.next())
                .map(|name| name.trim_matches('"'))
            {
                if !name.contains(['\\', '/', ':']) && name.to_ascii_lowercase().ends_with(".exe") {
                    let exe = PathBuf::from(&resolved).with_file_name(name);
                    return (exe.to_string_lossy().into_owned(), app_id);
                }
            }
        }
    }
    (resolved, app_id)
}

pub fn usage_key(app_id: Option<&str>, path: &str) -> Option<String> {
    if let Some(id) = app_id.filter(|id| !id.is_empty()) {
        return Some(format!("app:{}", id.to_lowercase()));
    }
    (!path.is_empty()).then(|| running::key(path, 0))
}

pub unsafe fn usage_keys(item: &IShellItem, path: Option<&str>) -> Vec<String> {
    let id = item.cast::<IShellItem2>().ok().and_then(|item| {
        let value = item.GetString(&APP_ID).ok()?;
        let result = value.to_string().ok();
        windows_sys::Win32::System::Com::CoTaskMemFree(value.0.cast());
        result
    });
    let mut keys = usage_key(id.as_deref(), "").into_iter().collect::<Vec<_>>();
    if let Some(path) = path {
        if let Ok(link) = shell_link(path) {
            let (file, app_id) = resolve(path, &link);
            keys.extend(usage_key(app_id.as_deref(), ""));
            if file != path { keys.extend(usage_key(None, &file)); }
        } else if std::path::Path::new(path).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) {
            keys.extend(usage_key(None, path));
        }
    }
    keys
}

struct ShellTarget(*mut ITEMIDLIST);
impl Drop for ShellTarget {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::System::Com::CoTaskMemFree(self.0.cast()) }
    }
}
impl ShellTarget {
    unsafe fn folder(&self) -> bool {
        use windows::Win32::System::SystemServices::SFGAO_FOLDER;
        SHCreateItemFromIDList::<IShellItem>(self.0)
            .and_then(|item| item.GetAttributes(SFGAO_FOLDER))
            .is_ok_and(|flags| flags.contains(SFGAO_FOLDER))
    }

    unsafe fn app_id(&self) -> Option<String> {
        let item = SHCreateItemFromIDList::<IShellItem2>(self.0).ok()?;
        let value = item.GetString(&APP_ID).ok()?;
        let app_id = value.to_string().ok().filter(|id| !id.is_empty());
        windows_sys::Win32::System::Com::CoTaskMemFree(value.0.cast());
        app_id
    }
}

fn explorer_path() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
        .join("explorer.exe")
}

pub fn explorer_key() -> String {
    running::key(&explorer_path().to_string_lossy(), 0)
}

pub fn is_explorer_id(id: Option<&str>) -> bool {
    id.is_some_and(|id| id.eq_ignore_ascii_case("Microsoft.Windows.Explorer"))
}

unsafe fn resource_icon(path: &[u16], index: i32) -> HICON {
    let mut icon = null_mut();
    PrivateExtractIconsW(path.as_ptr(), index, 128, 128, &mut icon, null_mut(), 1, 0);
    icon
}

unsafe fn shell_icon(item: *const u16, flags: u32) -> HICON {
    let mut info: SHFILEINFOW = zeroed();
    if SHGetFileInfoW(
        item,
        0,
        &mut info,
        size_of::<SHFILEINFOW>() as u32,
        flags | SHGFI_SYSICONINDEX | SHGFI_LARGEICON,
    ) != 0
    {
        if let Ok(icon) =
            SHGetImageList::<IImageList>(2).and_then(|list| list.GetIcon(info.iIcon, 1))
        {
            if !icon.0.is_null() {
                return icon.0;
            }
        }
    }
    SHGetFileInfoW(
        item,
        0,
        &mut info,
        size_of::<SHFILEINFOW>() as u32,
        flags | SHGFI_ICON | SHGFI_LARGEICON,
    );
    info.hIcon
}

unsafe fn shortcut_icon(link: &IShellLinkW) -> HICON {
    let mut path = [0u16; 32768];
    let mut index = 0;
    if link.GetIconLocation(&mut path, &mut index).is_ok() && path[0] != 0 {
        return resource_icon(&path, index);
    }
    null_mut()
}

pub unsafe fn load(config: &[String]) -> Vec<Pin> {
    let explorer_key = explorer_key();
    let mut explorer_pinned = false;
    config
        .iter()
        .filter(|p| std::path::Path::new(p.as_str()).exists())
        .take(48)
        .filter_map(|target| {
            let link = target
                .to_ascii_lowercase()
                .ends_with(".lnk")
                .then(|| shell_link(target).ok())
                .flatten();
            let (resolved, app_id) = link
                .as_ref()
                .map_or_else(|| (target.clone(), None), |link| resolve(target, link));
            let shell = link
                .as_ref()
                .and_then(|link| link.GetIDList().ok())
                .filter(|pidl| !pidl.is_null())
                .map(ShellTarget);
            let app_id = app_id.or_else(|| shell.as_ref().and_then(|item| item.app_id()));
            let folder = std::path::Path::new(&resolved).is_dir()
                || shell.as_ref().is_some_and(|item| item.folder());
            let resolved_key = running::key(&resolved, 0);
            let explorer = is_explorer_id(app_id.as_deref()) || resolved_key == explorer_key;
            let default_explorer = explorer
                && link.as_ref().is_none_or(|link| {
                    let mut arguments = [0u16; 2];
                    link.GetArguments(&mut arguments).is_ok() && arguments[0] == 0
                });
            if default_explorer && std::mem::replace(&mut explorer_pinned, true) {
                return None;
            }
            let key = if explorer || folder {
                explorer_key.clone()
            } else {
                resolved_key
            };
            let mut icon = null_mut();
            let mut image = None;
            let mut icon_source = "fallback";
            let mut use_icon = |source, candidate: HICON| {
                if candidate.is_null() {
                    return false;
                }
                if let Some(bitmap) = AppIcon::from_icon(candidate) {
                    icon = candidate;
                    image = Some(bitmap);
                    icon_source = source;
                    return true;
                }
                DestroyIcon(candidate);
                false
            };
            let has_icon = link
                .as_ref()
                .is_some_and(|link| use_icon("shortcut", shortcut_icon(link)))
                || app_id
                    .as_deref()
                    .and_then(|id| app_id_icon(id))
                    .is_some_and(|icon| use_icon("shell-package", icon))
                || resolved.to_ascii_lowercase().ends_with(".exe")
                    && use_icon("exe", resource_icon(&wide(&resolved), 0))
                || shell.as_ref().is_some_and(|item| {
                    use_icon("shell-target", shell_icon(item.0.cast(), SHGFI_PIDL))
                })
                || use_icon("shell-file", shell_icon(wide(target).as_ptr(), 0));
            if !has_icon {
                let stock = if folder {
                    SIID_FOLDER
                } else {
                    SIID_APPLICATION
                };
                let mut info: SHSTOCKICONINFO = zeroed();
                info.cbSize = size_of::<SHSTOCKICONINFO>() as u32;
                if SHGetStockIconInfo(stock, SHGSI_ICON | SHGSI_LARGEICON, &mut info) >= 0 {
                    use_icon("shell-stock", info.hIcon);
                }
            }
            Some(Pin {
                icon_source,
                package_checked: icon_source == "shell-package",
                key,
                app_id,
                transient: false,
                running: Vec::new(),
                target: target.clone(),
                process: std::path::Path::new(&resolved)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                name: std::path::Path::new(target)
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                icon,
                image,
            })
        })
        .collect()
}
pub unsafe fn pick(owner: HWND) -> Option<String> {
    choose_file(
        owner,
        "Uygulama veya kısayol\0*.exe;*.lnk;*.url\0Tüm dosyalar\0*.*\0",
        "Dock'a uygulama ekle",
    )
    .map(|path| path.to_string_lossy().into_owned())
}

pub unsafe fn choose_file(owner: HWND, filter: &str, title: &str) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let mut file = vec![0u16; 32768];
    let filter = wide(filter);
    let title = wide(title);
    let mut dialog: OPENFILENAMEW = zeroed();
    dialog.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    dialog.hwndOwner = owner;
    dialog.lpstrFilter = filter.as_ptr();
    dialog.lpstrFile = file.as_mut_ptr();
    dialog.nMaxFile = file.len() as u32;
    dialog.lpstrTitle = title.as_ptr();
    dialog.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    if GetOpenFileNameW(&mut dialog) == 0 {
        return None;
    }
    let len = file.iter().position(|c| *c == 0).unwrap_or(0);
    Some(std::ffi::OsString::from_wide(&file[..len]).into())
}

/// Ask the Windows AppsFolder for a packaged app's registered icon. Its exe
/// resource can be a different design from the icon shown on the taskbar.
pub unsafe fn process_app_id(pid: u32) -> Option<String> {
    use windows_sys::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if process.is_null() {
        return None;
    }
    let mut len = 0;
    GetApplicationUserModelId(process, &mut len, null_mut());
    if len <= 1 || len > 32768 {
        CloseHandle(process);
        return None;
    }
    let mut id = vec![0u16; len as usize];
    let status = GetApplicationUserModelId(process, &mut len, id.as_mut_ptr());
    CloseHandle(process);
    if status != 0 {
        return None;
    }
    Some(String::from_utf16_lossy(
        &id[..id.iter().position(|c| *c == 0).unwrap_or(id.len())],
    ))
}

pub unsafe fn app_id_icon(id: &str) -> Option<HICON> {
    let mut item = null_mut();
    if SHParseDisplayName(
        wide(&format!("shell:AppsFolder\\{id}")).as_ptr(),
        null_mut(),
        &mut item,
        0,
        null_mut(),
    ) < 0
    {
        return None;
    }
    let mut info: SHFILEINFOW = zeroed();
    let result = SHGetFileInfoW(
        item as _,
        0,
        &mut info,
        size_of::<SHFILEINFOW>() as u32,
        SHGFI_PIDL | SHGFI_SYSICONINDEX | SHGFI_LARGEICON,
    );
    windows_sys::Win32::System::Com::CoTaskMemFree(item as _);
    if result == 0 {
        return None;
    }
    SHGetImageList::<IImageList>(4)
        .or_else(|_| SHGetImageList::<IImageList>(2))
        .and_then(|list| list.GetIcon(info.iIcon, 1))
        .ok()
        .map(|icon| icon.0)
        .filter(|icon| !icon.is_null())
}
impl App {
    pub unsafe fn reload_pins(&mut self) {
        self.cancel_dock_press();
        self.preview.hide();
        for p in &self.pins {
            if !p.icon.is_null() {
                DestroyIcon(p.icon);
            }
        }
        self.pins = load(&self.config.pins);
        self.sync_running_apps(true);
        self.tick(true);
    }
    pub unsafe fn add_pin(&mut self, path: String) {
        if self.config.pins.len() >= 48
            || self
                .config
                .pins
                .iter()
                .any(|p| identity(p) == identity(&path))
        {
            return;
        }
        if !supported(&path) || !std::path::Path::new(&path).exists() {
            return;
        }
        let Some(path) = persist_shortcut(&path) else {
            return;
        };
        let mut config = self.config.clone();
        config.pins.push(path);
        if !config.save() {
            MessageBoxW(
                self.controller,
                wide("Dock kısayolu kaydedilemedi.").as_ptr(),
                wide("Umay Dock").as_ptr(),
                MB_OK | MB_ICONERROR,
            );
            return;
        }
        self.config = config;
        self.reload_pins();
        self.draw_settings();
    }
    pub fn dock_layout(&self, width: f32) -> behavior::DockLayout {
        self.config.dock_layout(width, self.pins.len())
    }
}
impl Config {
    pub fn dock_layout(&self, width: f32, items: usize) -> behavior::DockLayout {
        behavior::DockLayout::new(
            items,
            self.icon_size,
            self.icon_gap,
            self.dock_height,
            width,
            self.dock_padding,
        )
    }
}
pub fn supported(path: &str) -> bool {
    std::path::Path::new(path).extension().is_some_and(|e| {
        ["exe", "lnk", "url", "appref-ms"]
            .iter()
            .any(|x| e.eq_ignore_ascii_case(x))
    })
}
fn normalized(path: &str) -> String {
    std::fs::canonicalize(path)
        .unwrap_or_else(|_| PathBuf::from(path))
        .to_string_lossy()
        .replace('/', "\\")
        .to_lowercase()
}
pub unsafe fn identity(path: &str) -> String {
    if path.to_lowercase().ends_with(".lnk") {
        let get = || -> windows::core::Result<String> {
            let link = shell_link(path)?;
            let mut exe = [0u16; 32768];
            let mut args = [0u16; 32768];
            link.GetPath(&mut exe, null_mut(), 0)?;
            link.GetArguments(&mut args)?;
            let en = exe.iter().position(|c| *c == 0).unwrap_or(0);
            if en == 0 {
                return Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                    0x80004005u32 as i32,
                )));
            }
            let an = args.iter().position(|c| *c == 0).unwrap_or(0);
            Ok(format!(
                "{}\0{}",
                normalized(&String::from_utf16_lossy(&exe[..en])),
                String::from_utf16_lossy(&args[..an])
            ))
        };
        if let Ok(key) = get() {
            return key;
        }
        if let Ok(data) = std::fs::read(path) {
            use std::hash::{Hash, Hasher};
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            data.hash(&mut hash);
            return format!("shell-link:{:x}", hash.finish());
        }
    }
    if path.to_lowercase().ends_with(".exe") {
        format!("{}\0", normalized(path))
    } else {
        normalized(path)
    }
}
pub fn shortcut_dir() -> PathBuf {
    Config::path().parent().unwrap().join("shortcuts")
}
pub fn persist_shortcut(path: &str) -> Option<String> {
    persist_shortcut_in(path, &shortcut_dir())
}
fn persist_shortcut_in(path: &str, dir: &std::path::Path) -> Option<String> {
    let p = std::path::Path::new(path);
    let ext = p.extension()?.to_string_lossy();
    if !ext.eq_ignore_ascii_case("lnk")
        && !ext.eq_ignore_ascii_case("url")
        && !ext.eq_ignore_ascii_case("appref-ms")
    {
        return Some(path.into());
    }
    std::fs::create_dir_all(dir).ok()?;
    let bytes = std::fs::read(p).ok()?;
    let stem = p.file_stem()?.to_string_lossy();
    for n in 0..100 {
        let name = if n == 0 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem} ({n}).{ext}")
        };
        let dest = dir.join(name);
        if dest.exists() {
            if std::fs::read(&dest).ok().as_ref() == Some(&bytes) {
                return Some(dest.to_string_lossy().into_owned());
            }
            continue;
        }
        std::fs::write(&dest, &bytes).ok()?;
        return Some(dest.to_string_lossy().into_owned());
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_filters_applications_and_shortcuts() {
        assert!(supported("C:\\Masaüstü\\Oyun.LNK"));
        assert!(supported("C:\\App.EXE"));
        assert!(!supported("C:\\rapor.docx"));
    }
    #[test]
    fn copied_shortcut_survives_original_removal() {
        let base = std::env::temp_dir().join(format!(
            "kenar-pin-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let original = base.join("Müzik.lnk");
        let owned = base.join("owned");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(&original, b"shortcut-data").unwrap();
        let copied = persist_shortcut_in(&original.to_string_lossy(), &owned).unwrap();
        assert_eq!(
            persist_shortcut_in(&original.to_string_lossy(), &owned).unwrap(),
            copied
        );
        std::fs::remove_file(&original).unwrap();
        assert_eq!(std::fs::read(&copied).unwrap(), b"shortcut-data");
        std::fs::remove_file(copied).unwrap();
        std::fs::remove_dir(owned).unwrap();
        std::fs::remove_dir(base).unwrap();
    }
}
