use super::*;
use std::{collections::HashMap, path::Path};
use windows::{
    core::{IUnknown_Vtbl, Interface, GUID, HRESULT, PCWSTR},
    Win32::{
        Foundation::PROPERTYKEY,
        Media::Audio::{
            eConsole, eMultimedia, eRender, AudioSessionStateExpired, ERole,
            Endpoints::IAudioEndpointVolume, IAudioSessionControl, IAudioSessionControl2,
            IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume,
            MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
        },
        System::Com::{
            CoCreateInstance, CoTaskMemFree,
            StructuredStorage::{PropVariantClear, PropVariantToStringAlloc},
            CLSCTX_ALL, STGM_READ,
        },
    },
};

pub const WIDTH: f32 = 432.;
pub const PANEL_RADIUS: f32 = 20.;
const PAD: f32 = 24.;
const DEVICE_TOP: f32 = 48.;
const DEVICE_HEIGHT: f32 = 40.;
const MASTER_TRACK_Y: f32 = 114.;
const LIST_TOP: f32 = 160.;
const ROW_HEIGHT: f32 = 47.;
pub const MIN_HEIGHT: f32 = LIST_TOP + ROW_HEIGHT + 10.;
const OUTPUT_LIST_TOP: f32 = 56.;
const DEVICE_ROW: f32 = 47.;
const MUTE_SIZE: f32 = 30.;

// Windows exposes playback defaults for reading through MMDevice. Setting them uses
// the desktop audio policy COM interface also used by AudioDeviceCmdlets.
windows_core::imp::define_interface!(
    IPolicyConfig,
    IPolicyConfig_Vtbl,
    0xf8679f50_850a_41cf_9c72_430f290290c8
);

#[repr(C)]
pub struct IPolicyConfig_Vtbl {
    base: IUnknown_Vtbl,
    preceding_methods: [usize; 10],
    set_default_endpoint:
        unsafe extern "system" fn(*mut std::ffi::c_void, PCWSTR, ERole) -> HRESULT,
    set_endpoint_visibility: usize,
}

#[derive(PartialEq, Eq)]
struct OutputDevice {
    id: String,
    name: String,
}

#[derive(Default)]
struct OutputPicker {
    devices: Vec<OutputDevice>,
    offset: usize,
    focus: Option<usize>,
    failed: bool,
}

enum Control {
    Output(IAudioEndpointVolume),
    Sessions(Vec<ISimpleAudioVolume>),
}

struct Row {
    key: String,
    label: String,
    path: String,
    level: u8,
    muted: bool,
    control: Control,
}

impl Row {
    unsafe fn set_level(&mut self, level: u8) -> bool {
        if self.level == level {
            return false;
        }
        let volume = level as f32 / 100.;
        let mut changed = false;
        match &self.control {
            Control::Output(output) => {
                changed = output.SetMasterVolumeLevelScalar(volume, null()).is_ok()
            }
            Control::Sessions(sessions) => {
                for session in sessions {
                    changed |= session.SetMasterVolume(volume, null()).is_ok();
                }
            }
        }
        if changed {
            self.level = level;
        }
        changed
    }

    unsafe fn mute(&mut self) -> bool {
        let muted = !self.muted;
        let mut changed = false;
        match &self.control {
            Control::Output(output) => changed = output.SetMute(muted, null()).is_ok(),
            Control::Sessions(sessions) => {
                for session in sessions {
                    changed |= session.SetMute(muted, null()).is_ok();
                }
            }
        }
        if changed {
            self.muted = muted;
        }
        changed
    }
}

struct Icon(HICON);

const NOTCH_TRACK_LEFT: f32 = 158.;
const NOTCH_TRACK_RIGHT: f32 = 257.;
const NOTCH_TRACK_Y: f32 = 140.;

fn audio_executable(app: &str) -> Option<String> {
    let app = app.to_ascii_lowercase();
    let browser_id = app.split("._crx_").next().unwrap_or(&app);
    if let Some(browser) = media::browser_executable(browser_id) {
        return Some(browser.to_owned());
    }
    if app == "spotify" || app.starts_with("spotifyab.spotifymusic_") {
        return Some("spotify.exe".into());
    }
    let name = app.rsplit(['\\', '/']).next()?;
    name.ends_with(".exe").then(|| name.to_owned())
}

