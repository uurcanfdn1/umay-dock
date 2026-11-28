use super::*;
use crate::{tray_icons::Identity, tray_protocol::*};
use std::{
    collections::{HashMap, HashSet},
    mem::size_of,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Mutex, OnceLock,
    },
    thread::JoinHandle,
};
use windows_sys::{core::w, Win32::System::DataExchange::COPYDATASTRUCT};

static CALLBACKS: OnceLock<Mutex<HashMap<Identity, LiveIcon>>> = OnceLock::new();
static VISUAL_REVISION: AtomicU64 = AtomicU64::new(0);
const OBSERVER_CLASS: *const u16 = w!("KenarTrayObserver");

pub fn initialize() {
    CALLBACKS.get_or_init(Default::default);
}

#[derive(Default)]
struct OwnedIcon(usize);

impl Drop for OwnedIcon {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                DestroyIcon(self.0 as HICON);
            }
        }
    }
}

struct LiveIcon {
    registration: Registration,
    icon: OwnedIcon,
    name: String,
    hidden: bool,
    revision: u64,
}

pub struct LiveVisual {
    pub identity: Identity,
    pub pid: u32,
    pub name: String,
    pub hidden: bool,
    pub revision: u64,
    icon: OwnedIcon,
}

impl LiveVisual {
    pub fn icon(&self) -> HICON {
        self.icon.0 as HICON
    }
}

pub fn visual_revision() -> u64 {
    VISUAL_REVISION.load(Ordering::Acquire)
}

pub unsafe fn visuals(since: u64) -> (u64, Vec<LiveVisual>) {
    let Some(callbacks) = CALLBACKS.get().and_then(|callbacks| callbacks.lock().ok()) else {
        return (visual_revision(), Vec::new());
    };
    let candidates: Vec<_> = callbacks
        .iter()
        .map(|(identity, live)| {
            let visual = LiveVisual {
                identity: *identity,
                pid: live.registration.owner_pid,
                name: live.name.clone(),
                hidden: live.hidden,
                revision: live.revision,
                icon: if live.revision > since && live.icon.0 != 0 {
                    OwnedIcon(CopyIcon(live.icon.0 as HICON) as usize)
                } else {
                    OwnedIcon::default()
                },
            };
            (visual, live.registration)
        })
        .collect();
    let revision = visual_revision();
    drop(callbacks);

    // The geometry fallback calls Explorer, which can call the observer on another thread.
    let visuals = candidates
        .into_iter()
        .filter_map(|(visual, registration)| {
            (visual.hidden || live_window(visual.identity, &registration).is_some())
                .then_some(visual)
        })
        .collect();
    (revision, visuals)
}

pub struct Observer {
    shell: HWND,
    hook: HHOOK,
    module: HMODULE,
    listener: HWND,
    thread: Option<JoinHandle<()>>,
}

