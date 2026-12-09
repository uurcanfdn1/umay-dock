use super::*;
use std::{os::windows::process::CommandExt, sync::mpsc};
use windows::Win32::{
    System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
    UI::{Accessibility as uia, Shell as shell},
};

const ROWS: usize = 8;
const ROW_HEIGHT: f32 = 47.;
const START_WIDTH: f32 = 700.;
const START_HEIGHT: f32 = 652.;
const START_MARGIN: f32 = 30.;
const START_CONTENT: f32 = START_WIDTH - START_MARGIN * 2.;
const START_PROFILE_WIDTH: f32 = 175.;
const START_PROFILE_X: f32 = START_WIDTH - START_MARGIN - START_PROFILE_WIDTH;
const START_SEARCH_WIDTH: f32 = START_PROFILE_X - START_MARGIN - 8.;
const START_SEARCH_TEXT_WIDTH: f32 = START_SEARCH_WIDTH - 96.;
const START_ACCOUNT_MENU_W: f32 = 352.;
const START_ACCOUNT_MENU_X: f32 = START_WIDTH - START_MARGIN - START_ACCOUNT_MENU_W;
const START_ACCOUNT_MENU_Y: f32 = 79.;
const START_ACCOUNT_MENU_H: f32 = 228.;
const START_ACCOUNT_ACTION_Y: f32 = START_ACCOUNT_MENU_Y + 169.;
const START_SEARCH_FONT_SIZE: f32 = 16.;
const START_COLUMNS: usize = 5;
const START_PIN_ROWS: usize = 3;
const START_PAGE: usize = START_COLUMNS * START_PIN_ROWS;
const START_GRID_TOP: f32 = 111.;
const START_TILE_WIDTH: f32 = START_CONTENT / START_COLUMNS as f32;
const START_TILE_HEIGHT: f32 = 94.;
const START_GRID_END: f32 = START_GRID_TOP + START_PIN_ROWS as f32 * START_TILE_HEIGHT;
const START_UNGROUP_TOP: f32 = 416.;
const START_UNGROUP_BOTTOM: f32 = 593.;
const START_SEARCH_TOP: f32 = 111.;
const START_RECENT_TOP: f32 = 449.;
const START_RECENT_STEP: f32 = 48.;
const START_RECENT_WIDTH: f32 = (START_CONTENT - 18.) / 2.;
const START_FOOTER_Y: f32 = 605.;
const START_FOLDER_Y: f32 = 615.;
const START_FOLDER_WIDTH: f32 = 104.;
const START_SETTINGS_X: f32 = START_WIDTH - START_MARGIN - START_FOLDER_WIDTH;

#[derive(Clone, Copy)]
struct StartFolder {
    x: f32,
    id: windows::core::GUID,
    glyph: &'static str,
    label: &'static str,
}

fn start_folders(config: &Config) -> impl Iterator<Item = StartFolder> {
    [
        (
            config.start_documents,
            shell::FOLDERID_Documents,
            "\u{E8A5}",
            "Belgeler",
        ),
        (
            config.start_downloads,
            shell::FOLDERID_Downloads,
            "\u{E896}",
            "İndirilenler",
        ),
    ]
    .into_iter()
    .filter(|(enabled, ..)| *enabled)
    .enumerate()
    .map(|(index, (_, id, glyph, label))| StartFolder {
        x: START_SETTINGS_X - (index + 1) as f32 * (START_FOLDER_WIDTH + 7.),
        id,
        glyph,
        label,
    })
}
const TRAY_CELL: f32 = 32.;
const TRAY_PAD: f32 = 6.;
pub(super) const TRAY_ICON_MIN: f32 = 12.;
pub(super) const TRAY_ICON_MAX: f32 = 28.;
const TRAY_RADIUS: f32 = 12.;
const MAX_TRAY_PINS: usize = 8;

fn tray_key(name: &str) -> String {
    name.lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_lowercase()
}

fn tray_names_match(name: &str, snapshot: &tray_icons::TrayIcon) -> bool {
    let existing = tray_key(name);
    let tooltip = tray_key(&snapshot.name);
    let app = snapshot.app.to_lowercase();
    existing == tooltip
        || [&tooltip, &app].into_iter().any(|prefix| {
            prefix.len() >= 3
                && existing
                    .strip_prefix(prefix.as_str())
                    .is_some_and(|suffix| {
                        suffix.is_empty() || suffix.starts_with([' ', ':', '·', '-'])
                    })
        })
}

fn tray_icon_size(configured: f32, fit: f32) -> f32 {
    configured.clamp(TRAY_ICON_MIN, TRAY_ICON_MAX) * fit
}

const TRAY_READ_MARKER: &str = "Umay.TransparentTrayRead";

pub unsafe fn restore_taskbar_style(hwnd: HWND) {
    let marker = wide(TRAY_READ_MARKER);
    if GetPropW(hwnd, marker.as_ptr()).is_null() {
        return;
    }
    let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style & !(WS_EX_LAYERED as isize));
    if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_LAYERED as isize == 0 {
        RemovePropW(hwnd, marker.as_ptr());
    }
}

struct TrayGrid {
    count: usize,
    cols: usize,
    rows: usize,
    cell: f32,
    pad: f32,
}
impl TrayGrid {
    fn new(count: usize, width: f32, height: f32, max_columns: usize) -> Self {
        // The setting is the maximum number of icons per row. Fill that row
        // before wrapping instead of ignoring larger values via sqrt(count).
        let cols = count.max(1).min(max_columns.clamp(2, 12));
        let rows = count.div_ceil(cols);
        let preferred_width = cols as f32 * TRAY_CELL + 2. * TRAY_PAD;
        let preferred_height = rows as f32 * TRAY_CELL + 2. * TRAY_PAD;
        let fit = (width / preferred_width)
            .min(height / preferred_height)
            .clamp(0.01, 1.);
        Self {
            count,
            cols,
            rows,
            cell: TRAY_CELL * fit,
            pad: TRAY_PAD * fit,
        }
    }
    fn size(&self) -> (f32, f32) {
        let padding = 2. * self.pad;
        (
            self.cols as f32 * self.cell + padding,
            self.rows as f32 * self.cell + padding,
        )
    }
    fn cell_origin(&self, index: usize) -> (f32, f32) {
        (
            self.pad + (index % self.cols) as f32 * self.cell,
            self.pad + (index / self.cols) as f32 * self.cell,
        )
    }
    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let (x, y) = (x - self.pad, y - self.pad);
        if !(0. ..self.cols as f32 * self.cell).contains(&x)
            || !(0. ..self.rows as f32 * self.cell).contains(&y)
        {
            return None;
        }
        let index = (y / self.cell) as usize * self.cols + (x / self.cell) as usize;
        (index < self.count).then_some(index)
    }
}

#[cfg(test)]
mod tray_tests {
    use super::*;

    #[test]
    fn double_click_matches_the_same_icon_in_the_windows_click_interval() {
        let first = TrayClick {
            identity: None,
            name: "Windows Güvenliği".into(),
            point: POINT { x: 20, y: 30 },
            deadline: 500,
        };
        let mut second = TrayClick {
            identity: None,
            name: "Steam".into(),
            point: POINT { x: 22, y: 30 },
            deadline: 780,
        };
        assert!(!first.matches(&second, 280, (4, 4)));
        second.name.clone_from(&first.name);
        assert!(first.matches(&second, 280, (4, 4)));
        assert!(!first.matches(&second, 501, (4, 4)));
        second.point.x = 26;
        assert!(!first.matches(&second, 280, (4, 4)));
    }

    #[test]
    fn tray_ends_after_the_last_row_and_only_populated_cells_are_clickable() {
        let grid = TrayGrid::new(12, 500., 500., 4);
        assert_eq!(grid.size(), (140., 108.));
        assert_eq!(grid.hit(22., 22.), Some(0));
        assert_eq!(grid.hit(118., 86.), Some(11));
        assert_eq!(grid.hit(118., 102.), None);
        assert_eq!(grid.hit(5., 22.), None);

        let partial = TrayGrid::new(11, 500., 500., 4);
        assert_eq!(partial.size(), grid.size());
        assert_eq!(partial.hit(86., 86.), Some(10));
        assert_eq!(partial.hit(118., 86.), None);
    }

    #[test]
    fn tray_fits_small_displays_without_losing_items() {
        let grid = TrayGrid::new(17, 130., 105., 5);
        let (width, height) = grid.size();
        assert!(width <= 130.);
        assert!((height - 105.).abs() < 0.01);
        for index in 0..17 {
            let (x, y) = grid.cell_origin(index);
            assert_eq!(
                grid.hit(x + grid.cell / 2., y + grid.cell / 2.),
                Some(index)
            );
        }
        let (x, y) = grid.cell_origin(17);
        assert_eq!(grid.hit(x + grid.cell / 2., y + grid.cell / 2.), None);
    }
    #[test]
    fn configurable_tray_icons_are_centered_and_fit_each_grid_cell() {
        for (count, width, height) in [(8, 500., 500.), (17, 130., 105.)] {
            let grid = TrayGrid::new(count, width, height, 12);
            for requested in [12., 16., 20., 24., 28., 300.] {
                let size = tray_icon_size(requested, grid.cell / TRAY_CELL);
                let inset = (grid.cell - size) / 2.;
                assert!(inset >= 0., "tray icons must not overlap adjacent cells");
                assert!(size <= grid.cell - 4. * grid.cell / TRAY_CELL + 0.001);
            }
        }
    }

    #[test]
    fn tray_column_limit_changes_rows_without_losing_hit_targets() {
        let grid = TrayGrid::new(18, 900., 900., 3);
        assert_eq!((grid.cols, grid.rows), (3, 6));
        assert_eq!(grid.size(), (108., 204.));
        for index in 0..18 {
            let (x, y) = grid.cell_origin(index);
            assert_eq!(grid.hit(x + grid.cell / 2., y + grid.cell / 2.), Some(index));
        }
        assert_eq!(grid.hit(grid.cell_origin(18).0 + 16., grid.cell_origin(18).1 + 16.), None);
        let wide = TrayGrid::new(18, 900., 900., 12);
        assert_eq!((wide.cols, wide.rows), (12, 2));
        let small = TrayGrid::new(18, 110., 120., 3);
        assert!(small.size().0 <= 110. && small.size().1 <= 120.);
        assert!(small.cell > 0.);
    }

    #[test]
    fn start_context_elevates_only_executables_and_shortcuts() {
        assert!(App::can_run_as_administrator(r"C:\Windows\explorer.EXE"));
        assert!(App::can_run_as_administrator(r"C:\Users\test\App.LnK"));
        assert!(!App::can_run_as_administrator(r"C:\Users\test\Website.url"));
        assert!(!App::can_run_as_administrator(r"shell:AppsFolder\Example.App"));
    }
}

struct TrayDrag {
    index: usize,
    x: f32,
    y: f32,
    moved: bool,
}

#[derive(Clone, Deserialize)]
struct WindowsFolder {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct StartPin {
    target: String,
    group: Option<WindowsFolder>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct StartGroup {
    name: String,
    members: Vec<String>,
}

#[derive(Clone, PartialEq, Eq)]
enum FolderKey {
    Windows(String),
    Umay(String),
}

enum StartTile<'a> {
    App(&'a Entry),
    Folder {
        key: FolderKey,
        name: &'a str,
        members: Vec<&'a Entry>,
    },
}

struct StartDrag {
    index: usize,
    x: f32,
    y: f32,
    moved: bool,
    cursor: (f32, f32),
}

fn start_pin_targets() -> Option<Vec<StartPin>> {
    let script = include_str!("windows_start.ps1");
    let powershell = PathBuf::from(std::env::var_os("SystemRoot")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let output = std::process::Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    serde_json::from_slice(&output.stdout).ok()
}

// Move an item to the hovered position rather than swapping two indices.
// Keeping this independent of UI objects makes the persisted ordering safe to
// test and reuse for both the main grid and folder views.
fn move_pin<T>(items: &mut Vec<T>, source: usize, target: usize) -> bool {
    if source >= items.len() || target >= items.len() || source == target {
        return false;
    }
    let item = items.remove(source);
    items.insert(target, item);
    true
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Start,
    Tray,
    Mixer,
    WeatherCity,
    Power,
    PipNotice,
}

enum Action {
    Launch(StartTarget),
    Tray(Option<tray_icons::Target>),
}

#[derive(Clone, Copy)]
enum SearchResult<'a> {
    Bundled(bundled_apps::App),
    App(&'a Entry),
    Control(&'a Entry),
    Windows(&'static start_search::WindowsItem),
    Files,
}

impl<'a> SearchResult<'a> {
    fn name(self) -> &'a str {
        match self {
            Self::Bundled(app) => app.name(),
            Self::App(entry) | Self::Control(entry) => &entry.name,
            Self::Windows(item) => item.name,
            Self::Files => "Dosyalarda ara",
        }
    }

    fn category(self) -> &'static str {
        match self {
            Self::Bundled(_) => "Umay Dock uygulaması",
            Self::App(_) => "Uygulama",
            Self::Control(_) => "Denetim Masası",
            Self::Windows(item) => item.category(),
            Self::Files => "Dosya Gezgini",
        }
    }
}

enum StartCommand {
    Bundled(bundled_apps::App),
    Shell(usize),
    Windows(&'static start_search::WindowsItem),
    Files,
}
// An absolute shell PIDL is task-allocated data, independent of the COM apartment.
#[derive(Default)]
struct StartTarget(usize);
impl Drop for StartTarget {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                windows::Win32::System::Com::CoTaskMemFree(Some(self.0 as _));
            }
        }
    }
}

unsafe fn invoke_tray(element: &uia::IUIAutomationElement) -> windows::core::Result<()> {
    element
        .GetCurrentPatternAs::<uia::IUIAutomationInvokePattern>(uia::UIA_InvokePatternId)
        .and_then(|pattern| pattern.Invoke())
        .or_else(|_| {
            element
                .GetCurrentPatternAs::<uia::IUIAutomationLegacyIAccessiblePattern>(
                    uia::UIA_LegacyIAccessiblePatternId,
                )
                .and_then(|pattern| pattern.DoDefaultAction())
        })
}
struct Entry {
    name: String,
    icon: HICON,
    usage_keys: Vec<String>,
    file_path: Option<String>,
    pin: Option<(String, Option<WindowsFolder>)>,
    start_image: std::cell::OnceCell<Option<tray_icons::TrayImage>>,
    tray_image: Option<tray_icons::TrayImage>,
    live_image: Option<tray_icons::TrayImage>,
    large_app_image: Option<tray_icons::TrayImage>,
    live_revision: u64,
    action: Action,
}

impl Entry {
    fn tray_identity(&self) -> Option<tray_icons::Identity> {
        match &self.action {
            Action::Tray(Some(target)) => Some(target.identity),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum TrayGesture {
    Click,
    DoubleClick,
    Context,
}

pub enum TrayPinInput {
    Click,
    Context,
    Unpin,
}

struct TrayClick {
    identity: Option<tray_icons::Identity>,
    name: String,
    point: POINT,
    deadline: u64,
}

impl TrayClick {
    fn matches(&self, next: &Self, now: u64, tolerance: (u32, u32)) -> bool {
        self.identity == next.identity
            && (self.identity.is_some() || self.name == next.name)
            && now <= self.deadline
            && self.point.x.abs_diff(next.point.x) <= tolerance.0
            && self.point.y.abs_diff(next.point.y) <= tolerance.1
    }
}

struct TrayTooltip {
    source: HWND,
    label: String,
    show_at: u64,
    visible: bool,
}

// HICON is an owned USER handle, usable from either thread. No COM interface
// crosses the worker channel.
struct StartEntry {
    name: String,
    target: StartTarget,
    icon: usize,
    usage_keys: Vec<String>,
    file_path: Option<String>,
    pin: Option<(String, Option<WindowsFolder>)>,
}
impl Drop for StartEntry {
    fn drop(&mut self) {
        if self.icon != 0 {
            unsafe {
                DestroyIcon(self.icon as HICON);
            }
        }
    }
}
impl From<StartEntry> for Entry {
    fn from(mut app: StartEntry) -> Self {
        Self {
            name: std::mem::take(&mut app.name),
            icon: std::mem::take(&mut app.icon) as HICON,
            usage_keys: std::mem::take(&mut app.usage_keys),
            file_path: app.file_path.take(),
            pin: app.pin.take(),
            start_image: Default::default(),
            tray_image: None,
            live_image: None,
            large_app_image: None,
            live_revision: 0,
            action: Action::Launch(std::mem::take(&mut app.target)),
        }
    }
}

unsafe fn item_name(item: &shell::IShellItem, kind: shell::SIGDN) -> Option<String> {
    let display = item.GetDisplayName(kind).ok()?;
    let text = display.to_string().ok();
    windows::Win32::System::Com::CoTaskMemFree(Some(display.0.cast()));
    text
}

unsafe fn shell_entry(item: shell::IShellItem) -> Option<StartEntry> {
    let name = item_name(&item, shell::SIGDN_NORMALDISPLAY)?;
    let path = item_name(&item, shell::SIGDN_FILESYSPATH);
    let usage_keys = apps::usage_keys(&item, path.as_deref());
    let id = shell::SHGetIDListFromObject(&item).ok()?;
    let mut info: SHFILEINFOW = zeroed();
    let indexed = SHGetFileInfoW(
        id.cast(),
        0,
        &mut info,
        size_of::<SHFILEINFOW>() as u32,
        SHGFI_PIDL | SHGFI_SYSICONINDEX | SHGFI_LARGEICON,
    );
    let image = if indexed != 0 {
        shell::SHGetImageList::<windows::Win32::UI::Controls::IImageList>(2)
            .and_then(|list| list.GetIcon(info.iIcon, 1))
            .map(|icon| icon.0)
            .unwrap_or(null_mut())
    } else {
        null_mut()
    };
    Some(StartEntry {
        name,
        icon: image as usize,
        target: StartTarget(id as usize),
        usage_keys,
        file_path: path,
        pin: None,
    })
}

unsafe fn parse_item(target: &str) -> Option<shell::IShellItem> {
    let target = wide(target);
    shell::SHCreateItemFromParsingName(windows::core::PCWSTR(target.as_ptr()), None).ok()
}
unsafe fn entry_from_target(target: &str) -> Option<StartEntry> {
    shell_entry(parse_item(target)?)
}

unsafe fn start_pin_entry(pin: &StartPin) -> Option<StartEntry> {
    let mut entry = entry_from_target(&pin.target)?;
    entry.pin = Some((pin.target.to_lowercase(), pin.group.clone()));
    Some(entry)
}

fn local_start_entries(paths: &[String]) -> Vec<Entry> {
    paths
        .iter()
        .filter_map(|path| unsafe {
            let mut entry = entry_from_target(path)?;
            entry.pin = Some((path.to_lowercase(), None));
            Some(Entry::from(entry))
        })
        .collect()
}

#[cfg(test)]
#[test]
fn local_start_pin_reopens_as_a_windows_launch_target() {
    unsafe {
        use windows::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).unwrap();
        let explorer = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("explorer.exe");
        let config = Config {
            start_local_pins: vec![explorer.to_string_lossy().into_owned()],
            start_hidden_pins: vec!["shell:appsfolder\\example".into()],
            ..Config::default()
        };
        let restored: Config =
            serde_json::from_slice(&serde_json::to_vec(&config).unwrap()).unwrap();
        assert_eq!(restored.start_hidden_pins, config.start_hidden_pins);
        let entries = local_start_entries(&restored.start_local_pins);
        assert_eq!(entries.len(), 1);
        assert!(matches!(&entries[0].action, Action::Launch(target)
            if shell::SHCreateItemFromIDList::<shell::IShellItem>(target.0 as _).is_ok()));
        drop(entries);
        CoUninitialize();
    }
}

fn load_start_entries(
    load: impl FnOnce() -> Option<Vec<StartEntry>> + Send + 'static,
) -> mpsc::Receiver<Option<Vec<StartEntry>>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || unsafe {
        use windows::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            let _ = sender.send(None);
            return;
        }
        let entries = load();
        CoUninitialize();
        let _ = sender.send(entries);
    });
    receiver
}

fn collect_start_entries(
    pending: &mut Option<mpsc::Receiver<Option<Vec<StartEntry>>>>,
    cache: &mut Option<Vec<Entry>>,
) -> bool {
    let result = match pending.as_ref().map(|receiver| receiver.try_recv()) {
        Some(Ok(result)) => result,
        Some(Err(mpsc::TryRecvError::Disconnected)) => None,
        _ => return false,
    };
    *pending = None;
    if let Some(entries) = result {
        *cache = Some(entries.into_iter().map(Entry::from).collect());
    }
    true
}
impl Drop for Entry {
    fn drop(&mut self) {
        if !self.icon.is_null() {
            unsafe {
                DestroyIcon(self.icon);
            }
        }
    }
}

unsafe fn shell_folder_entries(
    folder_id: &windows::core::GUID,
) -> windows::core::Result<Vec<StartEntry>> {
    let folder: shell::IShellItem =
        shell::SHGetKnownFolderItem(folder_id, shell::KF_FLAG_DEFAULT, None)?;
    let items: shell::IEnumShellItems = folder.BindToHandler(None, &shell::BHID_EnumItems)?;
    let mut entries = Vec::new();
    loop {
        let mut next = [None];
        items.Next(&mut next, None)?;
        let Some(item) = next[0].take() else { break };
        entries.extend(shell_entry(item));
    }
    Ok(entries)
}