#[cfg(test)]
#[test]
fn notch_volume_targets_the_media_application() {
    assert_eq!(audio_executable("Chrome").as_deref(), Some("chrome.exe"));
    assert_eq!(
        audio_executable("MSEdge._crx_app").as_deref(),
        Some("msedge.exe")
    );
    assert_eq!(
        audio_executable("SpotifyAB.SpotifyMusic_package!Spotify").as_deref(),
        Some("spotify.exe")
    );
    assert_eq!(audio_executable("KICK"), None);
    assert_eq!(audio_executable(""), None);
}

#[derive(Default)]
pub struct NotchVolume {
    app: String,
    row: Option<Row>,
    next_refresh: u64,
    drag: HWND,
}

impl NotchVolume {
    pub fn dragging(&self, window: HWND) -> bool {
        !window.is_null() && self.drag == window
    }

    pub unsafe fn sync(&mut self, app: &str, now: u64) -> bool {
        let mut removed = false;
        if self.app != app {
            self.end_drag(self.drag);
            self.app = app.to_owned();
            removed = self.row.take().is_some();
            self.next_refresh = 0;
        }
        if app.is_empty() || !self.drag.is_null() || now < self.next_refresh {
            return removed;
        }
        self.next_refresh = now + 850;
        let next = audio_executable(app).and_then(|exe| read_notch_app(&exe));
        let changed = match (&self.row, &next) {
            (Some(a), Some(b)) => a.key != b.key || a.level != b.level || a.muted != b.muted,
            (None, None) => false,
            _ => true,
        };
        self.row = next;
        changed || removed
    }

    unsafe fn set(&mut self, x: f32) -> bool {
        let volume = (x - NOTCH_TRACK_LEFT) / (NOTCH_TRACK_RIGHT - NOTCH_TRACK_LEFT);
        self.row
            .as_mut()
            .is_some_and(|row| row.set_level(percent(volume)))
    }

    unsafe fn press(&mut self, x: f32, y: f32, window: HWND) -> bool {
        if !(130. ..151.).contains(&y) || self.row.is_none() {
            return false;
        }
        if (130. ..154.).contains(&x) {
            if let Some(row) = self.row.as_mut() {
                row.mute();
            }
            return true;
        }
        if (154. ..263.).contains(&x) {
            self.drag = window;
            SetCapture(window);
            self.set(x);
            return true;
        }
        false
    }

    pub unsafe fn end_drag(&mut self, window: HWND) {
        if self.dragging(window) {
            self.drag = null_mut();
            self.next_refresh = 0;
            if GetCapture() == window {
                ReleaseCapture();
            }
        }
    }

    pub unsafe fn draw(&self, canvas: &Canvas, fg: u32, subdued: u32, accent: u32) {
        let Some(row) = &self.row else {
            return;
        };
        canvas.text_line(
            &format!("{} sesi", row.label),
            133.,
            116.,
            160.,
            11.,
            subdued,
            false,
        );
        canvas.glyph(
            if row.muted { "\u{E74F}" } else { "\u{E767}" },
            133.,
            132.,
            15.,
            fg,
        );
        let span = NOTCH_TRACK_RIGHT - NOTCH_TRACK_LEFT;
        let level = span * row.level as f32 / 100.;
        let y = NOTCH_TRACK_Y;
        let fill = if row.muted {
            theme::alpha(fg, 115)
        } else {
            accent
        };
        canvas.rect(NOTCH_TRACK_LEFT, y - 2., span, 4., 2., theme::alpha(fg, 52));
        if level > 0. {
            canvas.rect(NOTCH_TRACK_LEFT, y - 2., level, 4., 2., fill);
        }
        canvas.circle(NOTCH_TRACK_LEFT + level - 4., y - 4., 8., fill);
        canvas.text(&format!("{}%", row.level), 266., 132., 47., 11., fg, false);
    }

    pub fn report(&self) -> serde_json::Value {
        self.row.as_ref().map_or(serde_json::Value::Null, |row| {
            serde_json::json!({
                "app": row.label, "level": row.level, "muted": row.muted
            })
        })
    }
}

impl App {
    fn notch_volume_coords(&self, index: usize, x: f32, y: f32) -> (f32, f32) {
        let monitor = &self.surfaces[index].monitor;
        let width = (monitor.rect.right - monitor.rect.left) as f32 / monitor.scale;
        monitor.notch_layout(&self.config, NotchView::Music).point(
            width,
            self.config.bar_height,
            x,
            y,
        )
    }

