use super::*;
use std::cell::Cell;
use windows::{
    core::{implement, Interface, Ref, Result, PCWSTR},
    Win32::{
        Foundation::{HWND as NativeHwnd, POINTL},
        System::{
            Com::{
                CoCreateInstance, CoTaskMemFree, IDataObject, IPersistFile, CLSCTX_INPROC_SERVER,
                DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL,
            },
            Ole::{
                IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
                CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE,
            },
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::Shell::{
            ILIsEqual, IShellItem, IShellItemArray, IShellLinkW,
            SHCreateShellItemArrayFromDataObject, SHGetIDListFromObject, ShellLink,
            SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY,
        },
    },
};

pub enum DropItem {
    File(String),
    Shell(IShellItem),
}

const DOCK: usize = 0;
pub const SHELF: usize = 1;
pub const START: usize = 2;
unsafe fn display(item: &IShellItem, kind: windows::Win32::UI::Shell::SIGDN) -> Result<String> {
    let p = item.GetDisplayName(kind)?;
    let s = p.to_string();
    CoTaskMemFree(Some(p.0 as _));
    Ok(s?)
}
#[cfg(test)]
pub unsafe fn collect(data: &IDataObject) -> Vec<DropItem> {
    collect_for(data, false)
}
pub(crate) unsafe fn collect_for(data: &IDataObject, shelf: bool) -> Vec<DropItem> {
    if file_shelf::SENDING.with(std::cell::Cell::get) {
        return Vec::new();
    }
    if shelf {
        let files = drop_files(data);
        if !files.is_empty() {
            return files;
        }
    }
    let Ok(items) = SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(data) else {
        return drop_files(data)
            .into_iter()
            .filter(|item| matches!(item, DropItem::File(path) if apps::supported(path)))
            .collect();
    };
    let mut out = Vec::new();
    for n in 0..items.GetCount().unwrap_or(0).min(48) {
        if let Ok(item) = items.GetItemAt(n) {
            match display(&item, SIGDN_FILESYSPATH) {
                Ok(path) if shelf || apps::supported(&path) => out.push(DropItem::File(path)),
                Ok(_) => {}
                Err(_) if !shelf => out.push(DropItem::Shell(item)),
                Err(_) => {}
            }
        }
    }
    out
}
unsafe fn drop_files(data: &IDataObject) -> Vec<DropItem> {
    let Ok(mut medium) = data.GetData(&FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0 as u32,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }) else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    if medium.tymed == TYMED_HGLOBAL.0 as u32 {
        let handle = medium.u.hGlobal.0 as HDROP;
        if !handle.is_null() {
            for i in 0..DragQueryFileW(handle, u32::MAX, null_mut(), 0).min(48) {
                let len = DragQueryFileW(handle, i, null_mut(), 0);
                let mut path = vec![0; len as usize + 1];
                let len = DragQueryFileW(handle, i, path.as_mut_ptr(), len + 1);
                let path = String::from_utf16_lossy(&path[..len as usize]);
                if std::path::Path::new(&path).is_absolute() {
                    paths.push(DropItem::File(path));
                }
            }
        }
    }
    ReleaseStgMedium(&mut medium);
    paths
}
fn effect(offered: DROPEFFECT, allowed: bool) -> DROPEFFECT {
    if !allowed {
        DROPEFFECT_NONE
    } else if offered.0 & DROPEFFECT_LINK.0 != 0 {
        DROPEFFECT_LINK
    } else if offered.0 & DROPEFFECT_COPY.0 != 0 {
        DROPEFFECT_COPY
    } else {
        DROPEFFECT_NONE
    }
}
#[implement(IDropTarget)]
struct Receiver {
    controller: usize,
    target: usize,
    allowed: Cell<bool>,
}
impl IDropTarget_Impl for Receiver_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        result: *mut DROPEFFECT,
    ) -> Result<()> {
        unsafe {
            let valid = data
                .as_ref()
                .is_some_and(|d| !collect_for(d, self.target == SHELF).is_empty());
            self.allowed.set(valid);
            if self.target == SHELF && valid {
                PostMessageW(self.controller as HWND, file_shelf::HOVER_DROP, 1, 0);
            }
            if !result.is_null() {
                *result = effect(*result, valid);
            }
            Ok(())
        }
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, result: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            if !result.is_null() {
                *result = effect(*result, self.allowed.get());
            }
            Ok(())
        }
    }
    fn DragLeave(&self) -> Result<()> {
        self.allowed.set(false);
        if self.target == SHELF {
            unsafe {
                PostMessageW(self.controller as HWND, file_shelf::HOVER_DROP, 0, 0);
            }
        }
        Ok(())
    }
    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        result: *mut DROPEFFECT,
    ) -> Result<()> {
        unsafe {
            let items = data
                .as_ref()
                .map(|d| collect_for(d, self.target == SHELF))
                .unwrap_or_default();
            let chosen = if result.is_null() {
                DROPEFFECT_NONE
            } else {
                effect(*result, !items.is_empty())
            };
            if chosen != DROPEFFECT_NONE {
                let payload = Box::into_raw(Box::new(items));
                if PostMessageW(
                    self.controller as HWND,
                    DROP_ITEMS,
                    self.target,
                    payload as isize,
                ) == 0
                {
                    drop(Box::from_raw(payload));
                    if !result.is_null() {
                        *result = DROPEFFECT_NONE;
                    }
                } else if !result.is_null() {
                    *result = chosen;
                }
            } else if !result.is_null() {
                *result = DROPEFFECT_NONE;
            }
            self.allowed.set(false);
            if self.target == SHELF {
                PostMessageW(self.controller as HWND, file_shelf::HOVER_DROP, 0, 0);
            }
            Ok(())
        }
    }
}
pub unsafe fn register(hwnd: HWND, controller: HWND) -> bool {
    register_target(hwnd, controller, DOCK)
}
pub unsafe fn register_shelf(hwnd: HWND, controller: HWND) -> bool {
    register_target(hwnd, controller, SHELF)
}
pub unsafe fn register_start(hwnd: HWND, controller: HWND) -> bool {
    register_target(hwnd, controller, START)
}
unsafe fn register_target(hwnd: HWND, controller: HWND, target: usize) -> bool {
    let receiver: IDropTarget = Receiver {
        controller: controller as usize,
        target,
        allowed: Cell::new(false),
    }
    .into();
    RegisterDragDrop(NativeHwnd(hwnd), &receiver).is_ok()
}
pub unsafe fn revoke(hwnd: HWND) {
    let _ = RevokeDragDrop(NativeHwnd(hwnd));
}
pub unsafe fn persist_shell(item: &IShellItem) -> Option<String> {
    let result = || -> Result<String> {
        let pidl = SHGetIDListFromObject(item)?;
        let create = || -> Result<String> {
            let name = display(item, SIGDN_NORMALDISPLAY)?
                .chars()
                .filter(|c| !c.is_control() && !"<>:\"/\\|?*".contains(*c))
                .collect::<String>();
            let name = if name.is_empty() {
                "Uygulama".into()
            } else {
                name
            };
            let dir = apps::shortcut_dir();
            let _ = std::fs::create_dir_all(&dir);
            for n in 0..100 {
                let path = dir.join(if n == 0 {
                    format!("{name}.lnk")
                } else {
                    format!("{name} ({n}).lnk")
                });
                let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                let file: IPersistFile = link.cast()?;
                if path.exists() {
                    if file
                        .Load(
                            PCWSTR(wide(&path.to_string_lossy()).as_ptr()),
                            windows::Win32::System::Com::STGM_READ,
                        )
                        .is_ok()
                    {
                        if let Ok(existing) = link.GetIDList() {
                            let equal = ILIsEqual(existing, pidl).as_bool();
                            CoTaskMemFree(Some(existing as _));
                            if equal {
                                return Ok(path.to_string_lossy().into_owned());
                            }
                        }
                    }
                    continue;
                }
                link.SetIDList(pidl)?;
                file.Save(PCWSTR(wide(&path.to_string_lossy()).as_ptr()), true)?;
                return Ok(path.to_string_lossy().into_owned());
            }
            Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                0x80004005u32 as i32,
            )))
        };
        let out = create();
        CoTaskMemFree(Some(pidl as _));
        out
    };
    result().ok()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pinning_never_moves_original() {
        assert_eq!(effect(DROPEFFECT(7), true), DROPEFFECT_LINK);
        assert_eq!(effect(DROPEFFECT_COPY, true), DROPEFFECT_COPY);
        assert_eq!(effect(DROPEFFECT(2), true), DROPEFFECT_NONE);
        assert_eq!(effect(DROPEFFECT(7), false), DROPEFFECT_NONE);
    }
    #[test]
    fn accepts_real_windows_shell_drag_data() {
        unsafe {
            windows::Win32::System::Ole::OleInitialize(None).unwrap();
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                wide("STATIC").as_ptr(),
                wide("Kenar drop test").as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!hwnd.is_null());
            assert!(register(hwnd, hwnd));
            revoke(hwnd);
            assert!(register_start(hwnd, hwnd));
            revoke(hwnd);
            {
                use windows::Win32::UI::Shell::{
                    BHID_DataObject, SHCreateItemFromParsingName,
                    SHCreateShellItemArrayFromShellItem,
                };
                let exe = PathBuf::from(
                    std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()),
                )
                .join("explorer.exe");
                let item: IShellItem = SHCreateItemFromParsingName(
                    PCWSTR(wide(&exe.to_string_lossy()).as_ptr()),
                    None,
                )
                .unwrap();
                let array: IShellItemArray = SHCreateShellItemArrayFromShellItem(&item).unwrap();
                let data: IDataObject = array.BindToHandler(None, &BHID_DataObject).unwrap();
                let received = collect(&data);
                assert_eq!(received.len(), 1);
                match &received[0] {
                    DropItem::File(path) => assert_eq!(
                        std::fs::canonicalize(path).unwrap(),
                        std::fs::canonicalize(exe).unwrap()
                    ),
                    _ => panic!("expected executable path"),
                };
                let receiver: IDropTarget = Receiver {
                    controller: hwnd as usize,
                    target: START,
                    allowed: Cell::new(false),
                }
                .into();
                let mut chosen = DROPEFFECT_LINK;
                receiver
                    .Drop(&data, MODIFIERKEYS_FLAGS(0), POINTL::default(), &mut chosen)
                    .unwrap();
                assert_eq!(chosen, DROPEFFECT_LINK);
                let mut posted = MSG::default();
                assert_ne!(
                    PeekMessageW(&mut posted, hwnd, DROP_ITEMS, DROP_ITEMS, PM_REMOVE),
                    0
                );
                let items = Box::from_raw(posted.lParam as *mut Vec<DropItem>);
                assert_eq!(posted.wParam, START);
                assert!(matches!(&items[..], [DropItem::File(path)] if apps::supported(path)));
            }
            DestroyWindow(hwnd);
            windows::Win32::System::Ole::OleUninitialize();
        }
    }
}