unsafe fn installed_apps() -> Vec<StartEntry> {
    let mut entries = shell_folder_entries(&shell::FOLDERID_AppsFolder).unwrap_or_default();
    let mut names: std::collections::HashSet<_> = entries
        .iter()
        .map(|entry| entry.name.to_lowercase())
        .collect();
    for folder in [shell::FOLDERID_Programs, shell::FOLDERID_CommonPrograms] {
        let Ok(item) =
            shell::SHGetKnownFolderItem::<shell::IShellItem>(&folder, shell::KF_FLAG_DEFAULT, None)
        else {
            continue;
        };
        let Ok(path) = item.GetDisplayName(shell::SIGDN_FILESYSPATH) else {
            continue;
        };
        let root = path.to_string();
        windows::Win32::System::Com::CoTaskMemFree(Some(path.0.cast()));
        if let Ok(root) = root {
            add_program_shortcuts(PathBuf::from(root), &mut names, &mut entries);
        }
    }
    entries.sort_by_cached_key(|entry| entry.name.to_lowercase());
    entries
}

unsafe fn add_program_shortcuts(
    root: PathBuf,
    names: &mut std::collections::HashSet<String>,
    entries: &mut Vec<StartEntry>,
) {
    let mut folders = vec![root.clone()];
    while let Some(folder) = folders.pop() {
        let Ok(children) = std::fs::read_dir(&folder) else {
            continue;
        };
        for child in children.flatten() {
            let path = child.path();
            let Ok(kind) = child.file_type() else {
                continue;
            };
            if kind.is_dir() {
                use std::os::windows::fs::MetadataExt;
                if child
                    .metadata()
                    .is_ok_and(|metadata| metadata.file_attributes() & 0x400 == 0)
                {
                    folders.push(path);
                }
            } else if kind.is_file() && apps::supported(&path.to_string_lossy()) {
                if let Some(entry) = entry_from_target(&path.to_string_lossy()) {
                    if names.insert(entry.name.to_lowercase()) {
                        entries.push(entry);
                    } else if let Some(existing) = entries
                        .iter_mut()
                        .find(|item| item.name.eq_ignore_ascii_case(&entry.name))
                    {
                        if existing.file_path.is_none() {
                            existing.file_path = entry.file_path.clone();
                        }
                        for key in &entry.usage_keys {
                            if !existing.usage_keys.contains(key) {
                                existing.usage_keys.push(key.clone());
                            }
                        }
                    }
                }
            }
        }
    }
}

unsafe fn visible_tray_items() -> windows::core::Result<Vec<Entry>> {
    let automation: uia::IUIAutomation =
        CoCreateInstance(&uia::CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let mut entries = Vec::new();
    for class in [
        "Shell_TrayWnd",
        "NotifyIconOverflowWindow",
        "TopLevelWindowForOverflowXamlIsland",
    ] {
        let hwnd = if class == "Shell_TrayWnd" {
            tray_bar()
        } else {
            FindWindowW(wide(class).as_ptr(), null())
        };
        if hwnd.is_null() || IsWindowVisible(hwnd) == 0 {
            continue;
        }
        let legacy = FindWindowExW(hwnd, null_mut(), wide("TrayNotifyWnd").as_ptr(), null());
        for root in [hwnd, legacy].into_iter().filter(|root| !root.is_null()) {
            let Ok(root_element) =
                automation.ElementFromHandle(windows::Win32::Foundation::HWND(root))
            else {
                continue;
            };
            let Ok(elements) = root_element.FindAll(
                uia::TreeScope_Descendants,
                &automation.CreateTrueCondition()?,
            ) else {
                continue;
            };
            for index in 0..elements.Length()?.min(320) {
                let Ok(element) = elements.GetElement(index) else {
                    continue;
                };
                let element_class = element.CurrentClassName().unwrap_or_default().to_string();
                let automation_id = element
                    .CurrentAutomationId()
                    .unwrap_or_default()
                    .to_string();
                let is_tray_icon =
                    automation_id == "NotifyItemIcon" || element_class == "SystemTray.TrayIcon";
                let legacy_button = (root == legacy || class != "Shell_TrayWnd")
                    && element.CurrentControlType().ok() == Some(uia::UIA_ButtonControlTypeId);
                if !is_tray_icon && !legacy_button {
                    continue;
                }
                let name = element.CurrentName().unwrap_or_default().to_string();
                if name.trim().is_empty() || entries.iter().any(|entry: &Entry| entry.name == name)
                {
                    continue;
                }
                entries.push(Entry {
                    name,
                    icon: null_mut(),
                    usage_keys: Vec::new(),
                    file_path: None,
                    pin: None,
                    start_image: Default::default(),
                    tray_image: None,
                    live_image: None,
                    large_app_image: None,
                    live_revision: 0,
                    action: Action::Tray(None),
                });
            }
        }
    }
    Ok(entries)
}

unsafe fn tray_bar() -> HWND {
    tray_receiver::explorer_taskbar()
}

pub unsafe fn overflow_window() -> HWND {
    [
        "TopLevelWindowForOverflowXamlIsland",
        "NotifyIconOverflowWindow",
    ]
    .into_iter()
    .map(|class| FindWindowW(wide(class).as_ptr(), null()))
    .find(|hwnd| !hwnd.is_null())
    .unwrap_or(null_mut())
}

unsafe fn open_native_overflow(bar: HWND) -> windows::core::Result<()> {
    let automation: uia::IUIAutomation =
        CoCreateInstance(&uia::CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let root = automation.ElementFromHandle(windows::Win32::Foundation::HWND(bar))?;
    let elements = root.FindAll(
        uia::TreeScope_Descendants,
        &automation.CreateTrueCondition()?,
    )?;
    for index in 0..elements.Length()?.min(160) {
        let Ok(element) = elements.GetElement(index) else {
            continue;
        };
        let id = element
            .CurrentAutomationId()
            .unwrap_or_default()
            .to_string();
        let name = element.CurrentName().unwrap_or_default().to_string();
        if id == "NotificationChevron"
            || (id == "SystemTrayIcon"
                && [
                    "Gizli Simgeleri Göster",
                    "Gizli Simgeleri Gizle",
                    "Show hidden icons",
                    "Hide hidden icons",
                ]
                .iter()
                .any(|label| {
                    let name = name.trim().to_lowercase();
                    let label = label.to_lowercase();
                    name.strip_prefix(&label).is_some_and(|suffix| {
                        suffix.is_empty() || suffix.starts_with(char::is_whitespace)
                    })
                }))
        {
            return invoke_tray(&element);
        }
    }
    Err(windows::core::Error::from_hresult(windows::core::HRESULT(
        0x80004005u32 as i32,
    )))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StartHover {
    Grid(usize),
    Recent(usize),
    Search(usize),
    SearchBox,
    Profile,
    ProfileSettings,
    Footer,
    Folder(usize),
    WindowsSettings,
    RenameCancel,
    RenameSave,
}

struct StartGroupRename {
    key: String,
    name: String,
    edit: search_edit::Edit,
}

impl StartGroupRename {
    const LIMIT: usize = 40;
    const X: f32 = 90.;
    const Y: f32 = 228.;
    const WIDTH: f32 = START_WIDTH - Self::X * 2.;
    const FIELD_X: f32 = Self::X + 24.;
    const FIELD_Y: f32 = Self::Y + 67.;
    const FIELD_WIDTH: f32 = Self::WIDTH - 48.;
    const TEXT_X: f32 = Self::FIELD_X + 12.;
    const TEXT_WIDTH: f32 = Self::FIELD_WIDTH - 24.;
    const BUTTON_Y: f32 = Self::Y + 132.;
    const BUTTON_WIDTH: f32 = 96.;
    const CANCEL_X: f32 = Self::X + Self::WIDTH - 24. - Self::BUTTON_WIDTH * 2. - 8.;
    const SAVE_X: f32 = Self::CANCEL_X + Self::BUTTON_WIDTH + 8.;

    fn new(key: String, name: String) -> Self {
        let mut edit = search_edit::Edit::default();
        edit.select_all(&name);
        Self { key, name, edit }
    }

    fn field_hit(x: f32, y: f32) -> bool {
        (Self::FIELD_X..Self::FIELD_X + Self::FIELD_WIDTH).contains(&x)
            && (Self::FIELD_Y..Self::FIELD_Y + 44.).contains(&y)
    }

    fn button_at(x: f32, y: f32) -> Option<StartHover> {
        if !(Self::BUTTON_Y..Self::BUTTON_Y + 38.).contains(&y) {
            return None;
        }
        if (Self::CANCEL_X..Self::CANCEL_X + Self::BUTTON_WIDTH).contains(&x) {
            return Some(StartHover::RenameCancel);
        }
        if (Self::SAVE_X..Self::SAVE_X + Self::BUTTON_WIDTH).contains(&x) {
            return Some(StartHover::RenameSave);
        }
        None
    }

    fn valid_name(&self) -> Option<&str> {
        let name = self.name.trim();
        (!name.is_empty()).then_some(name)
    }

    fn apply(&self, groups: &mut [StartGroup]) -> Option<bool> {
        let name = self.valid_name()?;
        let changed = groups
            .iter_mut()
            .find(|group| group.members.first() == Some(&self.key))
            .is_some_and(|group| {
                if group.name == name {
                    return false;
                }
                group.name = name.to_owned();
                true
            });
        Some(changed)
    }

    unsafe fn draw(&self, canvas: &Canvas, panel: &Panel, bg: u32, accent: u32, radius: f32) {
        let fg = theme::foreground(bg);
        let surface = theme::mix(bg, fg, 0.055);
        canvas.rect(
            0.,
            0.,
            START_WIDTH,
            START_HEIGHT,
            radius,
            theme::alpha(bg, 215),
        );
        canvas.rect(Self::X, Self::Y, Self::WIDTH, 194., radius, surface);
        canvas.focus_outline(
            Self::X,
            Self::Y,
            Self::WIDTH,
            194.,
            radius,
            theme::alpha(fg, 34),
        );
        canvas.heavy_text_line(
            "Grubu yeniden adlandır",
            Self::FIELD_X,
            Self::Y + 23.,
            Self::FIELD_WIDTH,
            20.,
            fg,
            false,
        );
        canvas.rect(
            Self::FIELD_X,
            Self::FIELD_Y,
            Self::FIELD_WIDTH,
            44.,
            12.,
            theme::alpha(fg, 17),
        );
        canvas.focus_outline(
            Self::FIELD_X,
            Self::FIELD_Y,
            Self::FIELD_WIDTH,
            44.,
            12.,
            theme::mix(accent, fg, 0.35),
        );
        self.edit.paint(
            canvas,
            &self.name,
            Self::TEXT_X,
            Self::FIELD_Y + 12.,
            Self::TEXT_WIDTH,
            fg,
            panel.caret_visible && GetFocus() == panel.hwnd,
        );
        let (label, color) = if self.name.is_empty() {
            ("Grup adı", theme::mix(bg, fg, 0.67))
        } else {
            (self.name.as_str(), fg)
        };
        canvas.text_line(
            label,
            Self::TEXT_X,
            Self::FIELD_Y + 11.,
            Self::TEXT_WIDTH,
            14.,
            color,
            false,
        );
        let can_save = self.valid_name().is_some();
        for (x, label, is_save, target) in [
            (Self::CANCEL_X, "Vazgeç", false, StartHover::RenameCancel),
            (Self::SAVE_X, "Kaydet", true, StartHover::RenameSave),
        ] {
            let hovered = panel.start_hover == Some(target);
            let (fill, text) = if is_save && can_save {
                let text = theme::foreground(accent);
                (
                    theme::mix(accent, text, if hovered { 0.12 } else { 0. }),
                    text,
                )
            } else {
                (
                    theme::alpha(fg, if hovered && !is_save { 30 } else { 16 }),
                    if is_save {
                        theme::mix(surface, fg, 0.52)
                    } else {
                        fg
                    },
                )
            };
            canvas.rect(x, Self::BUTTON_Y, Self::BUTTON_WIDTH, 38., 12., fill);
            canvas.centered_text_line(
                label,
                x,
                Self::BUTTON_Y + 9.,
                Self::BUTTON_WIDTH,
                14.,
                text,
                false,
            );
        }
    }
}

#[cfg(test)]
mod start_group_rename_tests {
    use super::*;

    #[test]
    fn rename_preserves_group_members_and_round_trips_the_name() {
        let mut config = Config::default();
        let members = vec!["first.lnk".to_owned(), "second.lnk".to_owned()];
        config.start_groups.push(StartGroup {
            name: "Yeni grup".to_owned(),
            members: members.clone(),
        });
        let mut rename = StartGroupRename::new(members[0].clone(), "Yeni grup".to_owned());
        assert!(rename.edit.insert(
            &mut rename.name,
            "  Çalışma araçları  ",
            StartGroupRename::LIMIT
        ));
        assert_eq!(rename.apply(&mut config.start_groups), Some(true));
        let saved = serde_json::to_string(&config).unwrap();
        let mut restored: Config = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.start_groups[0].name, "Çalışma araçları");
        assert_eq!(restored.start_groups[0].members, members);

        rename.edit.select_all(&rename.name);
        assert!(rename.edit.delete(&mut rename.name, true));
        assert_eq!(rename.apply(&mut restored.start_groups), None);
        assert_eq!(restored.start_groups[0].name, "Çalışma araçları");
    }
}

#[cfg(test)]
mod start_pin_reorder_tests {
    use super::*;

    #[test]
    fn dragging_a_pin_reorders_without_creating_a_group() {
        let mut pins = vec!["A", "B", "C", "D"];
        assert!(move_pin(&mut pins, 0, 2));
        assert_eq!(pins, ["B", "C", "A", "D"]);
        assert!(move_pin(&mut pins, 3, 0));
        assert_eq!(pins, ["D", "B", "C", "A"]);
        assert!(!move_pin(&mut pins, 2, 2));
        assert!(!move_pin(&mut pins, 0, 9));
        assert_eq!(pins, ["D", "B", "C", "A"]);
    }

    #[test]
    fn new_pin_order_is_saved_without_losing_groups_or_local_pins() {
        let mut config = Config::default();
        config.start_local_pins.push("file-a.lnk".into());
        config.start_groups.push(StartGroup {
            name: "Araçlar".into(),
            members: vec!["group-a".into(), "group-b".into()],
        });
        config.start_pin_order = vec!["group-a".into(), "group-b".into(), "file-a.lnk".into()];
        let saved = serde_json::to_string(&config).unwrap();
        let restored: Config = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.start_pin_order, config.start_pin_order);
        assert_eq!(restored.start_local_pins, config.start_local_pins);
        assert_eq!(restored.start_groups[0].members[0], "group-a");
        let old: Config = serde_json::from_str("{}").unwrap();
        assert!(old.start_pin_order.is_empty());
    }
}

#[derive(Default)]
struct OpeningMousePress {
    ignore_until_release: bool,
}

impl OpeningMousePress {
    fn new(left_held: bool) -> Self {
        Self {
            ignore_until_release: left_held,
        }
    }

    fn should_check_outside(&mut self, left_held: bool) -> bool {
        if !left_held {
            self.ignore_until_release = false;
            return false;
        }
        !self.ignore_until_release
    }
}

#[cfg(test)]
#[test]
fn opening_start_while_left_mouse_is_held_does_not_close_until_another_click() {
    let mut press = OpeningMousePress::new(true);
    assert!(!press.should_check_outside(true));
    assert!(!press.should_check_outside(true));
    assert!(!press.should_check_outside(false));
    assert!(press.should_check_outside(true));
}

#[cfg(test)]
#[test]
fn opening_start_without_mouse_held_allows_the_first_outside_click() {
    let mut press = OpeningMousePress::new(false);
    assert!(!press.should_check_outside(false));
    assert!(press.should_check_outside(true));
}

#[derive(Default)]
pub struct Panel {
    key_focus: Option<usize>,
    search_focus: bool,
    search_has_focus: bool,
    caret_since: u64,
    caret_visible: bool,
    pub hwnd: HWND,
    pub open: Option<(usize, Kind)>,
    apps: Option<Vec<Entry>>,
    controls: Option<Vec<Entry>>,
    pins: Option<Vec<Entry>>,
    local_pins: Option<Vec<Entry>>,
    apps_rx: Option<mpsc::Receiver<Option<Vec<StartEntry>>>>,
    controls_rx: Option<mpsc::Receiver<Option<Vec<StartEntry>>>>,
    pins_rx: Option<mpsc::Receiver<Option<Vec<StartEntry>>>>,
    apps_last_refresh: Option<Instant>,
    pin_offset: usize,
    start_folder: Option<FolderKey>,
    start_group_rename: Option<StartGroupRename>,
    start_drag: Option<StartDrag>,
    start_hover: Option<StartHover>,
    tracking_leave: bool,
    profile_open: bool,
    profile: windows_profile::WindowsProfile,
    profile_rx: Option<mpsc::Receiver<windows_profile::WindowsProfile>>,
    opening_mouse_press: OpeningMousePress,
    pub start_context_hwnd: HWND,
    start_context: Option<start_context::Menu>,
    start_context_focus: HWND,
    context_dock: HWND,
    tray: Vec<Entry>,
    offline_tray_pins: BTreeMap<String, Entry>,
    tray_drag: Option<TrayDrag>,
    tray_hover: Option<usize>,
    tray_tooltip: HWND,
    tooltip: Option<TrayTooltip>,
    tray_click: Option<TrayClick>,
    tray_observer: Option<tray_callbacks::Observer>,
    tray_registration_refresh: tray_callbacks::RegistrationRefresh,
    tray_receiver: Option<tray_receiver::Receiver>,
    tray_receiver_check_at: u64,
    native_tray_at: Option<u64>,
    tray_visible_until: Option<u64>,
    tray_rx: Option<mpsc::Receiver<Option<tray_icons::Scan>>>,
    tray_visual_revision: u64,
    tray_next_visual_poll: u64,
    mixer: mixer::Mixer,
    query: String,
    query_edit: search_edit::Edit,
    offset: usize,
    power_menu: power_menu::Menu,
    pip_notice: Option<pip::Notice>,
    scale: f32,
    origin: POINT,
    reveal: reveal::Reveal,
    frame: std::cell::RefCell<Option<PanelFrame>>,
}

struct PanelFrame {
    canvas: Canvas,
    origin: POINT,
    frost_radius: Option<f32>,
}
impl Panel {
    pub unsafe fn new(hwnd: HWND) -> Self {
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & !(WS_EX_APPWINDOW as isize))
                | WS_EX_TOOLWINDOW as isize,
        );
        let tray_tooltip = window("Umay Dock · Tepsi simgesi adı", true, false);
        SetWindowLongPtrW(
            tray_tooltip,
            GWL_EXSTYLE,
            GetWindowLongPtrW(tray_tooltip, GWL_EXSTYLE) | WS_EX_TRANSPARENT as isize,
        );
        let mut panel = Self::default();
        panel.hwnd = hwnd;
        panel.tray_tooltip = tray_tooltip;
        panel.profile = windows_profile::initial();
        panel.profile_rx = Some(windows_profile::resolve_async());
        panel
    }
    pub fn scale(&self) -> f32 {
        self.scale
    }

    fn search_results(&self) -> Vec<SearchResult<'_>> {
        if self.query.trim().is_empty() {
            return Vec::new();
        }
        let Some(query) = start_search::Query::new(&self.query) else {
            return vec![SearchResult::Files];
        };
        let windows = start_search::windows_items();
        let candidates = bundled_apps::App::ALL
            .into_iter()
            .map(|app| (SearchResult::Bundled(app), app.aliases()))
            .chain(windows.iter().map(|&item| (SearchResult::Windows(item), item.aliases)))
            .chain(
                self.apps
                    .iter()
                    .flatten()
                    .map(|entry| (SearchResult::App(entry), "")),
            )
            .chain(
                self.controls
                    .iter()
                    .flatten()
                    .map(|entry| (SearchResult::Control(entry), "")),
            );
        let mut ranked: Vec<_> = candidates
            .filter_map(|(result, aliases)| Some((query.score(result.name(), aliases)?, result)))
            .collect();
        ranked.sort_by(|(left, _), (right, _)| right.cmp(left));
        let mut names = std::collections::HashSet::new();
        ranked
            .into_iter()
            .map(|(_, item)| item)
            .filter(|item| names.insert(search_edit::fold_search(item.name())))
            .chain(std::iter::once(SearchResult::Files))
            .collect()
    }

    fn frequent_apps(&self, usage: &BTreeMap<String, u64>) -> Vec<&Entry> {
        let mut apps: Vec<_> = self
            .apps
            .iter()
            .flatten()
            .filter_map(|entry| {
                let score = entry
                    .usage_keys
                    .iter()
                    .filter_map(|key| usage.get(key))
                    .max()?;
                (*score > 0).then_some((*score, entry))
            })
            .collect();
        apps.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        apps.truncate(6);
        apps.into_iter().map(|(_, entry)| entry).collect()
    }
    unsafe fn close(&mut self, frost: &frost::Frost, now: u64, animated: bool) -> Option<usize> {
        let (monitor, _) = self.open.take()?;
        self.reveal
            .set(false, now, animated && self.frame.borrow().is_some());
        if !self.reveal.active() {
            self.hide_frame(frost);
        }
        Some(monitor)
    }

    unsafe fn hide_frame(&self, frost: &frost::Frost) {
        frost.backdrops.hide(self.hwnd);
        ShowWindow(self.hwnd, SW_HIDE);
        self.frame.borrow_mut().take();
    }

    unsafe fn present(&self, frost: &frost::Frost, frame: PanelFrame, now: u64) {
        self.frame.replace(Some(frame));
        self.paint_frame(frost, now);
    }

    unsafe fn paint_frame(&self, frost: &frost::Frost, now: u64) {
        if let Some(frame) = &*self.frame.borrow() {
            let amount = if self.reveal.active() {
                self.reveal.amount(now)
            } else {
                1.
            };
            let offset = ((1. - amount) * 14. * frame.canvas.scale).round() as i32;
            frost.present_panel(
                self.hwnd,
                &frame.canvas,
                POINT {
                    x: frame.origin.x,
                    y: frame.origin.y - offset,
                },
                (amount * 255.).max(4.) as u8,
                frame.frost_radius,
            );
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        if !self.start_context_hwnd.is_null() {
            unsafe { DestroyWindow(self.start_context_hwnd) };
        }
        if !self.tray_tooltip.is_null() {
            unsafe {
                DestroyWindow(self.tray_tooltip);
            }
        }
    }
}