    pub unsafe fn notch_volume_press(&mut self, index: usize, x: f32, y: f32) -> bool {
        if !self.surfaces[index].expanded
            || self.surfaces[index].notch_view != NotchView::Music
            || !self.prefs(index).notch
            || y < self.config.bar_height
        {
            return false;
        }
        let (x, y) = self.notch_volume_coords(index, x, y);
        if self.notch_volume.press(x, y, self.surfaces[index].top) {
            self.redraw_notch_volume();
            return true;
        }
        false
    }

    pub unsafe fn notch_volume_move(&mut self, window: HWND, x: f32) {
        if !self.notch_volume.dragging(window) {
            return;
        }
        if let Some(index) = self
            .surfaces
            .iter()
            .position(|surface| surface.top == window && surface.expanded)
        {
            let (x, _) =
                self.notch_volume_coords(index, x / self.surfaces[index].monitor.scale, 0.);
            if self.notch_volume.set(x) {
                self.redraw_notch_volume();
            }
        }
    }

    pub unsafe fn poll_notch_volume(&mut self, now: u64) {
        let visible = self.surfaces.iter().enumerate().any(|(i, surface)| {
            surface.top_open
                && surface.expanded
                && surface.notch_view == NotchView::Music
                && self.prefs(i).notch
        });
        let app = if visible {
            self.media.audio_app.as_str()
        } else {
            ""
        };
        if self.notch_volume.sync(app, now) {
            self.redraw_notch_volume();
        }
    }

    unsafe fn redraw_notch_volume(&self) {
        for (index, surface) in self.surfaces.iter().enumerate() {
            if surface.top_open && surface.expanded {
                self.draw_top(index);
            }
        }
    }
}
impl Drop for Icon {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DestroyIcon(self.0);
            }
        }
    }
}

fn percent(value: f32) -> u8 {
    (value.clamp(0., 1.) * 100.).round() as u8
}

fn label_for_path(path: &str) -> String {
    let Some(stem) = Path::new(path).file_stem().and_then(|stem| stem.to_str()) else {
        return "Uygulama".to_owned();
    };
    let mut chars = stem.chars();
    chars
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .chain(chars)
        .collect()
}

unsafe fn device_label(device: &IMMDevice) -> Option<String> {
    const FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 14,
    };
    let store = device.OpenPropertyStore(STGM_READ).ok()?;
    let mut value = store.GetValue(&FRIENDLY_NAME).ok()?;
    let name = PropVariantToStringAlloc(&value).ok().and_then(|text| {
        let result = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        result
    });
    let _ = PropVariantClear(&mut value);
    name.filter(|name| !name.trim().is_empty())
}

unsafe fn session_label(session: &IAudioSessionControl) -> Option<String> {
    let text = session.GetDisplayName().ok()?;
    let label = text.to_string().ok();
    CoTaskMemFree(Some(text.0.cast()));
    label.filter(|label| !label.trim().is_empty() && !label.starts_with('@'))
}

fn output_label(label: &str) -> (&str, Option<&str>) {
    label
        .split_once(" (")
        .and_then(|(kind, name)| Some((name.strip_suffix(')')?, Some(kind))))
        .unwrap_or((label, None))
}

unsafe fn default_output() -> windows::core::Result<IMMDevice> {
    let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)
}

unsafe fn device_id(device: &IMMDevice) -> windows::core::Result<String> {
    let id = device.GetId()?;
    let result = id.to_string();
    CoTaskMemFree(Some(id.0.cast()));
    Ok(result?)
}

unsafe fn read_outputs() -> windows::core::Result<Vec<OutputDevice>> {
    let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
    let mut outputs = Vec::new();
    for index in 0..devices.GetCount()? {
        if let Ok(device) = devices.Item(index) {
            if let Ok(id) = device_id(&device) {
                outputs.push(OutputDevice {
                    id,
                    name: device_label(&device)
                        .unwrap_or_else(|| format!("Ses çıkışı {}", index + 1)),
                });
            }
        }
    }
    outputs.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    Ok(outputs)
}

unsafe fn set_default_output(id: &str) -> windows::core::Result<()> {
    const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let default_for = |role| {
        enumerator
            .GetDefaultAudioEndpoint(eRender, role)
            .and_then(|device| device_id(&device))
    };
    let previous_console = default_for(eConsole).ok();
    let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
    let set = |endpoint: &str, role| {
        let endpoint = wide(endpoint);
        (policy.vtable().set_default_endpoint)(policy.as_raw(), PCWSTR(endpoint.as_ptr()), role)
            .ok()
    };
    if previous_console.as_deref() != Some(id) {
        set(id, eConsole)?;
    }
    if default_for(eMultimedia).ok().as_deref() != Some(id) {
        if let Err(error) = set(id, eMultimedia) {
            if let Some(previous) = previous_console.filter(|value| value != id) {
                if default_for(eConsole).ok().as_deref() == Some(id) {
                    let _ = set(&previous, eConsole);
                }
            }
            return Err(error);
        }
    }
    Ok(())
}