impl Observer {
    pub unsafe fn start(shell: HWND) -> Option<Self> {
        if shell.is_null() {
            return None;
        }
        let thread_id = GetWindowThreadProcessId(shell, null_mut());
        if thread_id == 0 {
            return None;
        }
        let app = std::env::current_exe().ok()?;
        let dll = app.with_file_name(concat!(
            "kenar_tray_observer-",
            env!("CARGO_PKG_VERSION"),
            ".dll"
        ));
        let dll = if dll.exists() {
            dll
        } else {
            app.with_file_name("kenar_tray_observer.dll")
        };
        let module = LoadLibraryExW(
            wide(&dll.to_string_lossy()).as_ptr(),
            null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if module.is_null() {
            return None;
        }
        let mut observer = Self {
            shell,
            module,
            hook: null_mut(),
            listener: null_mut(),
            thread: None,
        };
        let callback = GetProcAddress(module, c"kenar_observe_tray".as_ptr().cast())?;
        let (tx, rx) = mpsc::sync_channel(0);
        CALLBACKS.get_or_init(Default::default).lock().ok()?.clear();
        VISUAL_REVISION.fetch_add(1, Ordering::Release);
        observer.thread = Some(std::thread::spawn(move || run_listener(tx)));
        observer.listener = rx.recv().ok()? as HWND;
        if observer.listener.is_null() || SetPropW(shell, OBSERVER_PROPERTY, observer.listener) == 0
        {
            return None;
        }
        let callback: HOOKPROC = Some(std::mem::transmute(callback));
        observer.hook = SetWindowsHookExW(WH_CALLWNDPROCRET, callback, module, thread_id);
        (!observer.hook.is_null()).then_some(observer)
    }

    pub fn shell(&self) -> HWND {
        self.shell
    }
}

#[derive(Default)]
pub struct RegistrationRefresh {
    requested: HashSet<(usize, u32)>,
}

impl RegistrationRefresh {
    pub unsafe fn request(&mut self, scan: &tray_icons::Scan) {
        let message = RegisterWindowMessageW(w!("TaskbarCreated"));
        if message == 0 {
            return;
        }
        self.requested.retain(|&(window, pid)| {
            let mut current = 0;
            GetWindowThreadProcessId(window as HWND, &mut current);
            current == pid
        });
        for &(window, pid) in &scan.message_owners {
            self.request_registration(window as HWND, pid, message);
        }
        let mut guid_owners = HashSet::new();
        for icon in &scan.icons {
            if CALLBACKS
                .get()
                .and_then(|callbacks| callbacks.lock().ok())
                .is_some_and(|callbacks| {
                    callbacks.get(&icon.target.identity).is_some_and(|live| {
                        (WM_USER..=0xffff).contains(&live.registration.callback)
                    })
                })
            {
                continue;
            }
            match icon.target.identity {
                Identity::Window { owner, .. } => {
                    let hwnd = owner as usize as HWND;
                    let mut pid = 0;
                    GetWindowThreadProcessId(hwnd, &mut pid);
                    if icon.target.pids.contains(&pid) {
                        self.request_registration(hwnd, pid, message);
                    }
                }
                Identity::Guid(_) => {
                    guid_owners.extend(icon.target.pids.iter().copied());
                }
            }
        }
        // GUID registrations have no HWND in Explorer's stored icon record.
        // Ask only a recognized tray host in a matching process to re-register.
        if !guid_owners.is_empty() {
            for class in [
                w!("Electron_NotifyIconHostWindow"),
                w!("OwlElectron_NotifyIconHostWindow"),
            ] {
                let mut hwnd = null_mut();
                loop {
                    hwnd = FindWindowExW(null_mut(), hwnd, class, null());
                    if hwnd.is_null() {
                        break;
                    }
                    let mut pid = 0;
                    GetWindowThreadProcessId(hwnd, &mut pid);
                    if guid_owners.contains(&pid) {
                        self.request_registration(hwnd, pid, message);
                    }
                }
            }
        }
    }

    unsafe fn request_registration(&mut self, hwnd: HWND, pid: u32, message: u32) {
        let owner = (hwnd as usize, pid);
        if self.requested.contains(&owner) {
            return;
        }
        let mut current = 0;
        GetWindowThreadProcessId(hwnd, &mut current);
        if current != 0 && current == pid && PostMessageW(hwnd, message, 0, 0) != 0 {
            self.requested.insert(owner);
        }
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        unsafe {
            if !self.hook.is_null() {
                UnhookWindowsHookEx(self.hook);
            }
            if !self.listener.is_null() && GetPropW(self.shell, OBSERVER_PROPERTY) == self.listener
            {
                RemovePropW(self.shell, OBSERVER_PROPERTY);
            }
            if !self.listener.is_null() {
                PostMessageW(self.listener, WM_CLOSE, 0, 0);
            }
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
            FreeLibrary(self.module);
        }
    }
}

fn run_listener(ready: mpsc::SyncSender<usize>) {
    unsafe {
        let module = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpszClassName: OBSERVER_CLASS,
            lpfnWndProc: Some(listener_proc),
            hInstance: module,
            ..zeroed()
        };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            0,
            OBSERVER_CLASS,
            null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            module,
            null(),
        );
        if ready.send(window as usize).is_err() || window.is_null() {
            return;
        }
        let mut message = zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    }
}