impl App {
    fn tray_grid(&self, monitor: usize) -> TrayGrid {
        let monitor = &self.surfaces[monitor].monitor;
        let scale = self.panel.scale;
        let width = (monitor.rect.right - monitor.rect.left) as f32 / scale;
        let height = (monitor.rect.bottom - self.panel.origin.y) as f32 / scale;
        TrayGrid::new(
            self.panel.tray.len() + 1,
            width - 8.,
            height - 8.,
            self.config.tray_max_columns,
        )
    }

    fn tray_pin_slots(&self, width: f32) -> (f32, usize) {
        let right = hover::status_left(width, self.status.slots()) - 2.;
        let center = hover::CenterControls::new(
            width,
            self.config.bar_height,
            self.config.compact_scale,
            self.status.slots(),
        );
        let limit = center.right(true) + 8.;
        let count = (((right - limit) / 27.) as usize).min(MAX_TRAY_PINS);
        (right, count)
    }

    fn tray_pin_entries(&self) -> impl Iterator<Item = (&str, &Entry)> {
        self.config.tray_pins.iter().filter_map(|key| {
            self.live_tray_pin(key)
                .or_else(|| self.panel.offline_tray_pins.get(key))
                .map(|entry| (key.as_str(), entry))
        })
    }

    fn live_tray_pin(&self, key: &str) -> Option<&Entry> {
        self.panel
            .tray
            .iter()
            .find(|entry| tray_key(&entry.name) == key)
    }

    unsafe fn remember_tray_pin_paths(&mut self) {
        let mut changed = false;
        for key in &self.config.tray_pins {
            let path = self
                .live_tray_pin(key)
                .and_then(|entry| match &entry.action {
                    Action::Tray(Some(target)) => target.pids.iter().find_map(|&pid| {
                        let path = tray_icons::process_path(pid)?;
                        let normalized = running::key(&path, pid);
                        let executable = if std::path::Path::new(&normalized).is_file() {
                            normalized
                        } else {
                            path
                        };
                        (pid != GetCurrentProcessId()
                            && std::path::Path::new(&executable).is_absolute())
                        .then_some(executable)
                    }),
                    _ => None,
                });
            if let Some(path) = path {
                if self.config.tray_pin_paths.get(key) != Some(&path) {
                    self.config.tray_pin_paths.insert(key.clone(), path);
                    self.panel.offline_tray_pins.remove(key);
                    changed = true;
                }
            }
            if !self.panel.offline_tray_pins.contains_key(key) {
                if let Some(entry) = self
                    .config
                    .tray_pin_paths
                    .get(key)
                    .and_then(|path| entry_from_target(path))
                {
                    self.panel
                        .offline_tray_pins
                        .insert(key.clone(), Entry::from(entry));
                }
            }
        }
        if changed {
            self.config.save();
        }
    }

    pub fn tray_pins_left_edge(&self, width: f32) -> f32 {
        let (right, capacity) = self.tray_pin_slots(width);
        right - 27. * self.tray_pin_entries().take(capacity).count() as f32
    }

    unsafe fn draw_tray_icon(
        &self,
        canvas: &Canvas,
        entry: &Entry,
        x: f32,
        y: f32,
        size: f32,
        color: u32,
    ) {
        if let Some(image) = entry.live_image.as_ref().or(entry.tray_image.as_ref()) {
            // The live tray icon can contain status information (syncing,
            // muted, unread, etc.). Never replace that with the static EXE
            // logo. Use a higher-resolution app icon only for small legacy
            // snapshots that do not have a current live notification icon.
            let target_px = (size * canvas.scale).round().max(1.) as u32;
            let source = entry.large_app_image.as_ref()
                .filter(|large| entry.live_image.is_none() && unsafe {
                    large.width() > image.width() && image.width() < target_px
                })
                .unwrap_or(image);
            canvas.draw_tray_image(source.bitmap, x, y, size);
        } else if !entry.icon.is_null() {
            let image = entry
                .start_image
                .get_or_init(|| tray_icons::TrayImage::from_icon(entry.icon));
            if let Some(image) = image {
                canvas.draw_tray_image(image.bitmap, x, y, size);
            } else {
                canvas.glyph("\u{E71D}", x, y, size, color);
            }
        } else {
            canvas.glyph("\u{E71D}", x, y, size, color);
        }
    }

    pub unsafe fn draw_tray_pins(
        &self,
        canvas: &Canvas,
        monitor: usize,
        width: f32,
        bar: f32,
        fg: u32,
    ) {
        let (right, capacity) = self.tray_pin_slots(width);
        for (index, (_, entry)) in self.tray_pin_entries().take(capacity).enumerate() {
            let x = right - 27. * (index + 1) as f32;
            self.draw_tray_icon(canvas, entry, x + 5., (bar - 16.) / 2., 16., fg);
        }
        if self.panel.open == Some((monitor, Kind::Tray))
            && self.panel.tray_drag.as_ref().is_some_and(|drag| drag.moved)
        {
            let count = self.tray_pin_entries().count();
            if count < capacity {
                let x = right - 27. * (count + 1) as f32;
                canvas.rect(x, 2., 25., bar - 4., 5., theme::alpha(fg, 55));
                canvas.glyph("\u{E718}", x + 6., (bar - 14.) / 2., 14., fg);
            }
        }
    }

    unsafe fn redraw_tray_surfaces(&self) {
        for (i, surface) in self.surfaces.iter().enumerate() {
            if surface.top_open {
                self.draw_top(i);
            }
        }
    }

    unsafe fn activate_tray_entry(
        &mut self,
        name: &str,
        target: Option<tray_icons::Target>,
        point: POINT,
        gesture: TrayGesture,
    ) {
        self.hide_tray_tooltip();
        let windows_security = tray_icons::is_windows_security(name, target.as_ref());
        if windows_security {
            match gesture {
                TrayGesture::Click => return,
                TrayGesture::DoubleClick => {
                    self.open_windows_security();
                    return;
                }
                TrayGesture::Context => {
                    if self.tray_context_choice(point, Some("Windows Güvenliği’ni aç"), false) == 1
                    {
                        self.open_windows_security();
                    }
                    return;
                }
            }
        }
        let (events, modern_end): (&[u32], u32) = match gesture {
            TrayGesture::Click => (&[WM_LBUTTONDOWN, WM_LBUTTONUP], NIN_SELECT),
            TrayGesture::DoubleClick => (&[WM_LBUTTONDBLCLK, WM_LBUTTONUP], 0),
            TrayGesture::Context => (&[WM_RBUTTONDOWN, WM_RBUTTONUP], WM_CONTEXTMENU),
        };
        if target
            .as_ref()
            .is_some_and(|target| tray_callbacks::deliver(target, point, events, modern_end))
        {
            if gesture == TrayGesture::DoubleClick {
                self.close_panel();
            }
            return;
        }
        if gesture == TrayGesture::Click {
            return;
        }
        let window = target.and_then(|target| {
            self.running
                .windows
                .iter()
                .find(|window| {
                    let mut pid = 0;
                    GetWindowThreadProcessId(window.hwnd, &mut pid);
                    target.pids.contains(&pid)
                })
                .map(|window| window.hwnd)
        });
        if gesture == TrayGesture::DoubleClick {
            if let Some(window) = window {
                self.close_panel();
                activation::activate(window);
            }
            return;
        }
        let label = window.map(|_| "Uygulamayı aç");
        match self.tray_context_choice(point, label, true) {
            1 => {
                if let Some(window) = window {
                    self.close_panel();
                    activation::activate(window);
                }
            }
            2 => {
                self.close_panel();
                self.show_native_tray();
            }
            _ => {}
        }
    }