unsafe fn read_notch_app(executable: &str) -> Option<Row> {
    let enumerator: IMMDeviceEnumerator =
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
    let devices = enumerator
        .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
        .ok()?;
    let mut selected: Option<Row> = None;
    for index in 0..devices.GetCount().ok()? {
        let Ok(device) = devices.Item(index) else {
            continue;
        };
        for row in read_apps(&device).into_iter().filter(|row| {
            row.path
                .rsplit(['\\', '/'])
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case(executable))
        }) {
            let Some(current) = selected.as_mut() else {
                selected = Some(row);
                continue;
            };
            if current.key != row.key {
                return None;
            }
            current.level = current.level.max(row.level);
            current.muted &= row.muted;
            if let (Control::Sessions(existing), Control::Sessions(mut new)) =
                (&mut current.control, row.control)
            {
                existing.append(&mut new);
            }
        }
    }
    selected
}

unsafe fn read_rows() -> windows::core::Result<(Row, Vec<Row>)> {
    let device = default_output()?;
    let controller: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
    let output = Row {
        key: device_id(&device)?,
        label: device_label(&device).unwrap_or_else(|| "Varsayılan aygıt".to_owned()),
        path: String::new(),
        level: percent(controller.GetMasterVolumeLevelScalar()?),
        muted: controller.GetMute()?.as_bool(),
        control: Control::Output(controller),
    };

    Ok((output, read_apps(&device)))
}

unsafe fn read_apps(device: &IMMDevice) -> Vec<Row> {
    let mut apps = HashMap::<String, Row>::new();
    let mut paths = HashMap::<u32, String>::new();
    let sessions = device
        .Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)
        .and_then(|manager| manager.GetSessionEnumerator());
    if let Ok(sessions) = sessions {
        for index in 0..sessions.GetCount().unwrap_or_default() {
            let Ok(session) = sessions.GetSession(index) else {
                continue;
            };
            if session
                .GetState()
                .ok()
                .is_none_or(|state| state == AudioSessionStateExpired)
            {
                continue;
            }
            let Ok(info) = session.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let Ok(volume) = session.cast::<ISimpleAudioVolume>() else {
                continue;
            };
            let (Ok(level), Ok(muted)) = (volume.GetMasterVolume(), volume.GetMute()) else {
                continue;
            };
            let is_system = info.IsSystemSoundsSession().0 == 0;
            let pid = info.GetProcessId().unwrap_or_default();
            let path = paths.entry(pid).or_insert_with(|| {
                if is_system {
                    String::new()
                } else {
                    tray_icons::process_path(pid).unwrap_or_default()
                }
            });
            let key = if is_system {
                "system".to_owned()
            } else {
                running::key(path, pid)
            };
            let row = apps.entry(key.clone()).or_insert_with(|| Row {
                key,
                label: if is_system {
                    "Sistem sesleri".to_owned()
                } else {
                    session_label(&session).unwrap_or_else(|| label_for_path(path))
                },
                path: path.clone(),
                level: 0,
                muted: true,
                control: Control::Sessions(Vec::new()),
            });
            row.level = row.level.max(percent(level));
            row.muted &= muted.as_bool();
            if let Control::Sessions(controls) = &mut row.control {
                controls.push(volume);
            }
        }
    }
    let mut apps: Vec<Row> = apps.into_values().collect();
    apps.sort_by_cached_key(|row| {
        (
            row.key != "system",
            row.label.to_lowercase(),
            row.key.clone(),
        )
    });
    apps
}

#[derive(Default)]
pub struct Mixer {
    output: Option<Row>,
    apps: Vec<Row>,
    icons: HashMap<String, Icon>,
    width: f32,
    rows: usize,
    offset: usize,
    next_refresh: u64,
    drag: Option<usize>,
    focus: Option<usize>,
    output_picker: Option<OutputPicker>,
}

impl Mixer {
    pub unsafe fn open(&mut self, width: f32, height: f32, now: u64) {
        self.width = width.min(WIDTH);
        self.rows = (((height - LIST_TOP - 10.) / ROW_HEIGHT) as usize).clamp(1, 6);
        self.refresh(now);
    }