unsafe extern "system" fn listener_proc(
    hwnd: HWND,
    message: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match message {
        WM_COPYDATA if lp != 0 => {
            let content = &*(lp as *const COPYDATASTRUCT);
            if content.dwData == REGISTRATION
                && content.cbData as usize == size_of::<Registration>()
                && !content.lpData.is_null()
                && GetPropW(wp as HWND, OBSERVER_PROPERTY) == hwnd
            {
                let event = content.lpData.cast::<Registration>().read_unaligned();
                record_registration(event);
                return 1;
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, message, wp, lp),
    }
}

fn same_owner(prior: Registration, event: &Registration) -> bool {
    prior.owner == event.owner && prior.uid == event.uid && prior.owner_pid == event.owner_pid
}

pub fn has_registration(event: &Registration) -> bool {
    let identity = Identity::from_registration(event);
    CALLBACKS
        .get()
        .and_then(|callbacks| callbacks.lock().ok())
        .is_some_and(|callbacks| {
            callbacks.iter().any(|(key, live)| {
                (*key == identity && live.registration.owner_pid == event.owner_pid)
                    || same_owner(live.registration, event)
            })
        })
}

pub unsafe fn record_registration(event: Registration) {
    let mut icon = OwnedIcon::default();
    if event.icon != 0 {
        icon = OwnedIcon(CopyIcon(event.icon as usize as HICON) as usize);
    }
    let Some(mut callbacks) = CALLBACKS.get().and_then(|callbacks| callbacks.lock().ok()) else {
        return;
    };
    let identity = Identity::from_registration(&event);
    // Some version and image updates identify a GUID icon by its original window and UID.
    let key = if event.operation == NIM_ADD || callbacks.contains_key(&identity) {
        identity
    } else {
        callbacks
            .iter()
            .find(|(_, live)| same_owner(live.registration, &event))
            .map_or(identity, |(key, _)| *key)
    };
    if event.operation == NIM_DELETE {
        if callbacks
            .get(&key)
            .is_some_and(|live| live.registration.owner_pid == event.owner_pid)
        {
            callbacks.remove(&key);
            VISUAL_REVISION.fetch_add(1, Ordering::Release);
        }
        return;
    }
    if event.operation == NIM_SETVERSION {
        if let Some(live) = callbacks.get_mut(&key) {
            if live.registration.owner_pid == event.owner_pid {
                live.registration.version = event.version;
            }
        }
        return;
    }
    if !matches!(event.operation, NIM_ADD | NIM_MODIFY) {
        return;
    }
    if event.operation == NIM_ADD
        && callbacks
            .get(&key)
            .is_some_and(|live| !same_owner(live.registration, &event))
    {
        callbacks.remove(&key);
    }
    let is_new = !callbacks.contains_key(&key);
    let live = callbacks.entry(key).or_insert_with(|| LiveIcon {
        registration: event,
        icon: OwnedIcon::default(),
        name: String::new(),
        hidden: false,
        revision: 0,
    });
    if live.registration.owner_pid != event.owner_pid {
        return;
    }
    if event.operation == NIM_ADD {
        live.registration.version = event.version;
    }
    let mut changed = is_new;
    if (WM_USER..=0xffff).contains(&event.callback) && live.registration.callback != event.callback
    {
        live.registration.callback = event.callback;
        changed = true;
    }
    if event.accepted != 0 && live.registration.accepted == 0 {
        live.registration.accepted = event.accepted;
        changed = true;
    }
    if icon.0 != 0 {
        live.icon = icon;
        changed = true;
    }
    if event.hidden != NO_STATE && live.hidden != (event.hidden != 0) {
        live.hidden = event.hidden != 0;
        changed = true;
    }
    if let Some(units) = event
        .tip
        .get(..event.tip_len as usize)
        .filter(|units| !units.is_empty())
    {
        let name = String::from_utf16_lossy(units);
        if live.name != name {
            live.name = name;
            changed = true;
        }
    }
    if changed {
        live.revision = VISUAL_REVISION.fetch_add(1, Ordering::Release) + 1;
    }
}

unsafe fn live_window(identity: Identity, event: &Registration) -> Option<HWND> {
    let owner = event.owner as usize as HWND;
    let mut pid = 0;
    GetWindowThreadProcessId(owner, &mut pid);
    if pid == 0 || pid != event.owner_pid {
        return None;
    }

    // An accepted registration can be current even if Explorer has no screen rectangle.
    (event.accepted != 0 || identity.is_active()).then_some(owner)
}

pub unsafe fn deliver(
    target: &tray_icons::Target,
    point: POINT,
    events: &[u32],
    modern_end: u32,
) -> bool {
    let identity = target.identity;
    let Some(event) = CALLBACKS
        .get()
        .and_then(|callbacks| callbacks.lock().ok())
        .and_then(|callbacks| {
            callbacks
                .get(&identity)
                .filter(|live| !live.hidden)
                .map(|live| live.registration)
        })
    else {
        return false;
    };
    let pid = event.owner_pid;
    if !(WM_USER..=0xffff).contains(&event.callback)
        || (!target.pids.is_empty() && !target.pids.contains(&pid))
    {
        return false;
    }
    let Some(window) = live_window(identity, &event) else {
        return false;
    };
    AllowSetForegroundWindow(pid);
    let modern = event.version == NOTIFYICON_VERSION_4;
    let coordinates = point.x as u16 as usize | ((point.y as u16 as usize) << 16);
    // These apps have already handled the first click. A second activation can toggle them closed.
    if events.first() == Some(&WM_LBUTTONDBLCLK) && uses_primary_tray_click(pid) {
        return true;
    }
    let mut sent = false;
    for message in events
        .iter()
        .copied()
        .chain((modern && modern_end != 0).then_some(modern_end))
    {
        let (wp, lp) = if modern {
            (
                coordinates,
                (message | ((event.uid & 0xffff) << 16)) as LPARAM,
            )
        } else {
            (event.uid as WPARAM, message as LPARAM)
        };
        sent |= PostMessageW(window, event.callback, wp, lp) != 0;
    }
    sent
}

fn uses_primary_tray_click(pid: u32) -> bool {
    let Some(path) = (unsafe { tray_icons::process_path(pid) }) else {
        return false;
    };
    std::path::Path::new(&path).file_name().is_some_and(|exe| {
        [
            "Discord.exe",
            "DiscordPTB.exe",
            "DiscordCanary.exe",
            "ChatGPT.exe",
        ]
        .iter()
        .any(|name| exe.eq_ignore_ascii_case(name))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observed_icon_works_without_an_explorer_rectangle() {
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                w!("STATIC"),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!hwnd.is_null());
            let mut event: Registration = zeroed();
            event.operation = NIM_ADD;
            event.owner = hwnd as usize as u32;
            event.owner_pid = GetCurrentProcessId();
            event.uid = 91;
            event.callback = WM_APP + 1;
            event.hidden = NO_STATE;
            let identity = Identity::from_registration(&event);
            let target = tray_icons::Target {
                identity,
                pids: vec![event.owner_pid],
            };
            let point = POINT { x: 0, y: 0 };
            CALLBACKS.get_or_init(Default::default);
            assert!(!identity.is_active());

            record_registration(event);
            assert!(!visuals(0)
                .1
                .iter()
                .any(|visual| visual.identity == identity));
            assert!(!deliver(&target, point, &[WM_LBUTTONUP], NIN_SELECT));

            event.accepted = 1;
            record_registration(event);
            assert!(visuals(0)
                .1
                .iter()
                .any(|visual| visual.identity == identity));
            assert!(deliver(&target, point, &[WM_LBUTTONUP], NIN_SELECT));
            let mut callback: MSG = zeroed();
            assert_ne!(
                PeekMessageW(&mut callback, hwnd, WM_APP + 1, WM_APP + 1, PM_REMOVE),
                0
            );
            assert_eq!(callback.lParam, WM_LBUTTONUP as LPARAM);

            event.operation = NIM_MODIFY;
            event.hidden = 1;
            record_registration(event);
            assert!(!deliver(&target, point, &[WM_LBUTTONUP], NIN_SELECT));

            event.operation = NIM_DELETE;
            record_registration(event);
            assert!(!visuals(0)
                .1
                .iter()
                .any(|visual| visual.identity == identity));
            assert_ne!(DestroyWindow(hwnd), 0);
        }
    }
}