    unsafe fn tray_context_choice(&self, point: POINT, label: Option<&str>, native: bool) -> u32 {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        if let Some(label) = label {
            AppendMenuW(menu, MF_STRING, 1, wide(label).as_ptr());
        }
        if native {
            AppendMenuW(menu, MF_STRING, 2, wide("Windows tepsisini aç").as_ptr());
        }
        let owner = if self.panel.open.is_some() {
            self.panel.hwnd
        } else {
            self.controller
        };
        SetForegroundWindow(owner);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            point.x,
            point.y,
            0,
            owner,
            null(),
        );
        DestroyMenu(menu);
        choice as u32
    }

    unsafe fn open_windows_security(&mut self) {
        for uri in ["windowsdefender:", "ms-settings:windowsdefender"] {
            let result = ShellExecuteW(
                self.controller,
                wide("open").as_ptr(),
                wide(uri).as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            );
            if result as isize > 32 {
                self.close_panel();
                return;
            }
        }
    }

    unsafe fn click_tray_entry(
        &mut self,
        name: String,
        target: Option<tray_icons::Target>,
        point: POINT,
    ) {
        let now = self.started.elapsed().as_millis() as u64;
        let click = TrayClick {
            identity: target.as_ref().map(|target| target.identity),
            name,
            point,
            deadline: now + GetDoubleClickTime() as u64,
        };
        let tolerance = (
            (GetSystemMetrics(SM_CXDOUBLECLK) / 2).max(4) as u32,
            (GetSystemMetrics(SM_CYDOUBLECLK) / 2).max(4) as u32,
        );
        if self
            .panel
            .tray_click
            .as_ref()
            .is_some_and(|previous| previous.matches(&click, now, tolerance))
        {
            self.panel.tray_click = None;
            self.activate_tray_entry(&click.name, target, point, TrayGesture::DoubleClick);
        } else {
            self.activate_tray_entry(&click.name, target, point, TrayGesture::Click);
            self.panel.tray_click = Some(click);
        }
    }

    fn tray_pin_at(&self, monitor: usize, x: f32, y: f32) -> Option<(&str, &Entry)> {
        if !(0. ..self.config.bar_height).contains(&y) {
            return None;
        }
        let screen = &self.surfaces[monitor].monitor;
        let width = (screen.rect.right - screen.rect.left) as f32 / screen.scale;
        let (right, capacity) = self.tray_pin_slots(width);
        if x >= right || x < right - 27. * capacity as f32 {
            return None;
        }
        let index = (((right - x) / 27.).ceil() as usize).saturating_sub(1);
        self.tray_pin_entries().nth(index)
    }

    pub unsafe fn click_tray_pin(
        &mut self,
        monitor: usize,
        x: f32,
        y: f32,
        input: TrayPinInput,
    ) -> bool {
        let Some((key, _)) = self.tray_pin_at(monitor, x, y) else {
            return false;
        };
        let key = key.to_owned();
        let screen = &self.surfaces[monitor].monitor;
        let point = POINT {
            x: screen.rect.left + (x * screen.scale).round() as i32,
            y: screen.rect.top + (y * screen.scale).round() as i32,
        };
        match input {
            TrayPinInput::Context => {
                let scale = screen.scale;
                let mut anchor = POINT {
                    x: (x * scale).round() as i32,
                    y: (self.config.bar_height * scale).ceil() as i32 + 4,
                };
                if ClientToScreen(self.surfaces[monitor].top, &mut anchor) == 0 {
                    return true;
                }
                self.panel.tray_click = None;
                self.hide_tray_tooltip();
                self.close_panel();
                self.open_context_at(
                    anchor,
                    scale,
                    false,
                    vec![
                        start_context::Action::RemoveShortcut(key.clone()),
                        start_context::Action::ShortcutMore(key),
                    ],
                );
            }
            TrayPinInput::Unpin => self.unpin_tray_entry(key),
            TrayPinInput::Click => self.open_tray_shortcut(&key, point),
        }
        true
    }

    unsafe fn open_tray_shortcut(&mut self, key: &str, point: POINT) {
        self.remember_tray_pin_paths();
        let live = self.live_tray_pin(key).map(|entry| {
            let target = match &entry.action {
                Action::Tray(target) => target.clone(),
                _ => None,
            };
            (entry.name.clone(), target)
        });
        let path = self.config.tray_pin_paths.get(key).cloned();
        self.running
            .refresh(self.started.elapsed().as_millis() as u64, true);
        if let Some(path) = &path {
            let key = running::key(path, 0);
            if let Some(window) =
                self.running.windows.iter().find(|window| {
                    !window.hosted && window.key == key && IsWindow(window.hwnd) != 0
                })
            {
                activation::activate(window.hwnd);
                return;
            }
        }
        if let Some((name, Some(target))) = live {
            let active = target.pids.iter().any(|&pid| {
                tray_icons::process_path(pid).is_some_and(|image| {
                    path.as_ref()
                        .is_none_or(|path| running::key(&image, pid) == running::key(path, 0))
                })
            });
            if active {
                self.activate_tray_entry(&name, Some(target), point, TrayGesture::DoubleClick);
                return;
            }
        }
        if path
            .as_deref()
            .is_some_and(|path| self.launch_tray_shortcut(path))
        {
            return;
        }
        self.tray_shortcut_error("Uygulama başlatılamadı. Çalıştırılabilir dosya bulunamadı veya Windows başlatmayı reddetti.");
    }

    unsafe fn open_tray_shortcut_menu(&mut self, key: &str, point: POINT) {
        let Some(entry) = self.live_tray_pin(key) else {
            self.tray_shortcut_error("Uygulama tepside çalışırken bu menü kullanılabilir.");
            return;
        };
        if let Action::Tray(target) = &entry.action {
            self.activate_tray_entry(
                &entry.name.clone(),
                target.clone(),
                point,
                TrayGesture::Context,
            );
        }
    }

    unsafe fn launch_tray_shortcut(&self, path: &str) -> bool {
        let saved = std::path::Path::new(path);
        if !saved.is_absolute() || !saved.is_file() {
            return false;
        }
        let key = running::key(path, 0);
        let target = self
            .pins
            .iter()
            .find(|pin| {
                !pin.transient
                    && pin.key == key
                    && pin.target.to_ascii_lowercase().ends_with(".lnk")
            })
            .map_or(path, |pin| pin.target.as_str());
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let path = wide(target);
        let mut launch = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_HMONITOR | SEE_MASK_FLAG_NO_UI,
            lpFile: path.as_ptr(),
            nShow: SW_SHOWNORMAL,
            Anonymous: SHELLEXECUTEINFOW_0 { hMonitor: monitor },
            ..SHELLEXECUTEINFOW::default()
        };
        ShellExecuteExW(&mut launch) != 0
    }

    unsafe fn tray_shortcut_error(&self, message: &str) {
        MessageBoxW(
            self.controller,
            wide(message).as_ptr(),
            wide("Umay Dock").as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }

    unsafe fn hide_tray_tooltip(&mut self) {
        if self
            .panel
            .tooltip
            .take()
            .is_some_and(|tooltip| tooltip.visible)
        {
            ShowWindow(self.panel.tray_tooltip, SW_HIDE);
        }
    }

    unsafe fn hovered_tray_icon(&self, cursor: POINT) -> Option<(HWND, &str, f32)> {
        let panel = &self.panel;
        if panel.tray_drag.is_some() || (panel.open.is_none() && self.config.tray_pins.is_empty()) {
            return None;
        }
        let source = WindowFromPoint(cursor);
        if source == panel.hwnd {
            let (monitor, Kind::Tray) = panel.open? else {
                return None;
            };
            let mut local = cursor;
            ScreenToClient(source, &mut local);
            let index = self
                .tray_grid(monitor)
                .hit(local.x as f32 / panel.scale, local.y as f32 / panel.scale)?;
            let entry = panel.tray.get(index)?;
            return Some((source, &entry.name, panel.scale));
        }
        let (monitor, surface) = self
            .surfaces
            .iter()
            .enumerate()
            .find(|(_, surface)| surface.top == source && surface.top_open)?;
        let screen = &surface.monitor;
        let x = (cursor.x - screen.rect.left) as f32 / screen.scale;
        let y = (cursor.y - screen.rect.top) as f32 / screen.scale;
        let (_, entry) = self.tray_pin_at(monitor, x, y)?;
        Some((source, &entry.name, screen.scale))
    }

    pub unsafe fn update_tray_tooltip(&mut self, now: u64, cursor: POINT) {
        if self.panel.tray_tooltip.is_null() {
            return;
        }
        let Some((source, label, scale)) = self.hovered_tray_icon(cursor) else {
            self.hide_tray_tooltip();
            return;
        };
        let label = label.lines().next().unwrap_or_default().trim();
        if label.is_empty() {
            self.hide_tray_tooltip();
            return;
        }
        if self
            .panel
            .tooltip
            .as_ref()
            .is_none_or(|tooltip| tooltip.source != source || tooltip.label != label)
        {
            let label = label.to_owned();
            self.hide_tray_tooltip();
            self.panel.tooltip = Some(TrayTooltip {
                source,
                label,
                show_at: now + 450,
                visible: false,
            });
        }
        let Some(tooltip) = self
            .panel
            .tooltip
            .as_mut()
            .filter(|tooltip| !tooltip.visible && now >= tooltip.show_at)
        else {
            return;
        };
        let label = shorten(&tooltip.label, 48);
        let width = (label
            .chars()
            .map(|ch| if ch.is_ascii() { 7. } else { 12. })
            .sum::<f32>()
            + 20.)
            .max(50.);
        let height = 26.;
        let mut monitor: MONITORINFO = zeroed();
        monitor.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(
            MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        ) == 0
        {
            return;
        }
        let w = (width * scale).ceil() as i32;
        let h = (height * scale).ceil() as i32;
        let bounds = monitor.rcMonitor;
        let x = (cursor.x + 10).clamp(bounds.left, (bounds.right - w).max(bounds.left));
        let y = (cursor.y + 18).clamp(bounds.top, (bounds.bottom - h).max(bounds.top));
        let canvas = Canvas::new(w, h, scale);
        let bg = self.config.top_color;
        canvas.rect(0., 0., width, height, 6., theme::alpha(bg, 248));
        canvas.text(
            &label,
            9.,
            5.,
            width - 18.,
            12.,
            theme::foreground(bg),
            false,
        );
        SetWindowTextW(self.panel.tray_tooltip, wide(&tooltip.label).as_ptr());
        canvas.present(self.panel.tray_tooltip, x, y);
        SetWindowPos(
            self.panel.tray_tooltip,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        tooltip.visible = true;
    }

    pub unsafe fn tray_right_click(&mut self, x: f32, y: f32, shift: bool) {
        let Some((monitor, Kind::Tray)) = self.panel.open else {
            return;
        };
        let Some(entry) = self
            .tray_grid(monitor)
            .hit(x, y)
            .and_then(|index| self.panel.tray.get(index))
        else {
            return;
        };
        let mut point = POINT {
            x: (x * self.panel.scale).round() as i32,
            y: (y * self.panel.scale).round() as i32,
        };
        ClientToScreen(self.panel.hwnd, &mut point);
        if shift {
            self.unpin_tray_entry(tray_key(&entry.name));
        } else if let Action::Tray(target) = &entry.action {
            let name = entry.name.clone();
            let target = target.clone();
            self.panel.tray_click = None;
            self.activate_tray_entry(&name, target, point, TrayGesture::Context);
        }
    }

    unsafe fn unpin_tray_entry(&mut self, key: String) {
        self.panel.tray_click = None;
        let count = self.config.tray_pins.len();
        self.config.tray_pins.retain(|pin| pin != &key);
        self.config.tray_pin_paths.remove(&key);
        self.panel.offline_tray_pins.remove(&key);
        if self.config.tray_pins.len() != count {
            self.config.save();
            self.redraw_tray_surfaces();
            self.draw_panel();
        }
    }

    pub unsafe fn cancel_tray_drag(&mut self) {
        if self.panel.tray_drag.take().is_some_and(|drag| drag.moved) {
            self.redraw_tray_surfaces();
        }
    }

    pub unsafe fn tray_move(&mut self, x: f32, y: f32) {
        let Some((monitor, Kind::Tray)) = self.panel.open else {
            return;
        };
        if let Some(drag) = &mut self.panel.tray_drag {
            if !drag.moved && (x - drag.x).hypot(y - drag.y) >= 5. {
                drag.moved = true;
                self.redraw_tray_surfaces();
                self.draw_panel();
            }
        } else {
            let hover = self.tray_grid(monitor).hit(x, y);
            if hover != self.panel.tray_hover {
                self.panel.tray_hover = hover;
                self.draw_panel();
            }
        }
    }

    pub unsafe fn tray_release(&mut self, x: f32, y: f32) {
        let Some(drag) = self.panel.tray_drag.take() else {
            return;
        };
        ReleaseCapture();
        let Some((monitor, Kind::Tray)) = self.panel.open else {
            return;
        };
        let moved = drag.moved || (x - drag.x).hypot(y - drag.y) >= 5.;
        if moved {
            self.panel.tray_click = None;
            let mut cursor = POINT {
                x: (x * self.panel.scale).round() as i32,
                y: (y * self.panel.scale).round() as i32,
            };
            ClientToScreen(self.panel.hwnd, &mut cursor);
            let target = self.surfaces.iter().position(|surface| {
                let bounds = surface.monitor.rect;
                surface.top_open
                    && cursor.x >= bounds.left
                    && cursor.x < bounds.right
                    && cursor.y >= bounds.top
                    && cursor.y
                        < bounds.top
                            + (self.config.bar_height * surface.monitor.scale).ceil() as i32
            });
            if let (Some(target), Some(entry)) = (target, self.panel.tray.get(drag.index)) {
                let screen = &self.surfaces[target].monitor;
                let width = (screen.rect.right - screen.rect.left) as f32 / screen.scale;
                let (_, capacity) = self.tray_pin_slots(width);
                let key = tray_key(&entry.name);
                if !key.is_empty()
                    && !self.config.tray_pins.contains(&key)
                    && self.config.tray_pins.len() < MAX_TRAY_PINS
                    && self.tray_pin_entries().count() < capacity
                {
                    self.config.tray_pins.push(key);
                    self.remember_tray_pin_paths();
                    self.config.save();
                }
                self.close_panel();
            }
            self.redraw_tray_surfaces();
            self.draw_panel();
        } else if self.tray_grid(monitor).hit(x, y) == Some(drag.index) {
            if let Some(Entry {
                action: Action::Tray(target),
                name,
                ..
            }) = self.panel.tray.get(drag.index)
            {
                let mut point = POINT {
                    x: (x * self.panel.scale).round() as i32,
                    y: (y * self.panel.scale).round() as i32,
                };
                ClientToScreen(self.panel.hwnd, &mut point);
                self.click_tray_entry(name.clone(), target.clone(), point);
            } else if drag.index == self.panel.tray.len() {
                self.close_panel();
                self.show_native_tray();
            }
        }
    }

    pub unsafe fn temporary_taskbar(&self, hwnd: HWND) -> bool {
        self.panel.tray_visible_until.is_some() && hwnd == tray_bar()
    }

    pub unsafe fn native_tray_monitor(&self) -> HMONITOR {
        if self.panel.tray_visible_until.is_some() {
            MonitorFromWindow(tray_bar(), MONITOR_DEFAULTTONULL)
        } else {
            null_mut()
        }
    }

    unsafe fn reveal_native_tray(&mut self, now: u64) -> Option<u64> {
        let bar = tray_bar();
        if bar.is_null() {
            return None;
        }
        let reveal = IsWindowVisible(bar) == 0;
        if reveal {
            ShowWindow(bar, SW_SHOWNOACTIVATE);
        }
        if reveal || self.panel.tray_visible_until.is_some() {
            self.panel.tray_visible_until = Some(now + 20_000);
        }
        Some(if reveal { 240 } else { 0 })
    }

    unsafe fn show_native_tray(&mut self) {
        let now = self.started.elapsed().as_millis() as u64;
        self.panel.native_tray_at = self.reveal_native_tray(now).map(|delay| now + delay);
    }

    pub unsafe fn prepare_tray(&mut self) {
        let shell = tray_bar();
        if self.panel.tray_receiver.is_none()
            && self
                .panel
                .tray_observer
                .as_ref()
                .is_none_or(|observer| observer.shell() != shell)
        {
            self.panel.tray_observer = None;
            self.panel.tray_observer = tray_callbacks::Observer::start(shell);
            self.panel.tray_registration_refresh = Default::default();
        }
        if self.panel.tray_rx.is_none() {
            let (tx, rx) = mpsc::channel();
            self.panel.tray_rx = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(unsafe { tray_icons::read() });
            });
        }
    }

    pub unsafe fn start_tray_receiver(&mut self) -> std::io::Result<()> {
        self.panel.tray_receiver = Some(tray_receiver::Receiver::start()?);
        Ok(())
    }

    pub unsafe fn request_tray_icons(&self) {
        if self.panel.tray_receiver.is_some() {
            tray_receiver::request_current_icons();
        }
    }

    pub unsafe fn stop_tray_receiver(&mut self) {
        if let Some(receiver) = self.panel.tray_receiver.take() {
            drop(receiver);
            tray_receiver::request_current_icons();
        }
    }

    unsafe fn use_tray_icons(&mut self, scan: tray_icons::Scan) {
        if self.panel.tray_receiver.is_some() || self.panel.tray_observer.is_some() {
            self.panel.tray_registration_refresh.request(&scan);
        }
        let mut previous = std::mem::take(&mut self.panel.tray);
        let mut added = std::collections::HashSet::new();
        self.panel.tray = scan
            .icons
            .into_iter()
            .filter(|snapshot| added.insert(snapshot.target.identity))
            .map(|snapshot| {
                let same_icon = previous
                    .iter()
                    .position(|entry| entry.tray_identity() == Some(snapshot.target.identity));
                let old = same_icon
                    .or_else(|| {
                        previous.iter().position(|entry| {
                            entry.tray_identity().is_none()
                                && tray_names_match(&entry.name, &snapshot)
                        })
                    })
                    .map(|index| previous.remove(index));
                let tray_image = snapshot.fallback_image();
                let large_app_image = snapshot.large_app_image();
                let mut old = old;
                Entry {
                    name: old
                        .as_mut()
                        .map_or(snapshot.name, |entry| std::mem::take(&mut entry.name)),
                    icon: null_mut(),
                    usage_keys: Vec::new(),
                    file_path: None,
                    pin: None,
                    start_image: Default::default(),
                    tray_image,
                    live_image: old.as_mut().and_then(|entry| entry.live_image.take()),
                    large_app_image: large_app_image.or_else(|| old.as_mut().and_then(|entry| entry.large_app_image.take())),
                    live_revision: old.as_ref().map_or(0, |entry| entry.live_revision),
                    action: Action::Tray(Some(snapshot.target)),
                }
            })
            .collect();
        self.panel.tray.extend(previous.into_iter().filter(|entry| {
            entry.live_revision != 0
                && entry
                    .tray_identity()
                    .is_some_and(|identity| identity.is_active())
        }));
        self.refresh_live_tray(0);
        self.apply_tray_icons();
    }

    unsafe fn refresh_live_tray(&mut self, since: u64) {
        let (revision, visuals) = tray_callbacks::visuals(since);
        self.panel.tray_visual_revision = revision;
        self.panel.tray.retain_mut(|entry| {
            let Some(identity) = entry.tray_identity() else {
                return true;
            };
            let Some(visual) = visuals.iter().find(|visual| visual.identity == identity) else {
                if entry.live_revision != 0 {
                    entry.live_revision = 0;
                    entry.live_image = None;
                    return identity.is_active();
                }
                return true;
            };
            if visual.hidden {
                return false;
            }
            if visual.revision > entry.live_revision {
                if let Some(image) = tray_icons::TrayImage::from_icon(visual.icon()) {
                    entry.live_image = Some(image);
                }
                entry.live_revision = visual.revision;
            }
            true
        });
        for visual in visuals.into_iter().filter(|visual| !visual.hidden) {
            if self
                .panel
                .tray
                .iter()
                .any(|entry| entry.tray_identity() == Some(visual.identity))
            {
                continue;
            }
            let Some(snapshot) = tray_icons::from_live(&visual) else {
                continue;
            };
            let live_image = tray_icons::TrayImage::from_icon(visual.icon());
            let large_app_image = snapshot.large_app_image();
            let tray_image = live_image
                .is_none()
                .then(|| snapshot.fallback_image())
                .flatten();
            let name = snapshot.name.clone();
            self.panel.tray.retain(|entry| {
                entry.tray_identity().is_some() || !tray_names_match(&entry.name, &snapshot)
            });
            self.panel.tray.push(Entry {
                name,
                icon: null_mut(),
                usage_keys: Vec::new(),
                file_path: None,
                pin: None,
                start_image: Default::default(),
                tray_image,
                live_image,
                large_app_image,
                live_revision: visual.revision,
                action: Action::Tray(Some(snapshot.target)),
            });
        }
        self.remember_tray_pin_paths();
    }

    pub unsafe fn refresh_visible_tray(&mut self) {
        let bar = tray_bar();
        if bar.is_null() || IsWindowVisible(bar) == 0 {
            return;
        }
        if let Ok(entries) = visible_tray_items() {
            for entry in entries {
                if !self
                    .panel
                    .tray
                    .iter()
                    .any(|current| tray_key(&current.name) == tray_key(&entry.name))
                {
                    self.panel.tray.push(entry);
                }
            }
            self.apply_tray_icons();
        }
    }

    unsafe fn apply_tray_icons(&mut self) {
        for entry in self
            .panel
            .tray
            .iter_mut()
            .filter(|entry| entry.icon.is_null() && entry.tray_identity().is_none())
        {
            let name = entry.name.trim().to_lowercase();
            if let Some(app) = self
                .panel
                .apps
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .filter(|app| !app.icon.is_null())
                .filter(|app| {
                    let app_name = app.name.to_lowercase();
                    name == app_name
                        || name
                            .strip_prefix(&app_name)
                            .is_some_and(|suffix| suffix.starts_with([' ', '\n', ':']))
                })
                .max_by_key(|app| app.name.len())
            {
                entry.icon = CopyIcon(app.icon);
            }
        }
    }

    pub unsafe fn poll_tray(&mut self, now: u64) {
        if let Some(receiver) = &self.panel.tray_receiver {
            if now >= self.panel.tray_receiver_check_at {
                self.panel.tray_receiver_check_at = now + 1000;
                if !receiver.maintain() {
                    self.stop_tray_receiver();
                    self.prepare_tray();
                }
            }
        }
        if self.panel.tray_drag.is_none() {
            match self.panel.tray_rx.as_ref().map(mpsc::Receiver::try_recv) {
                Some(Ok(icons)) => {
                    self.panel.tray_rx = None;
                    if let Some(icons) = icons {
                        self.use_tray_icons(icons);
                        self.redraw_tray_surfaces();
                        if matches!(self.panel.open, Some((_, Kind::Tray))) {
                            self.draw_panel();
                        }
                    }
                }
                Some(Err(mpsc::TryRecvError::Disconnected)) => self.panel.tray_rx = None,
                _ => {}
            }
            if now >= self.panel.tray_next_visual_poll
                && (matches!(self.panel.open, Some((_, Kind::Tray)))
                    || !self.config.tray_pins.is_empty())
                && self.panel.tray_visual_revision != tray_callbacks::visual_revision()
            {
                self.panel.tray_next_visual_poll = now + 120;
                self.refresh_live_tray(self.panel.tray_visual_revision);
                self.redraw_tray_surfaces();
                if matches!(self.panel.open, Some((_, Kind::Tray))) {
                    self.draw_panel();
                }
            }
        }
        if self
            .panel
            .tray_visible_until
            .is_some_and(|until| now >= until)
        {
            self.refresh_visible_tray();
            self.panel.tray_visible_until = None;
        }
        if self.panel.native_tray_at.is_some_and(|at| now >= at) {
            self.panel.native_tray_at = None;
            let _ = open_native_overflow(tray_bar());
        }
    }

    pub fn prepare_start(&mut self) {
        if self.panel.local_pins.is_none() {
            self.panel.local_pins = Some(local_start_entries(&self.config.start_local_pins));
        }
        if self.panel.apps_rx.is_none()
            && self
                .panel
                .apps_last_refresh
                .is_none_or(|at| at.elapsed().as_secs() >= 20)
        {
            self.panel.apps_last_refresh = Some(Instant::now());
            self.panel.apps_rx = Some(load_start_entries(|| Some(unsafe { installed_apps() })));
        }
        if self.panel.controls.is_none() && self.panel.controls_rx.is_none() {
            self.panel.controls_rx = Some(load_start_entries(|| {
                Some(unsafe {
                    shell_folder_entries(&shell::FOLDERID_ControlPanelFolder).unwrap_or_default()
                })
            }));
        }
        if self.panel.pins_rx.is_none() {
            self.panel.pins_rx = Some(load_start_entries(|| {
                start_pin_targets().map(|targets| {
                    targets
                        .iter()
                        .filter_map(|pin| unsafe { start_pin_entry(pin) })
                        .collect()
                })
            }));
        }
    }

    pub unsafe fn poll_start(&mut self) {
        // A Microsoft sign-in can appear as MACHINE\username, so the
        // PrincipalSource lookup runs asynchronously and is polled without
        // blocking painting, typing or hovering.
        let account_update = self.panel.profile_rx.as_ref().and_then(|receiver| match receiver.try_recv() {
            Ok(profile) => Some(Some(profile)),
            Err(mpsc::TryRecvError::Disconnected) => Some(None),
            Err(mpsc::TryRecvError::Empty) => None,
        });
        if let Some(next) = account_update {
            self.panel.profile_rx = None;
            if let Some(profile) = next {
                self.panel.profile = profile;
                if matches!(self.panel.open, Some((_, Kind::Start))) {
                    self.draw_panel();
                }
            }
        }
        let apps = collect_start_entries(&mut self.panel.apps_rx, &mut self.panel.apps);
        let controls = collect_start_entries(&mut self.panel.controls_rx, &mut self.panel.controls);
        let pins = self.panel.start_drag.is_none()
            && collect_start_entries(&mut self.panel.pins_rx, &mut self.panel.pins);
        if pins {
            if self.panel.start_folder.is_some() && self.start_grid().0.is_none() {
                self.panel.start_folder = None;
            }
            let count = self.start_grid().1.len();
            self.panel.pin_offset = self
                .panel
                .pin_offset
                .min((count.saturating_sub(1) / START_PAGE) * START_PAGE);
        }
        if apps {
            self.apply_tray_icons();
            self.redraw_tray_surfaces();
        }
        if let Some((_, kind)) = self.panel.open {
            if (kind == Kind::Start && (apps || pins || controls)) || (kind == Kind::Tray && apps) {
                self.panel.offset = self
                    .panel
                    .offset
                    .min(self.panel.search_results().len().saturating_sub(ROWS));
                self.draw_panel();
            }
        }
    }
    pub unsafe fn check_panel_outside(&mut self, cursor: POINT) {
        if self.panel.start_context.is_some() {
            let foreground = GetForegroundWindow();
            let menu = self.panel.start_context_hwnd;
            let mut bounds = RECT::default();
            let inside = GetWindowRect(menu, &mut bounds) != 0 && PtInRect(&bounds, cursor) != 0;
            let pressed =
                GetAsyncKeyState(VK_LBUTTON as i32) < 0 || GetAsyncKeyState(VK_RBUTTON as i32) < 0;
            let lost_focus =
                !foreground.is_null() && foreground != menu && foreground != self.panel.hwnd;
            if lost_focus || (!inside && pressed) {
                self.close_start_context(false);
            } else if inside {
                return;
            }
        }
        if self.panel.tray_drag.is_some()
            || self.panel.start_drag.is_some()
            || self.panel.mixer.dragging()
        {
            return;
        }
        let Some((monitor, kind)) = self.panel.open else {
            return;
        };
        if kind == Kind::Power {
            let foreground = GetForegroundWindow();
            if !foreground.is_null()
                && foreground != self.panel.hwnd
                && foreground != self.surfaces[monitor].top
            {
                self.close_panel();
                return;
            }
        }
        let left_held = GetAsyncKeyState(VK_LBUTTON as i32) < 0;
        if kind == Kind::Start {
            // A mouse button held before Win opened Start is not a new
            // outside click. Re-arm only once that original press is released.
            if !self
                .panel
                .opening_mouse_press
                .should_check_outside(left_held)
            {
                return;
            }
        } else if !left_held {
            return;
        }
        let mut rect: RECT = zeroed();
        GetWindowRect(self.panel.hwnd, &mut rect);
        let inside = |r: RECT| {
            cursor.x >= r.left && cursor.x < r.right && cursor.y >= r.top && cursor.y < r.bottom
        };
        if inside(rect) {
            return;
        }
        let bar = &self.surfaces[monitor].monitor;
        let width = (bar.rect.right - bar.rect.left) as f32 / bar.scale;
        let x = (cursor.x - bar.rect.left) as f32 / bar.scale;
        let y = (cursor.y - bar.rect.top) as f32 / bar.scale;
        if kind == Kind::WeatherCity && self.surfaces[monitor].expanded {
            let layout = bar.notch_layout(&self.config, NotchView::Weather);
            let (body_x, body_y) = layout.point(width, self.config.bar_height, x, y);
            if weather::city_button(body_x, body_y) == weather::CITY_BUTTON
                || matches!(
                    hover::status_hit(
                        width,
                        self.config.bar_height,
                        true,
                        layout.scale,
                        x,
                        y,
                        self.status.slots()
                    ),
                    10..=13
                )
            {
                return;
            }
        }
        if matches!(
            hover::status_hit(
                width,
                self.config.bar_height,
                false,
                1.,
                x,
                y,
                self.status.slots()
            ),
            0 | 1 | 3 | hover::POWER
        ) {
            return;
        }
        self.close_panel();
    }

    pub unsafe fn toggle_panel(&mut self, monitor: usize, kind: Kind) {
        let previous = self.panel.open;
        self.close_panel();
        if previous == Some((monitor, kind)) {
            return;
        }
        let surface = &self.surfaces[monitor];
        let bounds = surface.monitor.rect;
        let scale = surface.monitor.scale;
        self.panel.origin = POINT {
            x: bounds.left + (8. * scale).round() as i32,
            y: bounds.top + (self.config.bar_height * scale).ceil() as i32 + 4,
        };
        self.panel.scale = scale;
        self.panel.query.clear();
        self.panel.query_edit = search_edit::Edit::default();
        self.panel.key_focus = None;
        self.focus_panel_search(matches!(kind, Kind::Start | Kind::WeatherCity));
        self.panel.offset = 0;
        self.panel.power_menu = power_menu::Menu::default();
        self.panel.pin_offset = 0;
        self.panel.start_folder = None;
        self.panel.start_hover = None;
        self.panel.profile_open = false;
        self.panel.tray_hover = None;
        self.panel.opening_mouse_press =
            OpeningMousePress::new(kind == Kind::Start && GetAsyncKeyState(VK_LBUTTON as i32) < 0);
        self.panel.open = Some((monitor, kind));
        let now = self.started.elapsed().as_millis() as u64;
        self.panel.reveal.set(true, now, self.config.animations);
        if kind == Kind::Start {
            self.panel.scale = scale
                .min(((bounds.right - bounds.left - 16) as f32 / START_WIDTH).max(0.25))
                .min(((bounds.bottom - self.panel.origin.y - 8) as f32 / START_HEIGHT).max(0.25));
        }
        if kind == Kind::PipNotice {
            self.panel.scale = scale
                .min(((bounds.right - bounds.left - 16) as f32 / pip::NOTICE_WIDTH).max(0.25))
                .min(
                    ((bounds.bottom - self.panel.origin.y - 8) as f32 / pip::NOTICE_HEIGHT)
                        .max(0.25),
                );
            self.panel.origin.x = bounds.left
                + (bounds.right
                    - bounds.left
                    - (pip::NOTICE_WIDTH * self.panel.scale).ceil() as i32)
                    / 2;
        }
        if kind == Kind::Power {
            let inset = (8. * scale).round() as i32;
            self.panel.scale = scale
                .min(
                    ((bounds.right - bounds.left - inset * 2) as f32 / power_menu::WIDTH).max(0.25),
                )
                .min(
                    ((bounds.bottom - self.panel.origin.y - inset) as f32 / power_menu::HEIGHT)
                        .max(0.25),
                );
            self.panel.origin.x =
                bounds.right - inset - (power_menu::WIDTH * self.panel.scale).ceil() as i32;
        }
        if kind == Kind::Mixer {
            let available = (bounds.bottom - self.panel.origin.y - 8) as f32;
            self.panel.scale = scale.min((available / mixer::MIN_HEIGHT).max(0.25));
            let width = (bounds.right - bounds.left) as f32 / self.panel.scale;
            let height = available / self.panel.scale;
            self.panel
                .mixer
                .open(width, height, self.started.elapsed().as_millis() as u64);
        }
        if kind == Kind::WeatherCity {
            self.weather.reset_search();
            let (width, height) = (weather::PICKER_WIDTH, weather::PICKER_HEIGHT);
            self.panel.origin.y += (self.surfaces[monitor]
                .monitor
                .notch_layout(&self.config, NotchView::Weather)
                .body_height
                * scale)
                .ceil() as i32;
            let available = (bounds.bottom - self.panel.origin.y - 8) as f32;
            self.panel.scale = scale
                .min(((bounds.right - bounds.left - 16) as f32 / width).max(0.25))
                .min((available / height).max(0.25));
            let width = (width * self.panel.scale).ceil() as i32;
            self.panel.origin.x = bounds.left + (bounds.right - bounds.left - width) / 2;
        }
        self.draw_top(monitor);
        self.draw_panel();
        SetWindowPos(
            self.panel.hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
        SetForegroundWindow(self.panel.hwnd);
        SetFocus(self.panel.hwnd);
        if matches!(kind, Kind::Start | Kind::WeatherCity) {
            self.draw_panel();
        }
        match kind {
            Kind::Start => {
                if !drop_target::register_start(self.panel.hwnd, self.controller) {
                    DragAcceptFiles(self.panel.hwnd, 1);
                }
                self.prepare_start();
            }
            Kind::Tray => self.prepare_tray(),
            Kind::Mixer | Kind::WeatherCity | Kind::Power | Kind::PipNotice => {}
        }
        self.schedule_visibility();
    }
    pub unsafe fn close_panel(&mut self) {
        self.close_start_context(false);
        self.panel.start_group_rename = None;
        if matches!(self.panel.open, Some((_, Kind::Start))) {
            drop_target::revoke(self.panel.hwnd);
            DragAcceptFiles(self.panel.hwnd, 0);
            self.panel.profile_open = false;
        }
        if matches!(self.panel.open, Some((_, Kind::WeatherCity))) {
            self.weather.reset_search();
        }
        self.panel.tray_click = None;
        self.hide_tray_tooltip();
        let start_dragging = self.panel.start_drag.take().is_some();
        let dragging =
            self.panel.tray_drag.take().is_some() || start_dragging || self.panel.mixer.dragging();
        self.panel.mixer.close();
        if dragging && GetCapture() == self.panel.hwnd {
            ReleaseCapture();
        }
        let now = self.started.elapsed().as_millis() as u64;
        if let Some(monitor) = self.panel.close(&self.frost, now, self.config.animations) {
            if self
                .surfaces
                .get(monitor)
                .is_some_and(|surface| surface.top_open)
            {
                self.draw_top(monitor);
            }
            self.schedule_visibility();
        }
    }

    pub unsafe fn animate_panel_visibility(&mut self, now: u64) {
        if self.panel.reveal.step(now) {
            if self.panel.open.is_none() && !self.panel.reveal.active() {
                self.panel.hide_frame(&self.frost);
            } else {
                self.panel.paint_frame(&self.frost, now);
            }
        }
    }

    pub fn panel_visibility_active(&self) -> bool {
        self.panel.reveal.active()
    }
    pub unsafe fn draw_panel(&self) {
        let Some((monitor, kind)) = self.panel.open else {
            return;
        };
        if kind == Kind::Tray {
            self.draw_tray_grid(monitor);
            return;
        }
        if kind == Kind::Mixer {
            self.draw_mixer(monitor);
            return;
        }
        if kind == Kind::Power {
            self.draw_power_menu();
            return;
        }
        if kind == Kind::PipNotice {
            self.draw_pip_notice();
            return;
        }
        let panel = &self.panel;
        if kind == Kind::WeatherCity {
            let canvas = Canvas::new(
                (weather::PICKER_WIDTH * panel.scale).ceil() as i32,
                (weather::PICKER_HEIGHT * panel.scale).ceil() as i32,
                panel.scale,
            )
            .with_press(self.control_press(panel.hwnd));
            let bg = self.config.top_color;
            let radius = self.config.panel_radius(18.);
            self.weather.draw_picker(
                &canvas,
                &panel.query,
                theme::alpha(bg, 246),
                theme::foreground(bg),
                self.config.accent,
                radius,
                (panel.search_focus && GetFocus() == panel.hwnd)
                    .then_some((&panel.query_edit, panel.caret_visible)),
            );
            if let Some(dir) = &self.render_dir {
                canvas.save(&dir.join("weather-city-picker.png"));
            }
            panel.present(
                &self.frost,
                PanelFrame {
                    canvas,
                    origin: panel.origin,
                    frost_radius: None,
                },
                self.started.elapsed().as_millis() as u64,
            );
            return;
        }
        let canvas = Canvas::new(
            (START_WIDTH * panel.scale).ceil() as i32,
            (START_HEIGHT * panel.scale).ceil() as i32,
            panel.scale,
        )
        .with_press(self.control_press(panel.hwnd));
        let radius = self.config.panel_radius(20.);
        let bg = self.config.top_color | 0xff000000;
        let fg = theme::foreground(bg);
        let soft = theme::mix(bg, fg, 0.70);
        let tint = self.panel_surface(self.config.start_transparency, self.config.start_frosted);
        let surface = theme::alpha(theme::mix(tint, fg, 0.035), (tint >> 24) as u8);
        let divider = theme::alpha(fg, 24);
        let hover_fill = theme::alpha(fg, 24);
        canvas.rect(0., 0., START_WIDTH, START_HEIGHT, radius, surface);
        let search_focused = panel.search_focus && GetFocus() == panel.hwnd;
        let search_fill = if canvas.pressed(START_MARGIN, 23., START_SEARCH_WIDTH, 44.) {
            9
        } else if search_focused || panel.start_hover == Some(StartHover::SearchBox) {
            22
        } else {
            15
        };
        canvas.rect(
            START_MARGIN,
            23.,
            START_SEARCH_WIDTH,
            44.,
            13.,
            theme::alpha(fg, search_fill),
        );
        canvas.focus_outline(
            START_MARGIN,
            23.,
            START_SEARCH_WIDTH,
            44.,
            13.,
            if search_focused {
                theme::mix(theme::normalize_accent(self.config.accent), fg, 0.35)
            } else {
                divider
            },
        );
        if search_focused {
            panel.query_edit.paint_styled(
                &canvas,
                &panel.query,
                73.,
                35.,
                START_SEARCH_TEXT_WIDTH,
                fg,
                panel.caret_visible,
                START_SEARCH_FONT_SIZE,
                true,
                2., // Keep the caret clear of the last glyph without moving selections.
            );
        }
        canvas.glyph("\u{E721}", 46., 37., 16., soft);
        if panel.query.is_empty() {
            canvas.text_line(
                "Uygulama, ayar veya dosya ara",
                73.,
                34.,
                START_SEARCH_TEXT_WIDTH,
                15.,
                soft,
                false,
            );
        } else {
            canvas.text_line(
                &panel.query,
                73.,
                33.,
                START_SEARCH_TEXT_WIDTH,
                START_SEARCH_FONT_SIZE,
                fg,
                true,
            );
            canvas.glyph("\u{E711}", START_PROFILE_X - 33., 38., 13., soft);
        }
        let pin_color = theme::normalize_accent(self.config.accent);
        let profile_hovered = panel.start_hover == Some(StartHover::Profile);
        let profile_background = if panel.profile_open {
            theme::alpha(pin_color, 73)
        } else if profile_hovered {
            theme::alpha(fg, 35)
        } else {
            theme::alpha(fg, 20)
        };
        canvas.rect(
            START_PROFILE_X,
            20.,
            START_PROFILE_WIDTH,
            50.,
            14.,
            profile_background,
        );
        if panel.profile_open {
            canvas.focus_outline(START_PROFILE_X,20.,START_PROFILE_WIDTH,50.,14.,theme::alpha(pin_color,130));
        }
        canvas.circle(
            START_PROFILE_X + 11., 27., 36.,
            if panel.profile.connected {theme::alpha(pin_color,230)} else {theme::alpha(fg, 60)},
        );
        if panel.profile.connected {
            canvas.centered_text_line(
                &panel.profile.initial(), START_PROFILE_X + 11., 35., 36., 18., fg, true
            );
            canvas.circle(START_PROFILE_X + 38., 51., 10., 0xff4db56c);
        } else {
            canvas.glyph("\u{E77B}", START_PROFILE_X + 19., 36., 20., fg);
        }
        canvas.text_line(&panel.profile.name, START_PROFILE_X + 57., 29., 111., 16., fg, true);
        canvas.text_line(
            panel.profile.short_status(),
            START_PROFILE_X + 57., 51., 111., 12., if panel.profile.connected {0xff88d7a4}else{soft}, false
        );
        let mut floating_icon = None;
        if !panel.query.is_empty() {
            canvas.heavy_text_line(
                "Arama sonuçları",
                START_MARGIN,
                82.,
                START_CONTENT,
                14.,
                fg,
                false,
            );
            let results = panel
                .search_results()
                .into_iter()
                .skip(panel.offset)
                .take(ROWS);
            for (i, result) in results.enumerate() {
                let y = START_SEARCH_TOP + i as f32 * ROW_HEIGHT;
                if panel.start_hover == Some(StartHover::Search(i))
                    && !canvas.pressed(START_MARGIN, y, START_CONTENT, 41.)
                {
                    canvas.rect(START_MARGIN, y, START_CONTENT, 41., 9., hover_fill);
                }
                match result {
                    SearchResult::App(entry) | SearchResult::Control(entry) => {
                        self.draw_start_icon(&canvas, entry, 43., y + 7., 26., soft)
                    }
                    SearchResult::Bundled(app) => canvas.glyph(app.glyph(), 47., y + 11., 19., soft),
                    SearchResult::Windows(_) => canvas.glyph("\u{E713}", 47., y + 11., 19., soft),
                    SearchResult::Files => canvas.glyph("\u{E8B7}", 47., y + 11., 19., soft),
                }
                canvas.heavy_text_line(
                    result.name(),
                    84.,
                    y + 4.,
                    START_CONTENT - 68.,
                    13.,
                    fg,
                    false,
                );
                canvas.text_line(
                    result.category(),
                    84.,
                    y + 22.,
                    START_CONTENT - 68.,
                    11.,
                    soft,
                    false,
                );
            }
        } else {
            let (folder, pins) = self.start_grid();
            let drag = panel.start_drag.as_ref().filter(|drag| drag.moved);
            let dragged = drag.and_then(|drag| match pins.get(drag.index)? {
                StartTile::App(entry) => Some((drag, *entry)),
                StartTile::Folder { .. } => None,
            });
            floating_icon = dragged;
            let drop_index = drag
                .filter(|_| folder.is_none())
                .and_then(|drag| self.start_tile_index(drag.cursor.0, drag.cursor.1))
                .filter(|index| drag.is_some_and(|drag| drag.index != *index));
            if folder.is_some() {
                if dragged.is_some_and(|(drag, _)| {
                    (START_MARGIN..START_MARGIN + 44.).contains(&drag.cursor.0)
                        && (74. ..106.).contains(&drag.cursor.1)
                }) {
                    canvas.rect(START_MARGIN - 5., 75., 29., 29., 7., theme::alpha(fg, 65));
                }
                canvas.glyph("\u{E72B}", START_MARGIN + 2., 82., 15., fg);
            }
            canvas.heavy_text_line(
                folder.unwrap_or("Sabitlenenler"),
                if folder.is_some() {
                    START_MARGIN + 31.
                } else {
                    START_MARGIN
                },
                82.,
                START_CONTENT - 155.,
                15.,
                fg,
                false,
            );
            if folder.is_none() && panel.start_drag.is_some() {
                let hint_x = START_MARGIN + 142.;
                let hint_width = 296.;
                canvas.rect(
                    hint_x,
                    76.,
                    hint_width,
                    29.,
                    9.,
                    theme::alpha(pin_color, 48),
                );
                canvas.heavy_text_line(
                    "Shift basılı tutarak grup oluştur",
                    hint_x + 12.,
                    82.,
                    hint_width - 24.,
                    14.,
                    fg,
                    false,
                );
            }
            if pins.len() > START_PAGE {
                let page = panel.pin_offset / START_PAGE + 1;
                let pages = pins.len().div_ceil(START_PAGE);
                canvas.glyph(
                    "\u{E76B}",
                    START_WIDTH - 126.,
                    83.,
                    13.,
                    if page > 1 { fg } else { soft },
                );
                canvas.text(
                    &format!("{page} / {pages}"),
                    START_WIDTH - 98.,
                    83.,
                    45.,
                    12.,
                    soft,
                    true,
                );
                canvas.glyph(
                    "\u{E76C}",
                    START_WIDTH - 44.,
                    83.,
                    13.,
                    if page < pages { fg } else { soft },
                );
            }
            if pins.is_empty() {
                let message = if panel.pins_rx.is_some() {
                    "Sabitlenenler yükleniyor…"
                } else {
                    "Sabitlenen uygulama yok."
                };
                canvas.text(message, START_MARGIN, 129., START_CONTENT, 13., soft, true);
            }
            for (i, item) in pins
                .iter()
                .skip(panel.pin_offset)
                .take(START_PAGE)
                .enumerate()
            {
                let x = START_MARGIN + (i % START_COLUMNS) as f32 * START_TILE_WIDTH;
                let center = x + START_TILE_WIDTH / 2.;
                let y = START_GRID_TOP + (i / START_COLUMNS) as f32 * START_TILE_HEIGHT;
                let drop_target = drop_index == Some(panel.pin_offset + i);
                let hovered = drag.is_none()
                    && panel.start_hover == Some(StartHover::Grid(panel.pin_offset + i))
                    && !canvas.pressed(x + 7., y + 1., START_TILE_WIDTH - 14., 82.);
                if drop_target || hovered {
                    canvas.rect(
                        x + 7.,
                        y + 1.,
                        START_TILE_WIDTH - 14.,
                        82.,
                        13.,
                        if drop_target {
                            theme::alpha(fg, 58)
                        } else {
                            hover_fill
                        },
                    );
                }
                let name = match item {
                    StartTile::App(entry) => {
                        if !dragged.is_some_and(|(drag, _)| drag.index == panel.pin_offset + i) {
                            self.draw_start_icon(&canvas, entry, center - 22., y + 11., 44., soft);
                        }
                        entry.name.as_str()
                    }
                    StartTile::Folder { name, members, .. } => {
                        for (slot, entry) in members.iter().take(4).enumerate() {
                            self.draw_start_icon(
                                &canvas,
                                entry,
                                center - 19. + (slot % 2) as f32 * 20.,
                                y + 13. + (slot / 2) as f32 * 20.,
                                18.,
                                soft,
                            );
                        }
                        name
                    }
                };
                canvas.heavy_text_line(name, x + 2., y + 63., START_TILE_WIDTH - 4., 12., fg, true);
            }
            canvas.rect(
                START_MARGIN,
                START_GRID_END + 11.,
                START_CONTENT,
                1.,
                0.,
                divider,
            );
            if let Some((drag, _)) = dragged.filter(|_| folder.is_some()) {
                let active = Self::start_ungroup_target(drag.cursor.0, drag.cursor.1);
                canvas.rect(
                    START_MARGIN,
                    START_UNGROUP_TOP,
                    START_CONTENT,
                    START_UNGROUP_BOTTOM - START_UNGROUP_TOP,
                    10.,
                    theme::alpha(fg, if active { 64 } else { 24 }),
                );
                canvas.centered_text_line(
                    "Grup dışına çıkarmak için buraya bırak",
                    START_MARGIN,
                    (START_UNGROUP_TOP + START_UNGROUP_BOTTOM) / 2. - 8.,
                    START_CONTENT,
                    14.,
                    fg,
                    true,
                );
            } else if self.config.start_frequent {
                canvas.heavy_text_line(
                    "Sık kullanılanlar",
                    START_MARGIN,
                    422.,
                    START_CONTENT,
                    14.,
                    fg,
                    false,
                );
                let recent = panel.frequent_apps(&self.config.start_app_usage);
                if recent.is_empty() {
                    canvas.text(
                        "Uygulamaları kullandıkça burada görünecekler.",
                        START_MARGIN,
                        464.,
                        START_CONTENT,
                        12.,
                        soft,
                        true,
                    );
                }
                for (i, entry) in recent.into_iter().enumerate() {
                    let x = START_MARGIN + (i % 2) as f32 * (START_RECENT_WIDTH + 18.);
                    let y = START_RECENT_TOP + (i / 2) as f32 * START_RECENT_STEP;
                    if panel.start_hover == Some(StartHover::Recent(i))
                        && !canvas.pressed(x, y, START_RECENT_WIDTH, 41.)
                    {
                        canvas.rect(x, y, START_RECENT_WIDTH, 41., 10., hover_fill);
                    }
                    self.draw_start_icon(&canvas, entry, x + 10., y + 8., 25., soft);
                    canvas.heavy_text_line(
                        &entry.name,
                        x + 47.,
                        y + 13.,
                        START_RECENT_WIDTH - 56.,
                        12.,
                        fg,
                        false,
                    );
                }
            }
        }
        canvas.rect(START_MARGIN, START_FOOTER_Y, START_CONTENT, 1., 0., divider);
        let footer_hover = panel.start_hover == Some(StartHover::Footer)
            && !canvas.pressed(START_MARGIN, START_FOLDER_Y, 229., 30.);
        if footer_hover {
            canvas.rect(START_MARGIN, START_FOLDER_Y, 229., 30., 9., hover_fill);
        }
        canvas.heavy_text_line(
            "Windows çubuğunu göster  ↗",
            START_MARGIN + 7.,
            START_FOLDER_Y + 7.,
            215.,
            12.,
            if footer_hover { fg } else { soft },
            false,
        );
        let shortcuts = start_folders(&self.config)
            .enumerate()
            .map(|(index, folder)| {
                (
                    folder.x,
                    folder.glyph,
                    folder.label,
                    StartHover::Folder(index),
                )
            })
            .chain([(
                START_SETTINGS_X,
                "\u{E713}",
                "Ayarlar",
                StartHover::WindowsSettings,
            )]);
        for (x, glyph, label, hover) in shortcuts {
            if panel.start_hover == Some(hover)
                && !canvas.pressed(x, START_FOLDER_Y, START_FOLDER_WIDTH, 30.)
            {
                canvas.rect(x, START_FOLDER_Y, START_FOLDER_WIDTH, 30., 9., hover_fill);
            }
            if matches!(hover, StartHover::Folder(_)) {
                canvas.bold_glyph(glyph, x + 9., START_FOLDER_Y + 7., 15., fg);
            } else {
                canvas.glyph(glyph, x + 9., START_FOLDER_Y + 7., 15., fg);
            }
            canvas.heavy_text_line(
                label,
                x + 27.,
                START_FOLDER_Y + 7.,
                START_FOLDER_WIDTH - 26.,
                12.,
                fg,
                false,
            );
        }
        if let Some((drag, entry)) = floating_icon {
            let x = (drag.cursor.0 - 26.).clamp(0., START_WIDTH - 52.);
            let y = (drag.cursor.1 - 26.).clamp(0., START_HEIGHT - 52.);
            canvas.rect(x, y, 52., 52., 11., theme::mix(bg, fg, 0.19));
            self.draw_start_icon(&canvas, entry, x + 6., y + 6., 40., soft);
        }
        if panel.profile_open {
            let (x,y,w,h)=(START_ACCOUNT_MENU_X,START_ACCOUNT_MENU_Y,START_ACCOUNT_MENU_W,START_ACCOUNT_MENU_H);
            canvas.rect(x+3.,y+5.,w-3.,h-3.,18.,0x68111218);
            canvas.rect(x,y,w,h,18.,theme::mix(bg,fg,0.17));
            canvas.focus_outline(x,y,w,h,18.,theme::alpha(fg,64));
            canvas.heavy_text_line("WINDOWS PROFİLİ",x+18.,y+15.,w-40.,13.,soft,false);
            canvas.circle(x+20.,y+49.,58.,if panel.profile.connected{pin_color}else{theme::alpha(fg,55)});
            if panel.profile.connected {
                canvas.centered_text_line(&panel.profile.initial(),x+20.,y+63.,58.,25.,fg,true);
                canvas.circle(x+67.,y+92.,13.,0xff4db56c);
            } else {
                canvas.glyph("\u{E77B}",x+37.,y+66.,24.,fg);
            }
            canvas.heavy_text_line(&panel.profile.name,x+93.,y+57.,w-111.,21.,fg,false);
            canvas.text_line(panel.profile.subtitle(),x+93.,y+86.,w-111.,14.,
                if panel.profile.connected {0xff8dd7a4}else{soft},false);
            canvas.line(x+18.,y+124.,x+w-18.,y+124.,1.,theme::alpha(fg,48));
            canvas.text_line(
                if panel.profile.connected {
                    "Bu cihazda Microsoft hesabın kullanılıyor."
                } else if panel.profile.verified {
                    "Bu oturum bir yerel Windows hesabı."
                } else {
                    "Windows hesabının türü henüz doğrulanmadı."
                },
                x+20.,y+137.,w-40.,13.,soft,false
            );
            canvas.rect(x+16.,START_ACCOUNT_ACTION_Y,w-32.,45.,12.,
                if panel.start_hover == Some(StartHover::ProfileSettings) {
                    theme::alpha(pin_color,100)
                } else {
                    theme::alpha(fg,37)
                });
            canvas.glyph("\u{E713}",x+30.,START_ACCOUNT_ACTION_Y+14.,19.,fg);
            canvas.heavy_text_line(
                "Windows hesap ayarları",
                x+65.,START_ACCOUNT_ACTION_Y+13.,w-93.,16.,fg,true
            );
            canvas.glyph("\u{E76C}",x+w-40.,START_ACCOUNT_ACTION_Y+15.,15.,fg);
        }
        if let Some(dir) = &self.render_dir {
            canvas.save(&dir.join("panel-start.png"));
        }
        if let Some((x, y, w, h)) = panel
            .key_focus
            .and_then(|index| self.start_key_targets().get(index).copied())
        {
            canvas.focus_outline(x, y, w, h, 8., fg);
        }
        if let Some(rename) = &panel.start_group_rename {
            rename.draw(&canvas, panel, bg, pin_color, radius);
        }
        panel.present(
            &self.frost,
            PanelFrame {
                canvas,
                origin: panel.origin,
                frost_radius: self.config.start_frosted.then_some(radius),
            },
            self.started.elapsed().as_millis() as u64,
        );
    }

    unsafe fn draw_start_icon(
        &self,
        canvas: &Canvas,
        entry: &Entry,
        x: f32,
        y: f32,
        size: f32,
        color: u32,
    ) {
        if let Some(image) = entry
            .start_image
            .get_or_init(|| tray_icons::TrayImage::from_icon(entry.icon))
        {
            canvas.draw_icon_image(image.bitmap, x, y, size);
        } else {
            canvas.glyph("\u{E8A7}", x, y, size, color);
        }
    }

    fn panel_surface(&self, preference: Option<u8>, frosted: bool) -> u32 {
        // Keep the panel's empty space hit-testable even at maximum transparency.
        let tint = theme::transparent_tint(
            self.config.top_color,
            self.config.panel_transparency(preference),
        );
        let tint = theme::frost_tint(tint, frosted);
        theme::alpha(tint, (tint >> 24).max(1) as u8)
    }

    pub unsafe fn open_pip_notice(&mut self, monitor: usize, source: HWND, detected: bool) {
        let Some(notice) = pip::Notice::from_window(source, detected) else {
            return;
        };
        if monitor >= self.surfaces.len() {
            return;
        }
        if matches!(self.panel.open, Some((_, Kind::PipNotice))) {
            self.close_panel();
        }
        self.panel.pip_notice = Some(notice);
        self.toggle_panel(monitor, Kind::PipNotice);
    }

    unsafe fn draw_pip_notice(&self) {
        let panel = &self.panel;
        let Some(notice) = &panel.pip_notice else {
            return;
        };
        let canvas = Canvas::new(
            (pip::NOTICE_WIDTH * panel.scale).ceil() as i32,
            (pip::NOTICE_HEIGHT * panel.scale).ceil() as i32,
            panel.scale,
        );
        let radius = self.config.panel_radius(17.);
        let bg = self.config.top_color;
        let surface = theme::mix(bg, theme::foreground(bg), 0.055);
        notice.draw(
            &canvas,
            theme::alpha(surface, if self.config.top_frosted { 235 } else { 255 }),
            theme::normalize_accent(self.config.accent),
            radius,
        );
        panel.present(
            &self.frost,
            PanelFrame {
                canvas,
                origin: panel.origin,
                frost_radius: self.config.top_frosted.then_some(radius),
            },
            self.started.elapsed().as_millis() as u64,
        );
    }

    pub unsafe fn install_pip_extension(&mut self) {
        if self
            .panel
            .pip_notice
            .as_mut()
            .is_some_and(|notice| notice.launch())
        {
            self.close_panel();
        } else {
            self.draw_panel();
        }
    }

    unsafe fn draw_power_menu(&self) {
        let panel = &self.panel;
        let canvas = Canvas::new(
            (power_menu::WIDTH * panel.scale).ceil() as i32,
            (panel.power_menu.height() * panel.scale).ceil() as i32,
            panel.scale,
        )
        .with_press(self.control_press(panel.hwnd));
        let radius = self.config.panel_radius(17.);
        let bg = self.config.top_color;
        let tint = theme::mix(bg, theme::foreground(bg), 0.035);
        panel.power_menu.draw(
            &canvas,
            theme::alpha(tint, if self.config.top_frosted { 218 } else { 252 }),
            theme::normalize_accent(self.config.accent),
            radius,
        );
        if let Some(dir) = &self.render_dir {
            canvas.save(&dir.join("panel-power.png"));
        }
        panel.present(
            &self.frost,
            PanelFrame {
                canvas,
                origin: panel.origin,
                frost_radius: self.config.top_frosted.then_some(radius),
            },
            self.started.elapsed().as_millis() as u64,
        );
    }

    pub unsafe fn power_release(&mut self, x: f32, y: f32) {
        if matches!(self.panel.open, Some((_, Kind::Power))) {
            let action = self.panel.power_menu.release(x, y);
            self.apply_power_action(action);
        }
    }

    pub unsafe fn power_key(&mut self, key: u16, repeated: bool) -> bool {
        if !matches!(self.panel.open, Some((_, Kind::Power))) {
            return false;
        }
        if key == VK_ESCAPE && !self.panel.power_menu.back() {
            self.close_panel();
        } else {
            let action = self
                .panel
                .power_menu
                .key(key, GetKeyState(VK_SHIFT as i32) < 0, repeated);
            self.apply_power_action(action);
        }
        true
    }

    unsafe fn apply_power_action(&mut self, action: Option<power_menu::Action>) {
        let Some(action) = action else {
            self.draw_panel();
            return;
        };
        self.close_panel();
        if action == power_menu::Action::Settings {
            self.show_settings();
        } else {
            action.run(self.panel.hwnd);
        }
    }

    unsafe fn draw_tray_grid(&self, monitor: usize) {
        let grid = self.tray_grid(monitor);
        let panel = &self.panel;
        let screen = &self.surfaces[monitor].monitor;
        let scale = panel.scale;
        let logical_width = (screen.rect.right - screen.rect.left) as f32 / scale;
        let (anchor, _) = self.tray_pin_slots(logical_width);
        let (width, height) = grid.size();
        let left = (anchor + 18. - width / 2.).clamp(0., (logical_width - width).max(0.));
        let canvas = Canvas::new(
            (width * scale).ceil() as i32,
            (height * scale).ceil() as i32,
            scale,
        )
        .with_press(self.control_press(panel.hwnd));
        let fit = grid.cell / TRAY_CELL;
        let icon_size = tray_icon_size(self.config.tray_icon_size, fit);
        let inset = (grid.cell - icon_size) / 2.;
        let radius = self.config.panel_radius(TRAY_RADIUS) * fit;
        let fg = theme::foreground(self.config.top_color);
        let tint = self.panel_surface(self.config.tray_transparency, self.config.tray_frosted);
        let surface = theme::alpha(theme::mix(tint, fg, 0.035), (tint >> 24) as u8);
        canvas.rect(0., 0., width, height, radius, surface);
        for index in 0..grid.count {
            let (x, y) = grid.cell_origin(index);
            let dragged = panel
                .tray_drag
                .as_ref()
                .is_some_and(|drag| drag.moved && drag.index == index);
            let hovered =
                panel.tray_hover == Some(index) && !canvas.pressed(x, y, grid.cell, grid.cell);
            if dragged || hovered {
                canvas.rect(
                    x + 2. * fit,
                    y + 2. * fit,
                    grid.cell - 4. * fit,
                    grid.cell - 4. * fit,
                    8. * fit,
                    theme::alpha(fg, if dragged { 36 } else { 24 }),
                );
            }
            if let Some(entry) = panel.tray.get(index) {
                self.draw_tray_icon(&canvas, entry, x + inset, y + inset, icon_size, fg);
                if self.config.tray_pins.contains(&tray_key(&entry.name)) {
                    canvas.circle(x + grid.cell - 7. * fit, y + 3. * fit, 4. * fit, fg);
                }
            } else {
                canvas.glyph("\u{E8A7}", x + inset, y + inset, icon_size, fg);
            }
        }
        if let Some(dir) = &self.render_dir {
            canvas.save(&dir.join("panel-tray.png"));
        }
        panel.present(
            &self.frost,
            PanelFrame {
                canvas,
                origin: POINT {
                    x: screen.rect.left + (left * scale).round() as i32,
                    y: panel.origin.y,
                },
                frost_radius: self.config.tray_frosted.then_some(radius),
            },
            self.started.elapsed().as_millis() as u64,
        );
    }
    unsafe fn draw_mixer(&self, monitor: usize) {
        let panel = &self.panel;
        let mixer = &panel.mixer;
        let screen = &self.surfaces[monitor].monitor;
        let screen_pixels = (screen.rect.right - screen.rect.left) as f32;
        let width = screen_pixels / panel.scale;
        let bar_width = screen_pixels / screen.scale;
        let button = hover::status_buttons(
            bar_width,
            self.config.bar_height,
            false,
            1.,
            self.status.slots(),
        )
        .into_iter()
        .find(|button| button.id == 3);
        let anchor = button.map_or(bar_width, |button| button.x + button.w / 2.) * screen.scale
            / panel.scale;
        let x = (anchor - mixer.width() / 2.).clamp(0., (width - mixer.width()).max(0.));
        let canvas = Canvas::new(
            (mixer.width() * panel.scale).ceil() as i32,
            (mixer.height() * panel.scale).ceil() as i32,
            panel.scale,
        )
        .with_press(self.control_press(panel.hwnd));
        let radius = self.config.panel_radius(mixer::PANEL_RADIUS);
        mixer.draw(
            &canvas,
            &self.config,
            self.panel_surface(self.config.mixer_transparency, self.config.mixer_frosted),
            radius,
        );
        if let Some(dir) = &self.render_dir {
            canvas.save(&dir.join("panel-mixer.png"));
        }
        panel.present(
            &self.frost,
            PanelFrame {
                canvas,
                origin: POINT {
                    x: screen.rect.left + (x * panel.scale).round() as i32,
                    y: panel.origin.y,
                },
                frost_radius: self.config.mixer_frosted.then_some(radius),
            },
            self.started.elapsed().as_millis() as u64,
        );
    }

    pub unsafe fn poll_mixer(&mut self, now: u64) {
        if matches!(self.panel.open, Some((_, Kind::Mixer))) && self.panel.mixer.refresh(now) {
            self.draw_panel();
        }
    }

    pub unsafe fn mixer_move(&mut self, x: f32) {
        if self.panel.mixer.move_slider(x) {
            self.draw_panel();
        }
    }

    pub unsafe fn mixer_release(&mut self, x: f32) {
        if !self.panel.mixer.dragging() {
            return;
        }
        let changed = self.panel.mixer.release(x);
        if GetCapture() == self.panel.hwnd {
            ReleaseCapture();
        }
        if changed {
            self.draw_panel();
        }
    }

    pub fn cancel_mixer_drag(&mut self) {
        self.panel.mixer.cancel_drag();
    }

    pub unsafe fn mixer_back(&mut self) -> bool {
        if matches!(self.panel.open, Some((_, Kind::Mixer))) && self.panel.mixer.back_from_outputs()
        {
            self.draw_panel();
            true
        } else {
            false
        }
    }

    pub unsafe fn mixer_key(&mut self, key: u16) {
        if matches!(self.panel.open, Some((_, Kind::Mixer)))
            && self.panel.mixer.key(key, GetKeyState(VK_SHIFT as i32) < 0)
        {
            self.draw_panel();
        }
    }

    pub unsafe fn check_panels(&mut self) -> serde_json::Value {
        self.panel.apps = Some(installed_apps().into_iter().map(Entry::from).collect());
        self.panel.local_pins = Some(local_start_entries(&self.config.start_local_pins));
        let pin_targets = start_pin_targets();
        self.panel.pins = pin_targets.as_ref().map(|targets| {
            targets
                .iter()
                .filter_map(|pin| start_pin_entry(pin))
                .map(Entry::from)
                .collect()
        });
        self.panel.tray = visible_tray_items().unwrap_or_default();
        if let Some(icons) = tray_icons::read() {
            self.use_tray_icons(icons);
        }
        self.panel.scale = 1.;
        self.panel.open = Some((0, Kind::Start));
        self.draw_panel();
        self.panel.open = Some((0, Kind::Power));
        self.draw_panel();
        self.panel.open = Some((0, Kind::Tray));
        self.draw_panel();
        self.panel.mixer.open(mixer::WIDTH, 520., 0);
        self.panel.open = Some((0, Kind::Mixer));
        self.draw_panel();
        let mixer = self.panel.mixer.report();
        self.panel.mixer.close();
        self.panel.open = None;
        let apps = self.panel.apps.as_deref().unwrap_or(&[]);
        let launch_targets = apps.iter()
            .filter(|entry| matches!(&entry.action, Action::Launch(target) if shell::SHCreateItemFromIDList::<shell::IShellItem>(target.0 as _).is_ok()))
            .count();
        serde_json::json!({"apps":apps.len(),"app_icons":apps.iter().filter(|e|!e.icon.is_null()).count(),"launch_targets":launch_targets,"tray_entries":self.panel.tray.len(),"tray_icons":self.panel.tray.iter().filter(|entry| entry.live_image.is_some() || entry.tray_image.is_some() || !entry.icon.is_null()).count(),"tray_names":self.panel.tray.iter().map(|entry| &entry.name).collect::<Vec<_>>(),"start_pin_names":self.start_pinned_entries().map(|entry| &entry.name).collect::<Vec<_>>(),"start_frequent_names":self.panel.frequent_apps(&self.config.start_app_usage).iter().map(|entry| &entry.name).collect::<Vec<_>>(),"windows_pins":pin_targets.as_ref().map(Vec::len),"resolved_pins":self.panel.pins.as_ref().map(Vec::len),"mixer":mixer})
    }

    pub unsafe fn tray_image_report(&self) -> Vec<serde_json::Value> {
        self.panel.tray.iter().map(|entry| {
            let mut center = None;
            if let Some(image) = entry.live_image.as_ref().or(entry.tray_image.as_ref()) {
                let (mut width, mut height, mut color) = (0, 0, 0);
                GdipGetImageWidth(image.bitmap.cast(), &mut width);
                GdipGetImageHeight(image.bitmap.cast(), &mut height);
                if GdipBitmapGetPixel(image.bitmap, (width / 2) as i32, (height / 2) as i32, &mut color) == 0 {
                    center = Some(format!("{color:08X}"));
                }
            }
            serde_json::json!({ "name": entry.name, "live": entry.live_image.is_some(), "center_argb": center })
        }).collect()
    }
    pub unsafe fn panel_scroll(&mut self, delta: i16) {
        let Some((_, kind)) = self.panel.open else {
            return;
        };
        if kind == Kind::Mixer {
            if self.panel.mixer.scroll(delta) {
                self.draw_panel();
            }
            return;
        }
        if kind != Kind::Start || self.panel.start_group_rename.is_some() {
            return;
        }
        if self.panel.query.is_empty() {
            self.start_page(delta < 0);
            return;
        }
        let max = self.panel.search_results().len().saturating_sub(ROWS);
        self.panel.offset = if delta < 0 {
            (self.panel.offset + 2).min(max)
        } else {
            self.panel.offset.saturating_sub(2)
        };
        self.draw_panel();
    }
    fn start_key_targets(&self) -> Vec<(f32, f32, f32, f32)> {
        let panel = &self.panel;
        let mut targets = vec![(START_MARGIN, 23., START_SEARCH_WIDTH, 44.)];
        if !panel.query.is_empty() {
            let count = panel
                .search_results()
                .len()
                .saturating_sub(panel.offset)
                .min(ROWS);
            targets.extend((0..count).map(|i| {
                (
                    START_MARGIN,
                    START_SEARCH_TOP + i as f32 * ROW_HEIGHT,
                    START_CONTENT,
                    41.,
                )
            }));
        } else {
            let (folder, tiles) = self.start_grid();
            if folder.is_some() {
                targets.push((START_MARGIN, 76., 38., 28.));
            }
            targets.extend(
                tiles
                    .iter()
                    .skip(panel.pin_offset)
                    .take(START_PAGE)
                    .enumerate()
                    .map(|(i, _)| {
                        (
                            START_MARGIN + (i % START_COLUMNS) as f32 * START_TILE_WIDTH + 7.,
                            START_GRID_TOP + (i / START_COLUMNS) as f32 * START_TILE_HEIGHT + 1.,
                            START_TILE_WIDTH - 14.,
                            82.,
                        )
                    }),
            );
            targets.extend(
                panel
                    .frequent_apps(&self.config.start_app_usage)
                    .iter()
                    .enumerate()
                    .map(|(i, _)| {
                        (
                            START_MARGIN + (i % 2) as f32 * (START_RECENT_WIDTH + 18.),
                            START_RECENT_TOP + (i / 2) as f32 * START_RECENT_STEP,
                            START_RECENT_WIDTH,
                            41.,
                        )
                    }),
            );
        }
        targets.push((START_MARGIN, START_FOLDER_Y, 229., 30.));
        let mut folders: Vec<_> = start_folders(&self.config).collect();
        folders.reverse();
        targets.extend(
            folders
                .into_iter()
                .map(|folder| (folder.x, START_FOLDER_Y, START_FOLDER_WIDTH, 30.)),
        );
        targets.push((START_SETTINGS_X, START_FOLDER_Y, START_FOLDER_WIDTH, 30.));
        targets.push((START_PROFILE_X, 20., START_PROFILE_WIDTH, 50.));
        if panel.profile_open {
            targets.push((START_ACCOUNT_MENU_X + 16.,START_ACCOUNT_ACTION_Y,START_ACCOUNT_MENU_W - 32.,45.));
        }
        targets
    }

    fn focus_panel_search(&mut self, focused: bool) {
        self.panel.search_focus = focused;
        self.panel.caret_visible = focused;
        self.panel.caret_since = self.started.elapsed().as_millis() as u64;
        if focused {
            self.panel.key_focus = None;
        }
    }

    pub unsafe fn pulse_panel_caret(&mut self) {
        if self.panel.search_focus
            && matches!(self.panel.open, Some((_, Kind::Start | Kind::WeatherCity)))
        {
            let now = self.started.elapsed().as_millis() as u64;
            let period = GetCaretBlinkTime();
            let focused = GetFocus() == self.panel.hwnd;
            let visible = focused
                && (period == 0
                    || period == u32::MAX
                    || (now.saturating_sub(self.panel.caret_since) / period as u64) % 2 == 0);
            if self.panel.caret_visible != visible || self.panel.search_has_focus != focused {
                self.panel.search_has_focus = focused;
                self.panel.caret_visible = visible;
                self.draw_panel();
            }
        }
    }

    fn reset_search_query(&mut self) {
        self.panel.query.clear();
        self.panel.query_edit = search_edit::Edit::default();
        self.panel.offset = 0;
    }

    pub unsafe fn start_back(&mut self) -> bool {
        match self.panel.open {
            Some((_, Kind::Start | Kind::WeatherCity)) if !self.panel.query.is_empty() => {
                self.reset_search_query();
                self.weather.reset_search();
            }
            Some((_, Kind::Start)) if self.panel.start_folder.is_some() => {
                self.panel.start_folder = None;
                self.panel.pin_offset = 0;
            }
            _ => return false,
        }
        self.focus_panel_search(true);
        self.draw_panel();
        true
    }

    fn search_limit(&self) -> Option<usize> {
        match self.panel.open {
            Some((_, Kind::Start)) if self.panel.start_drag.is_none() => Some(48),
            Some((_, Kind::WeatherCity)) => Some(64),
            _ => None,
        }
    }

    unsafe fn refresh_search_edit(&mut self, changed: bool) {
        if changed {
            self.panel.offset = 0;
            if matches!(self.panel.open, Some((_, Kind::WeatherCity))) {
                self.weather.reset_search();
            }
        }
        self.focus_panel_search(true);
        self.draw_panel();
    }

    pub unsafe fn search_edit_key(&mut self, key: u16) -> bool {
        let Some(limit) = self.search_limit().filter(|_| self.panel.search_focus) else {
            return false;
        };
        let panel = &mut self.panel;
        let Some(changed) = panel
            .query_edit
            .key(&mut panel.query, panel.hwnd, key, limit)
        else {
            return false;
        };
        self.refresh_search_edit(changed);
        true
    }

    pub unsafe fn start_group_rename_key(&mut self, key: u16) -> bool {
        let Some(rename) = &mut self.panel.start_group_rename else {
            return false;
        };
        match key {
            VK_ESCAPE => self.finish_start_group_rename(false),
            VK_RETURN => self.finish_start_group_rename(true),
            _ => {
                if rename
                    .edit
                    .key(
                        &mut rename.name,
                        self.panel.hwnd,
                        key,
                        StartGroupRename::LIMIT,
                    )
                    .is_some()
                {
                    self.focus_panel_search(true);
                    self.draw_panel();
                }
            }
        }
        true
    }

    unsafe fn finish_start_group_rename(&mut self, save: bool) {
        if save {
            let Some(rename) = &self.panel.start_group_rename else {
                return;
            };
            let mut config = self.config.clone();
            match rename.apply(&mut config.start_groups) {
                Some(true) => {
                    if !self.save_start_pins(config) {
                        return;
                    }
                }
                Some(false) => {}
                None => return,
            }
        }
        self.panel.start_group_rename = None;
        self.panel.start_hover = None;
        self.focus_panel_search(true);
        self.draw_panel();
    }

    unsafe fn focus_search_at(&mut self, x: f32, origin: f32, width: f32) {
        let start_search = matches!(self.panel.open, Some((_, Kind::Start)));
        if let Some(frame) = self.panel.frame.borrow().as_ref() {
            self.panel
                .query_edit
                .click_styled(
                    &frame.canvas,
                    &self.panel.query,
                    origin,
                    width,
                    x,
                    if start_search { START_SEARCH_FONT_SIZE } else { 14. },
                    start_search,
                );
        }
        self.focus_panel_search(true);
        SetFocus(self.panel.hwnd);
        self.draw_panel();
    }

    pub unsafe fn panel_text_cursor(&self) -> bool {
        let mut point = POINT::default();
        if GetCursorPos(&mut point) == 0 || ScreenToClient(self.panel.hwnd, &mut point) == 0 {
            return false;
        }
        let (x, y) = (
            point.x as f32 / self.panel.scale,
            point.y as f32 / self.panel.scale,
        );
        let is_text = match self.panel.open {
            Some((_, Kind::Start)) if self.panel.start_group_rename.is_some() => {
                StartGroupRename::field_hit(x, y)
            }
            Some((_, Kind::Start)) => {
                (START_MARGIN..START_PROFILE_X - 43.).contains(&x) && (23. ..67.).contains(&y)
            }
            Some((_, Kind::WeatherCity)) => (18. ..270.).contains(&x) && (43. ..79.).contains(&y),
            _ => false,
        };
        if is_text {
            SetCursor(LoadCursorW(null_mut(), IDC_IBEAM));
        }
        is_text
    }

    pub unsafe fn start_key(&mut self, key: u16) -> bool {
        if !matches!(self.panel.open, Some((_, Kind::Start))) || self.panel.start_drag.is_some() {
            return false;
        }
        if key == VK_ESCAPE && self.panel.profile_open {
            self.panel.profile_open = false;
            self.panel.key_focus = None;
            self.focus_panel_search(true);
            self.draw_panel();
            return true;
        }
        if key == b'F' as u16 && GetKeyState(VK_CONTROL as i32) < 0 {
            self.focus_panel_search(true);
            self.draw_panel();
            return true;
        }
        if matches!(key, VK_PRIOR | VK_NEXT) && self.panel.query.is_empty() {
            self.panel.key_focus = None;
            self.start_page(key == VK_NEXT);
            self.draw_panel();
            return true;
        }
        if !matches!(
            key,
            VK_TAB | VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT | VK_RETURN
        ) {
            return false;
        }
        let targets = self.start_key_targets();
        let index = self
            .panel
            .key_focus
            .filter(|&index| index < targets.len())
            .unwrap_or(0);
        if key == VK_RETURN {
            if index == 0 {
                if !self.panel.query.trim().is_empty() {
                    self.panel_click(START_MARGIN + 10., START_SEARCH_TOP + 9.);
                }
                return true;
            }
            let (x, y, w, h) = targets[index];
            self.panel.key_focus = None;
            self.press_control(
                self.panel.hwnd,
                ((x + w / 2.) * self.panel.scale) as i32,
                ((y + h / 2.) * self.panel.scale) as i32,
            );
            if self.panel.query.is_empty() {
                if let Some(tile) = self.start_tile_index(x + w / 2., y + h / 2.) {
                    self.activate_start_tile(tile);
                    return true;
                }
            }
            self.panel_click(x + w / 2., y + h / 2.);
            return true;
        }
        if index == 0 && matches!(key, VK_LEFT | VK_RIGHT) {
            return false;
        }
        if !self.panel.query.is_empty() {
            let results = self.panel.search_results().len();
            let offset = self.panel.offset;
            if key == VK_DOWN && index == ROWS && offset + ROWS < results {
                self.panel.offset += 1;
                self.draw_panel();
                return true;
            }
            if key == VK_UP && index == 1 && offset > 0 {
                self.panel.offset -= 1;
                self.draw_panel();
                return true;
            }
        }
        let next = if key == VK_TAB {
            if GetKeyState(VK_SHIFT as i32) < 0 {
                (index + targets.len() - 1) % targets.len()
            } else {
                (index + 1) % targets.len()
            }
        } else if index == 0 && key == VK_DOWN {
            1.min(targets.len() - 1)
        } else {
            let center = |(x, y, w, h): (f32, f32, f32, f32)| (x + w / 2., y + h / 2.);
            let (x, y) = center(targets[index]);
            targets
                .iter()
                .copied()
                .enumerate()
                .filter_map(|(i, rect)| {
                    let (tx, ty) = center(rect);
                    let (dx, dy) = (tx - x, ty - y);
                    let (along, across) = match key {
                        VK_LEFT => (-dx, dy),
                        VK_RIGHT => (dx, dy),
                        VK_UP => (-dy, dx),
                        _ => (dy, dx),
                    };
                    (along > 1.).then_some((i, along + across.abs() * 3.))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map_or(index, |(i, _)| i)
        };
        self.focus_panel_search(next == 0);
        self.panel.key_focus = (next != 0).then_some(next);
        self.draw_panel();
        true
    }

    pub unsafe fn panel_char(&mut self, key: usize) {
        if let Some(rename) = &mut self.panel.start_group_rename {
            let changed = match key {
                8 => rename.edit.delete(&mut rename.name, true),
                0x20..=0xffff => {
                    rename
                        .edit
                        .character(&mut rename.name, key as u16, StartGroupRename::LIMIT)
                }
                _ => false,
            };
            if changed {
                self.focus_panel_search(true);
                self.draw_panel();
            }
            return;
        }
        let Some(limit) = self.search_limit() else {
            return;
        };
        let panel = &mut self.panel;
        let edited = match key {
            13 => {
                if matches!(panel.open, Some((_, Kind::WeatherCity))) {
                    self.weather.search(&panel.query);
                    self.draw_panel();
                }
                return;
            }
            8 => panel.query_edit.delete(&mut panel.query, true),
            32 if panel.query.is_empty() && limit == 48 => return,
            0x20..=0xffff => panel
                .query_edit
                .character(&mut panel.query, key as u16, limit),
            _ => return,
        };
        if edited {
            self.refresh_search_edit(true);
        }
    }

    pub unsafe fn panel_click(&mut self, x: f32, y: f32) {
        let Some((monitor, kind)) = self.panel.open else {
            return;
        };
        if kind == Kind::PipNotice {
            match pip::Notice::button(x, y) {
                Some(true) => self.install_pip_extension(),
                Some(false) => self.close_panel(),
                None => {}
            }
            return;
        }
        if kind == Kind::Power {
            self.panel.power_menu.press(x, y);
            return;
        }
        if let Some(rename) = &mut self.panel.start_group_rename {
            if StartGroupRename::field_hit(x, y) {
                if let Some(frame) = self.panel.frame.borrow().as_ref() {
                    rename.edit.click(
                        &frame.canvas,
                        &rename.name,
                        StartGroupRename::TEXT_X,
                        StartGroupRename::TEXT_WIDTH,
                        x,
                    );
                }
                self.focus_panel_search(true);
                SetFocus(self.panel.hwnd);
                self.draw_panel();
            } else if let Some(button) = StartGroupRename::button_at(x, y) {
                self.finish_start_group_rename(button == StartHover::RenameSave);
            }
            return;
        }
        if kind == Kind::WeatherCity {
            if (18. ..270.).contains(&x) && (43. ..79.).contains(&y) {
                self.focus_search_at(x, 30., 227.);
            } else if (279. ..348.).contains(&x) && (43. ..79.).contains(&y) {
                self.weather.search(&self.panel.query);
                self.draw_panel();
            } else if let Some(city) = self.weather.city_at(x, y) {
                self.config.weather_city = Some(city);
                self.weather.reset_forecast();
                self.config.save();
                self.close_panel();
                if self.settings_open {
                    self.draw_settings();
                }
                self.tick(true);
            }
            return;
        }
        if kind == Kind::Mixer {
            if self.panel.mixer.press(x, y, self.panel.hwnd) {
                self.draw_panel();
            }
            return;
        }
        if kind == Kind::Tray {
            if let Some(index) = self.tray_grid(monitor).hit(x, y) {
                self.panel.tray_drag = Some(TrayDrag {
                    index,
                    x,
                    y,
                    moved: false,
                });
                SetCapture(self.panel.hwnd);
                self.draw_panel();
            }
            return;
        }
        if self.panel.profile_open {
            if self.start_hover_at(x,y) == Some(StartHover::ProfileSettings) {
                self.close_panel();
                self.launch("ms-settings:yourinfo");
                return;
            }
            self.panel.profile_open = false;
            if self.start_hover_at(x,y) == Some(StartHover::SearchBox) {
                self.focus_search_at(x,73.,START_SEARCH_TEXT_WIDTH);
                return;
            }
            self.focus_panel_search(true);
            self.draw_panel();
            return;
        }
        if self.start_hover_at(x, y) == Some(StartHover::Profile) {
            self.panel.profile_open = true;
            self.focus_panel_search(false);
            self.draw_panel();
            return;
        }
        if self.start_hover_at(x, y) == Some(StartHover::SearchBox) {
            if x >= START_PROFILE_X - 43. {
                self.reset_search_query();
            }
            self.focus_search_at(x, 73., START_SEARCH_TEXT_WIDTH);
            return;
        }
        if (START_FOOTER_Y..START_HEIGHT).contains(&y) {
            let action = self.start_hover_at(x, y);
            if action == Some(StartHover::WindowsSettings) {
                self.close_panel();
                self.launch("ms-settings:");
            } else if (START_MARGIN..START_MARGIN + 229.).contains(&x) {
                self.show_windows_taskbar();
            } else if (START_FOLDER_Y..START_FOLDER_Y + 30.).contains(&y) {
                if let Some(folder) = start_folders(&self.config)
                    .find(|folder| (folder.x..folder.x + START_FOLDER_WIDTH).contains(&x))
                {
                    self.open_start_folder(folder);
                }
            }
            return;
        }
        if self.panel.query.is_empty() && (74. ..106.).contains(&y) {
            if (START_MARGIN..START_MARGIN + 44.).contains(&x)
                && self.panel.start_folder.take().is_some()
            {
                self.panel.pin_offset = 0;
                self.draw_panel();
                return;
            }
            if (START_WIDTH - 137. ..START_WIDTH - 103.).contains(&x) {
                self.start_page(false);
            }
            if (START_WIDTH - 58. ..START_WIDTH - START_MARGIN).contains(&x) {
                self.start_page(true);
            }
            return;
        }
        match self.start_command_at(x, y) {
            Some(StartCommand::Bundled(app)) => {
                self.close_panel();
                if let Err(error) = app.launch() {
                    MessageBoxW(
                        null_mut(),
                        wide(&format!("{} açılamadı.\n{error}", app.name())).as_ptr(),
                        wide("Umay Dock").as_ptr(),
                        MB_OK | MB_ICONINFORMATION,
                    );
                }
            }
            Some(StartCommand::Shell(id)) => self.launch_start_target(id),
            Some(StartCommand::Windows(item)) => {
                if let Some(target) = item.command() {
                    self.close_panel();
                    self.launch(&target);
                } else {
                    MessageBoxW(
                        self.panel.hwnd,
                        wide("Bu Windows aracı bulunamadı.").as_ptr(),
                        wide("Umay Dock").as_ptr(),
                        MB_OK | MB_ICONINFORMATION,
                    );
                }
            }
            Some(StartCommand::Files) => {
                let target = start_search::files_target(self.panel.query.trim());
                self.close_panel();
                self.launch(&target);
            }
            None => {}
        }
    }

    unsafe fn start_page(&mut self, forward: bool) {
        if self.panel.start_drag.is_some() {
            return;
        }
        let count = self.start_grid().1.len();
        let last = count.saturating_sub(1) / START_PAGE * START_PAGE;
        let next = if forward {
            (self.panel.pin_offset + START_PAGE).min(last)
        } else {
            self.panel.pin_offset.saturating_sub(START_PAGE)
        };
        if self.panel.pin_offset != next {
            self.panel.pin_offset = next;
            self.draw_panel();
        }
    }

    fn start_tile_index(&self, x: f32, y: f32) -> Option<usize> {
        if !(START_MARGIN..START_WIDTH - START_MARGIN).contains(&x)
            || !(START_GRID_TOP..START_GRID_END).contains(&y)
        {
            return None;
        }
        let row = ((y - START_GRID_TOP) / START_TILE_HEIGHT) as usize;
        let column_offset = x - START_MARGIN;
        if !(7. ..START_TILE_WIDTH - 7.).contains(&(column_offset % START_TILE_WIDTH))
            || (y - START_GRID_TOP) % START_TILE_HEIGHT >= 83.
        {
            return None;
        }
        let column = (column_offset / START_TILE_WIDTH) as usize;
        Some(self.panel.pin_offset + row * START_COLUMNS + column)
    }

    fn start_hover_at(&self, x: f32, y: f32) -> Option<StartHover> {
        if self.panel.start_group_rename.is_some() {
            return StartGroupRename::button_at(x, y);
        }
        if self.panel.profile_open
            && (START_ACCOUNT_MENU_X + 12. .. START_ACCOUNT_MENU_X + START_ACCOUNT_MENU_W - 12.).contains(&x)
            && (START_ACCOUNT_ACTION_Y .. START_ACCOUNT_ACTION_Y + 45.).contains(&y)
        {
            return Some(StartHover::ProfileSettings);
        }
        if !(START_MARGIN..START_WIDTH - START_MARGIN).contains(&x) {
            return None;
        }
        if (20. ..70.).contains(&y) {
            return if x >= START_PROFILE_X {
                Some(StartHover::Profile)
            } else if x < START_MARGIN + START_SEARCH_WIDTH {
                Some(StartHover::SearchBox)
            } else {
                None
            };
        }
        if (START_FOLDER_Y..START_FOLDER_Y + 30.).contains(&y) {
            if x < START_MARGIN + 229. {
                return Some(StartHover::Footer);
            }
            if (START_SETTINGS_X..START_SETTINGS_X + START_FOLDER_WIDTH).contains(&x) {
                return Some(StartHover::WindowsSettings);
            }
            return start_folders(&self.config)
                .position(|folder| (folder.x..folder.x + START_FOLDER_WIDTH).contains(&x))
                .map(StartHover::Folder);
        }
        if !self.panel.query.is_empty() {
            let offset = y - START_SEARCH_TOP;
            return ((0. ..ROWS as f32 * ROW_HEIGHT).contains(&offset)
                && offset % ROW_HEIGHT < 41.)
                .then(|| StartHover::Search((offset / ROW_HEIGHT) as usize));
        }
        if let Some(tile) = self.start_tile_index(x, y) {
            return Some(StartHover::Grid(tile));
        }
        if !self.config.start_frequent {
            return None;
        }
        let offset = y - START_RECENT_TOP;
        let column = usize::from(x >= START_WIDTH / 2.);
        let left = START_MARGIN + column as f32 * (START_RECENT_WIDTH + 18.);
        ((0. ..3. * START_RECENT_STEP).contains(&offset)
            && offset % START_RECENT_STEP < 41.
            && (left..left + START_RECENT_WIDTH).contains(&x))
        .then(|| StartHover::Recent((offset / START_RECENT_STEP) as usize * 2 + column))
    }

    fn start_ungroup_target(x: f32, y: f32) -> bool {
        ((START_MARGIN..START_WIDTH - START_MARGIN).contains(&x)
            && (START_UNGROUP_TOP..START_UNGROUP_BOTTOM).contains(&y))
            || ((START_MARGIN..START_MARGIN + 44.).contains(&x) && (74. ..106.).contains(&y))
    }

    fn start_tiles(&self) -> Vec<StartTile<'_>> {
        let mut tiles = Vec::new();
        let mut entries: Vec<_> = self.start_pinned_entries().collect();
        // Unknown/new Windows pins retain their discovery order after
        // previously ordered pins, without modifying the Windows Start menu.
        entries.sort_by_key(|entry| {
            entry.pin.as_ref().and_then(|(key, _)|
                self.config.start_pin_order.iter().position(|saved| saved == key)
            ).unwrap_or(usize::MAX)
        });
        for entry in entries {
            let group = entry.pin.as_ref().and_then(|(key, native)| {
                if let Some(local) = self
                    .config
                    .start_groups
                    .iter()
                    .find(|group| group.members.contains(key))
                {
                    return Some((
                        FolderKey::Umay(local.members.first()?.clone()),
                        local.name.as_str(),
                    ));
                }
                native.as_ref().and_then(|folder| {
                    (!self.config.start_ungrouped.contains(key))
                        .then(|| (FolderKey::Windows(folder.id.clone()), folder.name.as_str()))
                })
            });
            if let Some((key, name)) = group {
                if let Some(StartTile::Folder { members, .. }) = tiles.iter_mut().find(|tile|
                    matches!(tile, StartTile::Folder { key: existing, .. } if *existing == key)
                ) {
                    members.push(entry);
                } else {
                    tiles.push(StartTile::Folder { key, name, members: vec![entry] });
                }
            } else {
                tiles.push(StartTile::App(entry));
            }
        }
        tiles
    }

    fn start_pinned_entries(&self) -> impl Iterator<Item = &Entry> {
        self.panel
            .pins
            .iter()
            .flatten()
            .chain(self.panel.local_pins.iter().flatten())
            .filter(|entry| {
                entry
                    .pin
                    .as_ref()
                    .is_some_and(|(key, _)| !self.config.start_hidden_pins.contains(key))
            })
    }

    pub unsafe fn receive_start_pins(&mut self, items: Vec<drop_target::DropItem>) {
        if !matches!(self.panel.open, Some((_, Kind::Start)))
            || self.panel.start_group_rename.is_some()
        {
            return;
        }
        let mut config = self.config.clone();
        let mut added = Vec::new();
        let mut resolved = false;
        for item in items {
            let path = match item {
                drop_target::DropItem::File(path)
                    if apps::supported(&path) && std::path::Path::new(&path).is_file() =>
                {
                    apps::persist_shortcut(&path)
                }
                drop_target::DropItem::Shell(item) => drop_target::persist_shell(&item),
                drop_target::DropItem::File(_) => None,
            };
            if let Some(path) = path {
                if let Some(mut entry) = entry_from_target(&path) {
                    resolved = true;
                    let key = path.to_lowercase();
                    let identity = apps::identity(&path);
                    if self.start_pinned_entries().any(|entry| {
                        entry.pin.as_ref().is_some_and(|(existing, _)| {
                            existing == &key || apps::identity(existing) == identity
                        })
                    }) || added.iter().any(|entry: &StartEntry| {
                        entry.pin.as_ref().is_some_and(|(existing, _)| {
                            existing == &key || apps::identity(existing) == identity
                        })
                    }) {
                        continue;
                    }
                    entry.pin = Some((key.clone(), None));
                    config.start_hidden_pins.retain(|hidden| hidden != &key);
                    config.start_local_pins.push(path);
                    added.push(entry);
                }
            }
        }
        if !added.is_empty() {
            if !self.save_start_pins(config) {
                return;
            }
            self.panel
                .local_pins
                .get_or_insert_with(Vec::new)
                .extend(added.into_iter().map(Entry::from));
            self.reset_search_query();
            self.panel.start_folder = None;
            self.panel.pin_offset =
                self.start_grid().1.len().saturating_sub(1) / START_PAGE * START_PAGE;
            self.draw_panel();
        } else if !resolved {
            MessageBoxW(
                self.panel.hwnd,
                wide("Kısayol sabitlenemedi.").as_ptr(),
                wide("Umay Dock").as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    unsafe fn remove_start_pin(&mut self, key: &str) {
        let mut config = self.config.clone();
        config
            .start_local_pins
            .retain(|path| !path.eq_ignore_ascii_case(key));
        if self
            .panel
            .pins
            .iter()
            .flatten()
            .any(|entry| entry.pin.as_ref().is_some_and(|(target, _)| target == key))
        {
            config.start_hidden_pins.push(key.to_owned());
        }
        config.start_ungrouped.retain(|target| target != key);
        config.start_pin_order.retain(|target| target != key);
        config.start_groups.retain_mut(|group| {
            group.members.retain(|target| target != key);
            group.members.len() > 1
        });
        if !self.save_start_pins(config) {
            return;
        }
        if let Some(local) = self.panel.local_pins.as_mut() {
            local.retain(|entry| entry.pin.as_ref().is_none_or(|(target, _)| target != key));
        }
        if self.panel.start_folder.is_some() && self.start_grid().0.is_none() {
            self.panel.start_folder = None;
        }
        let last = self.start_grid().1.len().saturating_sub(1) / START_PAGE * START_PAGE;
        self.panel.pin_offset = self.panel.pin_offset.min(last);
        self.draw_panel();
    }

    unsafe fn save_start_pins(&mut self, config: Config) -> bool {
        if config.save() {
            self.config = config;
            true
        } else {
            MessageBoxW(
                self.panel.hwnd,
                wide("Sabitlenenler kaydedilemedi.").as_ptr(),
                wide("Umay Dock").as_ptr(),
                MB_OK | MB_ICONERROR,
            );
            false
        }
    }

    fn start_grid(&self) -> (Option<&str>, Vec<StartTile<'_>>) {
        let tiles = self.start_tiles();
        if let Some(open) = &self.panel.start_folder {
            for tile in &tiles {
                if let StartTile::Folder { key, name, members } = tile {
                    if key == open {
                        return (
                            Some(name),
                            members.iter().map(|entry| StartTile::App(entry)).collect(),
                        );
                    }
                }
            }
        }
        (None, tiles)
    }

    pub unsafe fn start_press(&mut self, x: f32, y: f32) -> bool {
        if !matches!(self.panel.open, Some((_, Kind::Start)))
            || !self.panel.query.is_empty()
            || self.panel.start_group_rename.is_some()
        {
            return false;
        }
        let Some(index) = self.start_tile_index(x, y) else {
            return false;
        };
        if index >= self.start_grid().1.len() {
            return false;
        }
        self.panel.key_focus = None;
        self.focus_panel_search(false);
        self.panel.start_drag = Some(StartDrag {
            index,
            x,
            y,
            moved: false,
            cursor: (x, y),
        });
        SetCapture(self.panel.hwnd);
        self.draw_panel();
        true
    }

    pub unsafe fn panel_move(&mut self, x: f32, y: f32) {
        let Some((_, kind @ (Kind::Start | Kind::Power))) = self.panel.open else {
            return;
        };
        if let Some(drag) = &mut self.panel.start_drag {
            drag.moved |= (x - drag.x).hypot(y - drag.y) >= 6.;
            if drag.moved && drag.cursor != (x, y) {
                drag.cursor = (x, y);
                self.draw_panel();
            }
            return;
        }
        if !self.panel.tracking_leave {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.panel.hwnd,
                dwHoverTime: 0,
            };
            self.panel.tracking_leave = TrackMouseEvent(&mut track) != 0;
        }
        let changed = if kind == Kind::Power {
            self.panel.power_menu.pointer(x, y)
        } else {
            let hover = self.start_hover_at(x, y);
            std::mem::replace(&mut self.panel.start_hover, hover) != hover
        };
        if changed {
            self.draw_panel();
        }
    }

    pub unsafe fn panel_mouse_leave(&mut self) {
        self.panel.tracking_leave = false;
        let changed = match self.panel.open {
            Some((_, Kind::Power)) => self.panel.power_menu.pointer(-1., -1.),
            Some((_, Kind::Start)) => {
                self.panel.start_hover.take().is_some() && self.panel.start_drag.is_none()
            }
            _ => false,
        };
        if changed {
            self.draw_panel();
        }
    }

    pub unsafe fn cancel_start_drag(&mut self) {
        if self.panel.start_drag.take().is_some() {
            self.draw_panel();
        }
    }

    pub unsafe fn start_release(&mut self, x: f32, y: f32) {
        let Some(drag) = self.panel.start_drag.take() else {
            return;
        };
        if GetCapture() == self.panel.hwnd {
            ReleaseCapture();
        }
        let target = self.start_tile_index(x, y);
        let moved = drag.moved || (x - drag.x).hypot(y - drag.y) >= 6.;
        if !moved && target == Some(drag.index) {
            self.draw_panel();
            self.activate_start_tile(drag.index);
            return;
        }
        if moved {
            if let Some(target) = target.filter(|target| *target != drag.index) {
                if self.panel.start_folder.is_none()
                    && GetKeyState(VK_SHIFT as i32) < 0
                {
                    // Retain explicit folder creation via Shift + drag.
                    self.group_start_tiles(drag.index, target);
                } else {
                    self.reorder_start_tiles(drag.index, target);
                }
            } else if let Some(folder) = self.panel.start_folder.clone() {
                if Self::start_ungroup_target(x, y) {
                    self.ungroup_start_tile(&folder, drag.index);
                }
            }
        }
        self.draw_panel();
    }

    unsafe fn reorder_start_tiles(&mut self, source: usize, target: usize) {
        let (folder, tiles) = self.start_grid();
        if source >= tiles.len() || target >= tiles.len() || source == target {
            return;
        }
        let in_folder = folder.is_some();
        let mut tile_keys: Vec<Vec<String>> = tiles.iter().map(|tile| match tile {
            StartTile::App(entry) => entry.pin.as_ref().map(|(key, _)| vec![key.clone()])
                .unwrap_or_default(),
            StartTile::Folder { members, .. } => members.iter()
                .filter_map(|entry| entry.pin.as_ref().map(|(key, _)| key.clone()))
                .collect(),
        }).collect();
        if !move_pin(&mut tile_keys, source, target) {
            return;
        }
        let new_keys: Vec<String> = tile_keys.into_iter().flatten().collect();
        let mut config = self.config.clone();
        if in_folder {
            // Reorder only the folder's members; unrelated pins must not jump.
            let mut all: Vec<String> = self.start_pinned_entries()
                .filter_map(|entry| entry.pin.as_ref().map(|(key, _)| key.clone()))
                .collect();
            all.sort_by_key(|key| config.start_pin_order.iter()
                .position(|saved| saved == key).unwrap_or(usize::MAX));
            let mut replacement = new_keys.iter();
            for key in &mut all {
                if new_keys.contains(key) {
                    if let Some(next) = replacement.next() { *key = next.clone(); }
                }
            }
            config.start_pin_order = all;
            // Preserve start_groups.members[0]: it is the local folder's
            // identifier, not its display order. Display order is solely
            // derived from start_pin_order, including inside folders.
        } else {
            config.start_pin_order = new_keys;
        }
        if self.save_start_pins(config) {
            // Refresh the hover index to match the newly arranged visual grid.
            self.panel.start_hover = Some(StartHover::Grid(target));
        }
    }

    unsafe fn activate_start_tile(&mut self, index: usize) {
        match self.start_grid().1.get(index) {
            Some(StartTile::Folder { key, .. }) => {
                self.panel.start_folder = Some(key.clone());
                self.panel.pin_offset = 0;
                self.draw_panel();
            }
            Some(StartTile::App(entry)) => {
                if let Action::Launch(target) = &entry.action {
                    self.launch_start_target(target.0);
                }
            }
            None => {}
        }
    }

    fn ungroup_start_tile(&mut self, folder: &FolderKey, index: usize) {
        let (pin, from_windows) = {
            let (_, tiles) = self.start_grid();
            let Some(StartTile::App(entry)) = tiles.get(index) else {
                return;
            };
            let Some((pin, native)) = &entry.pin else {
                return;
            };
            (pin.clone(), native.is_some())
        };
        if let FolderKey::Umay(id) = folder {
            self.config.start_groups.retain_mut(|group| {
                if group.members.first() == Some(id) {
                    group.members.retain(|member| member != &pin);
                }
                !group.members.is_empty()
            });
        }
        if from_windows && !self.config.start_ungrouped.contains(&pin) {
            self.config.start_ungrouped.push(pin);
        }
        self.config.save();
        self.panel.start_folder = None;
        self.panel.pin_offset = 0;
    }

    fn group_start_tiles(&mut self, source: usize, target: usize) {
        let tiles = self.start_tiles();
        let Some(StartTile::App(entry)) = tiles.get(source) else {
            return;
        };
        let Some((source, _)) = &entry.pin else {
            return;
        };
        let (name, mut members, existing) = match tiles.get(target) {
            Some(StartTile::App(entry)) => {
                let Some((target, _)) = &entry.pin else {
                    return;
                };
                ("Yeni grup".to_owned(), vec![target.clone()], None)
            }
            Some(StartTile::Folder { key, name, members }) => {
                let members = members
                    .iter()
                    .filter_map(|entry| entry.pin.as_ref().map(|(key, _)| key.clone()))
                    .collect();
                let existing = match key {
                    FolderKey::Umay(id) => Some(id.clone()),
                    _ => None,
                };
                (name.to_string(), members, existing)
            }
            None => return,
        };
        members.push(source.clone());
        self.config
            .start_groups
            .retain(|group| group.members.first() != existing.as_ref());
        self.config.start_groups.push(StartGroup { name, members });
        self.config.save();
    }

    fn start_command_at(&self, x: f32, y: f32) -> Option<StartCommand> {
        let entry = match self.start_hover_at(x, y)? {
            StartHover::Search(row) => {
                match *self.panel.search_results().get(self.panel.offset + row)? {
                    SearchResult::App(entry) | SearchResult::Control(entry) => Some(entry),
                    SearchResult::Bundled(app) => return Some(StartCommand::Bundled(app)),
                    SearchResult::Windows(item) => return Some(StartCommand::Windows(item)),
                    SearchResult::Files => return Some(StartCommand::Files),
                }
            }
            StartHover::Grid(index) => match self.start_grid().1.get(index)? {
                StartTile::App(entry) => Some(*entry),
                StartTile::Folder { .. } => None,
            },
            StartHover::Recent(index) => self
                .panel
                .frequent_apps(&self.config.start_app_usage)
                .get(index)
                .copied(),
            _ => None,
        }?;
        match &entry.action {
            Action::Launch(target) => Some(StartCommand::Shell(target.0)),
            _ => None,
        }
    }

    fn start_entry_at(&self, x: f32, y: f32) -> Option<&Entry> {
        match self.start_hover_at(x, y)? {
            StartHover::Search(row) => {
                match *self.panel.search_results().get(self.panel.offset + row)? {
                    SearchResult::App(entry) | SearchResult::Control(entry) => Some(entry),
                    _ => None,
                }
            }
            StartHover::Grid(index) => match self.start_grid().1.get(index)? {
                StartTile::App(entry) => Some(*entry),
                StartTile::Folder { .. } => None,
            },
            StartHover::Recent(index) => self
                .panel
                .frequent_apps(&self.config.start_app_usage)
                .get(index)
                .copied(),
            _ => None,
        }
    }

    fn start_file_path(entry: &Entry) -> Option<String> {
        entry
            .file_path
            .as_deref()
            .into_iter()
            .chain(entry.pin.as_ref().map(|(path, _)| path.as_str()))
            .find(|path| {
                let file = std::path::Path::new(path);
                file.is_absolute() && file.is_file()
            })
            .map(str::to_owned)
    }

    fn can_run_as_administrator(path: &str) -> bool {
        std::path::Path::new(path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe") || ext.eq_ignore_ascii_case("lnk"))
    }

    unsafe fn run_start_as_administrator(&mut self, path: &str) {
        if !std::path::Path::new(path).is_file() || !Self::can_run_as_administrator(path) {
            self.tray_shortcut_error("Bu uygulama yönetici olarak başlatılamıyor. Kısayol veya EXE dosyası bulunamadı.");
            return;
        }
        self.close_panel();
        let result = ShellExecuteW(
            self.controller,
            wide("runas").as_ptr(),
            wide(path).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
        if result as isize <= 32 && std::io::Error::last_os_error().raw_os_error() != Some(1223) {
            self.tray_shortcut_error("Yönetici olarak başlatılamadı. Windows işlemi reddetmiş olabilir.");
        }
    }

    unsafe fn reveal_start_file(&mut self, path: &str) {
        let file = std::path::Path::new(path);
        if !file.is_absolute() || !file.is_file() {
            self.tray_shortcut_error("Uygulamanın dosya konumu artık bulunamıyor.");
            return;
        }
        self.close_panel();
        let parameters = format!("/select,\"{path}\"");
        if ShellExecuteW(
            self.controller,
            wide("open").as_ptr(),
            wide("explorer.exe").as_ptr(),
            wide(&parameters).as_ptr(),
            null(),
            SW_SHOWNORMAL,
        ) as isize <= 32
        {
            self.tray_shortcut_error("Dosya Gezgini açılamadı.");
        }
    }

    unsafe fn open_start_folder(&mut self, folder: StartFolder) {
        let id = shell::SHGetKnownFolderItem::<shell::IShellItem>(
            &folder.id,
            shell::KF_FLAG_DEFAULT,
            None,
        )
        .and_then(|item| shell::SHGetIDListFromObject(&item));
        if let Ok(id) = id {
            let target = StartTarget(id as usize);
            self.launch_start_target(target.0);
        } else {
            MessageBoxW(
                self.panel.hwnd,
                wide("Klasör açılamadı.").as_ptr(),
                wide("Umay Dock").as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    unsafe fn launch_start_target(&mut self, id: usize) {
        self.close_panel();
        let mut launch: SHELLEXECUTEINFOW = zeroed();
        launch.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        launch.fMask = SEE_MASK_IDLIST | SEE_MASK_FLAG_NO_UI;
        launch.lpIDList = id as _;
        launch.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut launch) == 0 {
            MessageBoxW(
                null_mut(),
                wide("Uygulama açılamadı.").as_ptr(),
                wide("Umay Dock").as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    unsafe fn show_windows_taskbar(&mut self) {
        self.close_panel();
        let now = self.started.elapsed().as_millis() as u64;
        self.reveal_native_tray(now);
        if self.panel.tray_visible_until.is_some() {
            self.panel.tray_visible_until = Some(now + 60_000);
        }
    }

    pub unsafe fn start_right_click(&mut self, x: f32, y: f32) {
        if !matches!(self.panel.open, Some((_, Kind::Start)))
            || self.panel.start_drag.is_some()
            || self.panel.start_group_rename.is_some()
        {
            return;
        }
        self.close_start_context(false);
        if self.panel.query.is_empty() && self.panel.start_folder.is_none() {
            if let Some(index) = self.start_tile_index(x, y) {
                if let Some(StartTile::Folder {
                    key: FolderKey::Umay(key),
                    ..
                }) = self.start_tiles().get(index)
                {
                    let key = key.clone();
                    self.open_start_context(
                        x,
                        y,
                        vec![
                            start_context::Action::Rename(key.clone()),
                            start_context::Action::Ungroup(key),
                        ],
                    );
                    return;
                }
            }
        }
        let hovered = self.start_hover_at(x, y);
        let Some(entry) = self.start_entry_at(x, y) else {
            return;
        };
        let path = Self::start_file_path(entry);
        let admin_path = path.as_ref().filter(|path| Self::can_run_as_administrator(path)).cloned();
        let remove = matches!(hovered, Some(StartHover::Grid(_)))
            .then(|| entry.pin.as_ref().map(|(key, _)| key.clone()))
            .flatten();
        let action = if let Some(key) = remove {
            start_context::Action::Remove(key)
        } else {
            let Action::Launch(target) = &entry.action else { return };
            let Ok(item) = shell::SHCreateItemFromIDList::<shell::IShellItem>(target.0 as _)
            else { return };
            start_context::Action::Add(item)
        };
        self.open_start_context(x, y, vec![
            start_context::Action::RunAsAdministrator(admin_path),
            start_context::Action::OpenFileLocation(path),
            action,
            start_context::Action::ShowTaskbar,
        ]);
    }

    unsafe fn open_start_context(&mut self, x: f32, y: f32, actions: Vec<start_context::Action>) {
        let scale = self.panel.scale;
        let mut anchor = POINT {
            x: (x * scale).round() as i32,
            y: (y * scale).round() as i32,
        };
        if ClientToScreen(self.panel.hwnd, &mut anchor) != 0 {
            self.open_context_at(anchor, scale, false, actions);
        }
    }

    pub unsafe fn dock_right_click(&mut self, monitor: usize, x: f32, y: f32) {
        let Some(index) = self.dock_icon_at(monitor, x, y) else {
            return;
        };
        let Some(pin) = self.pins.get(index) else {
            return;
        };
        let pin_action = if pin.transient {
            start_context::Action::AddDockPin {
                target: pin.target.clone(),
                app_id: pin.app_id.clone(),
            }
        } else {
            start_context::Action::RemoveDockPin(pin.target.clone())
        };
        let windows = pin
            .running
            .iter()
            .filter_map(|&hwnd| {
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, &mut pid);
                (pid != 0 && pid != GetCurrentProcessId()).then_some((hwnd as usize, pid))
            })
            .collect();
        let surface = &self.surfaces[monitor];
        let dock = surface.dock;
        let scale = surface.monitor.scale;
        let mut rect = RECT::default();
        if GetWindowRect(dock, &mut rect) == 0 {
            return;
        }
        let anchor = POINT {
            x: rect.left + x.round() as i32,
            y: rect.top - (5. * scale).ceil() as i32,
        };
        self.close_panel();
        self.preview.hide();
        self.open_context_at(
            anchor,
            scale,
            true,
            vec![pin_action, start_context::Action::CloseDockWindows(windows)],
        );
        if self.panel.start_context.is_some() {
            self.panel.context_dock = dock;
        }
    }

    pub fn dock_context_open(&self, dock: HWND) -> bool {
        !dock.is_null() && self.panel.context_dock == dock
    }

    unsafe fn pin_running_dock_app(&mut self, target: String, app_id: Option<&str>) {
        let shell_path = app_id
            .and_then(|id| parse_item(&format!("shell:AppsFolder\\{id}")))
            .and_then(|item| drop_target::persist_shell(&item));
        let exact_app_required =
            app_id.is_some_and(|id| id.contains('!') || id.to_ascii_lowercase().contains("_crx_"));
        let path = shell_path.or_else(|| {
            (!exact_app_required && apps::supported(&target) && PathBuf::from(&target).is_file())
                .then_some(target)
        });
        let Some(path) = path else {
            MessageBoxW(
                self.controller,
                wide("Uygulamanın çalıştırma kısayolu bulunamadı.").as_ptr(),
                wide("Umay Dock").as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
            return;
        };
        self.add_pin(path);
    }

    unsafe fn open_context_at(
        &mut self,
        anchor: POINT,
        scale: f32,
        above: bool,
        actions: Vec<start_context::Action>,
    ) {
        let panel = &mut self.panel;
        if panel.start_context_hwnd.is_null() {
            panel.start_context_hwnd = window("Umay Dock · Sağ tık menüsü", true, true);
            let hwnd = panel.start_context_hwnd;
            if hwnd.is_null() {
                return;
            }
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                ((style & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW) as isize,
            );
        }
        let hwnd = panel.start_context_hwnd;
        let screen = MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..zeroed()
        };
        if GetMonitorInfoW(screen, &mut info) == 0 {
            return;
        }
        panel.start_context = Some(start_context::Menu::new(
            actions,
            anchor,
            info.rcWork,
            scale,
            above,
        ));
        panel.start_context_focus = GetForegroundWindow();
        self.draw_start_context();
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
    }

    unsafe fn draw_start_context(&self) {
        if let Some(menu) = &self.panel.start_context {
            menu.draw(
                self.panel.start_context_hwnd,
                self.config.top_color,
                self.config.accent,
            );
        }
    }

    pub unsafe fn close_start_context(&mut self, restore_focus: bool) {
        if self.panel.start_context.take().is_none() {
            return;
        }
        self.panel.context_dock = null_mut();
        let previous = std::mem::replace(&mut self.panel.start_context_focus, null_mut());
        let target = if matches!(self.panel.open, Some((_, Kind::Start))) {
            self.panel.hwnd
        } else {
            previous
        };
        ShowWindow(self.panel.start_context_hwnd, SW_HIDE);
        if restore_focus && IsWindow(target) != 0 && IsWindowVisible(target) != 0 {
            SetForegroundWindow(target);
            if target == self.panel.hwnd {
                SetFocus(target);
            }
        }
    }

    pub unsafe fn start_context_hover(&mut self, x: f32, y: f32) {
        if let Some(menu) = &mut self.panel.start_context {
            let hovered = menu.hit(x, y);
            if menu.selected != hovered {
                menu.selected = hovered;
                self.draw_start_context();
            }
        }
    }

    pub unsafe fn start_context_click(&mut self, x: f32, y: f32) {
        let index = self
            .panel
            .start_context
            .as_ref()
            .and_then(|menu| menu.hit(x, y));
        if let Some(index) = index {
            self.choose_start_context(index);
        }
    }

    pub unsafe fn start_context_key(&mut self, key: u16) -> bool {
        let Some(menu) = &mut self.panel.start_context else {
            return false;
        };
        match key {
            VK_ESCAPE => self.close_start_context(true),
            VK_UP | VK_DOWN | VK_TAB => {
                menu.move_selection(
                    key == VK_UP || (key == VK_TAB && GetKeyState(VK_SHIFT as i32) < 0),
                );
                self.draw_start_context();
            }
            VK_RETURN | VK_SPACE => {
                if let Some(index) = menu
                    .selected
                    .or_else(|| menu.actions.iter().position(start_context::Action::enabled))
                {
                    self.choose_start_context(index);
                }
            }
            _ => {}
        }
        true
    }

    unsafe fn choose_start_context(&mut self, index: usize) {
        let Some((action, anchor)) = self.panel.start_context.as_mut().and_then(|menu| {
            menu.actions
                .get(index)
                .is_some_and(start_context::Action::enabled)
                .then(|| (menu.actions.remove(index), menu.row_anchor(index)))
        }) else {
            return;
        };
        self.close_start_context(true);
        match action {
            start_context::Action::RunAsAdministrator(Some(path)) => self.run_start_as_administrator(&path),
            start_context::Action::OpenFileLocation(Some(path)) => self.reveal_start_file(&path),
            start_context::Action::RunAsAdministrator(None) | start_context::Action::OpenFileLocation(None) => {},
            start_context::Action::Remove(key) => self.remove_start_pin(&key),
            start_context::Action::Add(item) => {
                self.receive_start_pins(vec![drop_target::DropItem::Shell(item)])
            }
            start_context::Action::Rename(key) => {
                if let Some(group) = self
                    .config
                    .start_groups
                    .iter()
                    .find(|group| group.members.first() == Some(&key))
                {
                    self.panel.start_group_rename =
                        Some(StartGroupRename::new(key, group.name.clone()));
                    self.panel.start_hover = None;
                    self.focus_panel_search(true);
                    self.draw_panel();
                }
            }
            start_context::Action::Ungroup(key) => {
                self.config
                    .start_groups
                    .retain(|group| group.members.first() != Some(&key));
                self.config.save();
                self.draw_panel();
            }
            start_context::Action::ShowTaskbar => self.show_windows_taskbar(),
            start_context::Action::RemoveShortcut(key) => self.unpin_tray_entry(key),
            start_context::Action::ShortcutMore(key) => self.open_tray_shortcut_menu(&key, anchor),
            start_context::Action::AddDockPin { target, app_id } => {
                self.pin_running_dock_app(target, app_id.as_deref());
            }
            start_context::Action::RemoveDockPin(target) => self.remove_dock_pin(&target),
            start_context::Action::CloseDockWindows(windows) => {
                self.preview.hide();
                for (window, expected_pid) in windows {
                    let hwnd = window as HWND;
                    let mut pid = 0;
                    GetWindowThreadProcessId(hwnd, &mut pid);
                    if pid == expected_pid {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                }
            }
        }
    }
}