    pub fn close(&mut self) {
        *self = Self::default();
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub unsafe fn refresh(&mut self, now: u64) -> bool {
        if self.dragging() || now < self.next_refresh {
            return false;
        }
        self.next_refresh = now + 850;
        let focus_key = self
            .focus
            .and_then(|index| self.row(index))
            .map(|row| row.key.clone());
        let (output, apps) = match read_rows() {
            Ok((output, apps)) => (Some(output), apps),
            Err(_) => (None, Vec::new()),
        };
        let same = |a: &Row, b: &Row| {
            a.key == b.key && a.label == b.label && a.level == b.level && a.muted == b.muted
        };
        let mut changed = !match (&self.output, &output) {
            (Some(a), Some(b)) => same(a, b),
            (None, None) => true,
            _ => false,
        } || self.apps.len() != apps.len()
            || !self.apps.iter().zip(&apps).all(|(a, b)| same(a, b));
        if let Some(picker) = &mut self.output_picker {
            if let Ok(devices) = read_outputs() {
                if devices != picker.devices {
                    picker.devices = devices;
                    picker.focus = None;
                    picker.offset = picker
                        .offset
                        .min(picker.devices.len().saturating_sub(self.rows));
                    changed = true;
                }
            }
        }
        self.icons
            .retain(|path, _| apps.iter().any(|row| &row.path == path));
        for row in apps.iter().filter(|row| !row.path.is_empty()) {
            self.icons.entry(row.path.clone()).or_insert_with(|| {
                let mut info = SHFILEINFOW::default();
                SHGetFileInfoW(
                    wide(&row.path).as_ptr(),
                    0,
                    &mut info,
                    std::mem::size_of::<SHFILEINFOW>() as u32,
                    SHGFI_ICON | SHGFI_SMALLICON,
                );
                Icon(info.hIcon)
            });
        }
        self.output = output;
        self.apps = apps;
        self.focus = focus_key.and_then(|key| {
            (0..=self.apps.len()).find(|&index| self.row(index).is_some_and(|row| row.key == key))
        });
        self.offset = self.offset.min(self.apps.len().saturating_sub(self.rows));
        changed
    }

    fn row(&self, index: usize) -> Option<&Row> {
        if index == 0 {
            self.output.as_ref()
        } else {
            self.apps.get(index - 1)
        }
    }

    fn row_mut(&mut self, index: usize) -> Option<&mut Row> {
        if index == 0 {
            self.output.as_mut()
        } else {
            self.apps.get_mut(index - 1)
        }
    }

    unsafe fn set_level(&mut self, index: usize, level: u8) -> bool {
        self.row_mut(index).is_some_and(|row| row.set_level(level))
    }

    unsafe fn mute(&mut self, index: usize) -> bool {
        self.row_mut(index).is_some_and(|row| row.mute())
    }

    fn track(&self) -> (f32, f32) {
        let right = self.mute_left() - 44.;
        let left = PAD + (self.width - PAD * 2.) * 0.42;
        (left.min(right - 32.), right)
    }

    fn mute_left(&self) -> f32 {
        self.width - PAD - MUTE_SIZE
    }

    unsafe fn slide(&mut self, index: usize, x: f32) -> bool {
        let (left, right) = self.track();
        self.set_level(index, percent((x - left) / (right - left).max(1.)))
    }

    pub fn back_from_outputs(&mut self) -> bool {
        self.output_picker.take().is_some()
    }

    unsafe fn choose_output(&mut self, index: usize) -> bool {
        let Some(picker) = &mut self.output_picker else {
            return false;
        };
        let Some(device) = picker.devices.get(index) else {
            return false;
        };
        if set_default_output(&device.id).is_ok() {
            self.output_picker = None;
            self.offset = 0;
            self.next_refresh = 0;
            self.refresh(0);
        } else {
            picker.failed = true;
        }
        true
    }

    pub unsafe fn press(&mut self, x: f32, y: f32, hwnd: HWND) -> bool {
        if let Some(picker) = &self.output_picker {
            if (PAD..PAD + 38.).contains(&x) && (15. ..51.).contains(&y) {
                return self.back_from_outputs();
            }
            let row = y - OUTPUT_LIST_TOP;
            if (PAD..self.width - PAD).contains(&x)
                && (0. ..DEVICE_ROW * self.rows as f32).contains(&row)
                && row % DEVICE_ROW < DEVICE_ROW - 5.
            {
                return self.choose_output(picker.offset + (row / DEVICE_ROW) as usize);
            }
            return false;
        }
        if (PAD..self.width - PAD).contains(&x)
            && (DEVICE_TOP..DEVICE_TOP + DEVICE_HEIGHT).contains(&y)
        {
            self.output_picker = Some(OutputPicker {
                devices: read_outputs().unwrap_or_default(),
                ..OutputPicker::default()
            });
            return true;
        }
        let (index, slider_y) = if (MASTER_TRACK_Y - 17. ..MASTER_TRACK_Y + 17.).contains(&y) {
            (0, MASTER_TRACK_Y)
        } else if y >= LIST_TOP {
            let visible_row = ((y - LIST_TOP) / ROW_HEIGHT) as usize;
            if visible_row >= self.rows {
                return false;
            }
            let top = LIST_TOP + visible_row as f32 * ROW_HEIGHT;
            (self.offset + visible_row + 1, top + ROW_HEIGHT / 2.)
        } else {
            return false;
        };
        if self.row(index).is_none() {
            return false;
        }
        let mute_left = self.mute_left();
        if (mute_left..mute_left + MUTE_SIZE).contains(&x)
            && (slider_y - MUTE_SIZE / 2. ..slider_y + MUTE_SIZE / 2.).contains(&y)
        {
            return self.mute(index);
        }
        let (left, right) = self.track();
        if (left - 7. ..right + 7.).contains(&x) && (slider_y - 14. ..slider_y + 14.).contains(&y) {
            self.focus = Some(index);
            self.drag = Some(index);
            SetCapture(hwnd);
            self.slide(index, x);
            return true;
        }
        false
    }

    pub unsafe fn move_slider(&mut self, x: f32) -> bool {
        self.drag.is_some_and(|index| self.slide(index, x))
    }

    pub unsafe fn release(&mut self, x: f32) -> bool {
        let changed = self.move_slider(x);
        self.cancel_drag();
        changed
    }

    pub fn cancel_drag(&mut self) {
        if self.drag.take().is_some() {
            self.next_refresh = 0;
        }
    }

    pub fn scroll(&mut self, delta: i16) -> bool {
        if self.dragging() || delta == 0 {
            return false;
        }
        if let Some(picker) = &mut self.output_picker {
            let previous = picker.offset;
            picker.offset = if delta < 0 {
                (previous + 1).min(picker.devices.len().saturating_sub(self.rows))
            } else {
                previous.saturating_sub(1)
            };
            return picker.offset != previous;
        }
        let previous = self.offset;
        self.offset = if delta < 0 {
            (self.offset + 1).min(self.apps.len().saturating_sub(self.rows))
        } else {
            self.offset.saturating_sub(1)
        };
        self.offset != previous
    }

    pub unsafe fn key(&mut self, key: u16, backward: bool) -> bool {
        if let Some(picker) = &mut self.output_picker {
            let len = picker.devices.len();
            if len == 0 {
                return false;
            }
            match key {
                VK_UP | VK_DOWN => {
                    let focus = picker.focus.map_or(picker.offset, |index| {
                        if key == VK_UP {
                            index.saturating_sub(1)
                        } else {
                            (index + 1).min(len - 1)
                        }
                    });
                    picker.focus = Some(focus);
                    picker.offset = picker
                        .offset
                        .min(focus)
                        .max((focus + 1).saturating_sub(self.rows));
                    return true;
                }
                VK_RETURN => {
                    let index = picker.focus.unwrap_or(picker.offset);
                    return self.choose_output(index);
                }
                _ => return false,
            }
        }
        if self.output.is_none() || self.dragging() {
            return false;
        }
        if key == VK_TAB {
            let count = self.apps.len() + 1;
            let index = match (self.focus, backward) {
                (None, true) => count - 1,
                (None, false) => 0,
                (Some(index), true) => (index + count - 1) % count,
                (Some(index), false) => (index + 1) % count,
            };
            self.focus = Some(index);
            if let Some(app) = index.checked_sub(1) {
                self.offset = self
                    .offset
                    .max((app + 1).saturating_sub(self.rows))
                    .min(app);
            }
            return true;
        }
        let index = self.focus.unwrap_or(0);
        let Some(row) = self.row(index) else {
            return false;
        };
        let level = row.level;
        match key {
            VK_LEFT => self.set_level(index, level.saturating_sub(5)),
            VK_RIGHT => self.set_level(index, level.saturating_add(5).min(100)),
            VK_HOME => self.set_level(index, 0),
            VK_END => self.set_level(index, 100),
            VK_SPACE => self.mute(index),
            _ => false,
        }
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn height(&self) -> f32 {
        if let Some(picker) = &self.output_picker {
            OUTPUT_LIST_TOP
                + picker.devices.len().min(self.rows).max(1) as f32 * DEVICE_ROW
                + 8.
                + if picker.failed { 24. } else { 0. }
        } else if self.output.is_none() {
            DEVICE_TOP + DEVICE_HEIGHT + 19.
        } else {
            LIST_TOP + self.apps.len().min(self.rows).max(1) as f32 * ROW_HEIGHT + 10.
        }
    }

    pub unsafe fn draw(&self, canvas: &Canvas, config: &Config, tint: u32, radius: f32) {
        let bg = config.top_color;
        let fg = theme::foreground(bg);
        let subdued = theme::mix(bg, fg, 0.68);
        let accent = theme::mix(theme::normalize_accent(config.accent), fg, 0.33);
        let content = self.width - PAD * 2.;
        let surface = theme::alpha(theme::mix(tint, fg, 0.035), (tint >> 24) as u8);
        let divider = theme::alpha(fg, 24);
        canvas.rect(0., 0., self.width, self.height(), radius, surface);
        if let Some(picker) = &self.output_picker {
            let back = if canvas.pressed(PAD, 15., 38., 36.) {
                subdued
            } else {
                fg
            };
            canvas.glyph("\u{E72B}", PAD + 9., 23., 16., back);
            canvas.text_line(
                "Ses çıkışları",
                PAD + 43.,
                20.,
                content - 43.,
                17.,
                fg,
                true,
            );
            if picker.devices.is_empty() {
                canvas.text_line(
                    "Etkin ses çıkışı bulunamadı.",
                    PAD,
                    OUTPUT_LIST_TOP + 12.,
                    content,
                    13.,
                    subdued,
                    true,
                );
            }
            for (slot, device) in picker
                .devices
                .iter()
                .skip(picker.offset)
                .take(self.rows)
                .enumerate()
            {
                let y = OUTPUT_LIST_TOP + slot as f32 * DEVICE_ROW;
                let selected = self
                    .output
                    .as_ref()
                    .is_some_and(|output| output.key == device.id);
                let focused = picker.focus == Some(picker.offset + slot);
                if (selected || focused) && !canvas.pressed(PAD, y, content, DEVICE_ROW - 5.) {
                    canvas.rect(
                        PAD,
                        y,
                        content,
                        DEVICE_ROW - 5.,
                        11.,
                        theme::alpha(fg, if focused { 34 } else { 17 }),
                    );
                }
                canvas.glyph(
                    "\u{E767}",
                    PAD + 11.,
                    y + 13.,
                    17.,
                    if selected { accent } else { subdued },
                );
                let (name, kind) = output_label(&device.name);
                canvas.text_line(
                    name,
                    PAD + 46.,
                    y + if kind.is_some() { 4. } else { 12. },
                    content - 81.,
                    13.,
                    fg,
                    true,
                );
                if let Some(kind) = kind {
                    canvas.text_line(kind, PAD + 46., y + 22., content - 81., 11., subdued, true);
                }
                if selected {
                    canvas.glyph("\u{E73E}", self.width - PAD - 25., y + 14., 14., accent);
                }
            }
            if picker.failed {
                canvas.text_line(
                    "Ses çıkışı değiştirilemedi.",
                    PAD,
                    self.height() - 25.,
                    content,
                    12.,
                    fg,
                    true,
                );
            }
            return;
        }
        canvas.text_line("Ses karıştırıcı", PAD, 17., content, 17., fg, true);
        canvas.rect(
            PAD,
            DEVICE_TOP,
            content,
            DEVICE_HEIGHT,
            10.,
            theme::alpha(
                fg,
                if canvas.pressed(PAD, DEVICE_TOP, content, DEVICE_HEIGHT) {
                    8
                } else {
                    13
                },
            ),
        );
        canvas.glyph("\u{E7F5}", PAD + 12., DEVICE_TOP + 12., 16., subdued);
        canvas.text_line(
            "Çıkış",
            PAD + 36.,
            DEVICE_TOP + 12.,
            36.,
            12.,
            subdued,
            true,
        );
        let name = self.output.as_ref().map_or("Çıkış aygıtını seç", |row| {
            output_label(&row.label).0
        });
        canvas.text_line(
            name,
            PAD + 82.,
            DEVICE_TOP + 11.,
            content - 114.,
            13.,
            fg,
            true,
        );
        canvas.glyph(
            "\u{E76C}",
            self.width - PAD - 25.,
            DEVICE_TOP + 14.,
            12.,
            subdued,
        );
        let Some(output) = &self.output else {
            return;
        };
        let name_width = self.track().0 - PAD - 44.;
        canvas.glyph("\u{E767}", PAD + 2., MASTER_TRACK_Y - 9., 18., subdued);
        canvas.text_line(
            "Genel ses",
            PAD + 32.,
            MASTER_TRACK_Y - 9.,
            name_width,
            13.,
            fg,
            true,
        );
        self.draw_controls(canvas, output, 0, MASTER_TRACK_Y, fg, accent);
        canvas.rect(PAD, 137., content, 1., 0., divider);
        canvas.text_line("Uygulamalar", PAD, 148., content, 12., subdued, true);
        if self.apps.is_empty() {
            canvas.text(
                "Açık ses uygulaması yok.",
                PAD,
                LIST_TOP + 19.,
                content,
                13.,
                subdued,
                true,
            );
        }
        for (slot, row) in self
            .apps
            .iter()
            .skip(self.offset)
            .take(self.rows)
            .enumerate()
        {
            let top = LIST_TOP + slot as f32 * ROW_HEIGHT;
            let center = top + ROW_HEIGHT / 2.;
            if slot > 0 {
                canvas.rect(PAD, top, content, 1., 0., divider);
            }
            if let Some(icon) = self.icons.get(&row.path).filter(|icon| !icon.0.is_null()) {
                canvas.icon(icon.0, PAD, center - 10., 20.);
            } else {
                canvas.glyph(
                    if row.key == "system" {
                        "\u{E7F5}"
                    } else {
                        "\u{E8D6}"
                    },
                    PAD + 2.,
                    center - 9.,
                    18.,
                    subdued,
                );
            }
            canvas.text_line(
                &row.label,
                PAD + 32.,
                center - 9.,
                name_width,
                13.,
                fg,
                true,
            );
            self.draw_controls(canvas, row, self.offset + slot + 1, center, fg, accent);
        }
        if self.apps.len() > self.rows {
            let track = self.rows as f32 * ROW_HEIGHT - 10.;
            let thumb = (track * self.rows as f32 / self.apps.len() as f32).max(12.);
            let progress = self.offset as f32 / (self.apps.len() - self.rows) as f32;
            canvas.rect(
                self.width - 11.,
                LIST_TOP + 5. + (track - thumb) * progress,
                2.,
                thumb,
                1.,
                theme::alpha(fg, 105),
            );
        }
    }

    unsafe fn draw_controls(
        &self,
        canvas: &Canvas,
        row: &Row,
        index: usize,
        y: f32,
        fg: u32,
        accent: u32,
    ) {
        let (left, right) = self.track();
        let position = left + (right - left) * row.level as f32 / 100.;
        let fill = if row.muted {
            theme::alpha(fg, 100)
        } else {
            accent
        };
        let selected = self.focus == Some(index);
        canvas.rect(left, y - 1.5, right - left, 3., 1.5, theme::alpha(fg, 46));
        if position > left {
            let filled = position - left;
            canvas.rect(left, y - 1.5, filled, 3., (filled / 2.).min(1.5), fill);
        }
        if selected {
            canvas.circle(position - 7., y - 7., 14., theme::alpha(fg, 71));
        }
        canvas.circle(position - 4.5, y - 4.5, 9., fill);
        canvas.centered_text_line(
            &format!("{}%", row.level),
            right + 7.,
            y - 8.,
            36.,
            11.,
            fg,
            true,
        );
        let mute_left = self.mute_left();
        let pressed = canvas.pressed(mute_left, y - MUTE_SIZE / 2., MUTE_SIZE, MUTE_SIZE);
        canvas.glyph(
            if row.muted { "\u{E74F}" } else { "\u{E767}" },
            mute_left + 7.,
            y - 8.,
            16.,
            if pressed {
                theme::alpha(fg, 135)
            } else if row.muted {
                accent
            } else {
                fg
            },
        );
    }

    pub fn report(&self) -> serde_json::Value {
        serde_json::json!({
            "output": self.output.as_ref().map(|row| &row.label),
            "level": self.output.as_ref().map(|row| row.level),
            "muted": self.output.as_ref().map(|row| row.muted),
            "apps": self.apps.iter().map(|row| serde_json::json!({
                "name": row.label, "level": row.level, "muted": row.muted
            })).collect::<Vec<_>>()
        })
    }
}
