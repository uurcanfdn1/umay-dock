//! Native Windows display settings for the Umay Dock settings window.
//!
//! `apply*` makes a temporary desktop change. The caller MUST retain the
//! returned `PendingChange` while showing its keep/revert confirmation UI.
//! Dropping it or letting its watchdog deadline expire restores the snapshot.
//! Only `PendingChange::confirm` writes the new configuration to the registry.
//!
//! Windows' documented GDI APIs express refresh rates as integer Hz. Exact
//! fractional target rates and per-monitor DPI scaling require other APIs;
//! the latter has no documented, generally supported setter.

use std::collections::HashSet;
use std::mem::size_of;
use std::ptr::null;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::POINTL;
use windows_sys::Win32::Graphics::Gdi::{
    ChangeDisplaySettingsExW, EnumDisplayDevicesW, EnumDisplaySettingsExW, CDS_NORESET,
    CDS_SET_PRIMARY, CDS_TEST, CDS_UPDATEREGISTRY, DEVMODEW, DISPLAY_DEVICEW,
    DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICE_MIRRORING_DRIVER,
    DISPLAY_DEVICE_PRIMARY_DEVICE, DISP_CHANGE_BADDUALVIEW, DISP_CHANGE_BADFLAGS,
    DISP_CHANGE_BADMODE, DISP_CHANGE_BADPARAM, DISP_CHANGE_FAILED, DISP_CHANGE_NOTUPDATED,
    DISP_CHANGE_RESTART, DISP_CHANGE_SUCCESSFUL, DM_BITSPERPEL, DM_DISPLAYFREQUENCY,
    DM_DISPLAYORIENTATION, DM_PELSHEIGHT, DM_PELSWIDTH, DM_POSITION, EDS_ROTATEDMODE,
    ENUM_CURRENT_SETTINGS,
};

/// A currently active Windows display source, identified by e.g. `\\.\DISPLAY1`.
///
/// `device_name` is stable while the display topology remains unchanged; re-enumerate
/// after a hot-plug, dock/undock or driver reset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Display {
    pub device_name: String,
    pub friendly_name: String,
    pub primary: bool,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub hz: u32,
    /// Windows DMDO_DEFAULT=0, DMDO_90=1, DMDO_180=2, DMDO_270=3.
    pub orientation: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub hz: u32,
    pub orientation: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayChange {
    pub device_name: String,
    pub mode: Mode,
    pub x: i32,
    pub y: i32,
}

#[derive(Clone)]
struct SavedDisplay {
    device_name: String,
    mode: DEVMODEW,
    primary: bool,
}

/// Captures active screen settings including original primary and position.
#[derive(Clone)]
pub struct DisplaySnapshot {
    modes: Vec<SavedDisplay>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Pending,
    Confirmed,
    Reverted,
    Expired,
}

struct PendingState {
    state: State,
    before: DisplaySnapshot,
    requested: Vec<(String, DEVMODEW, bool)>,
    deadline: Instant,
}

/// A temporary, automatically reversible display configuration.
pub struct PendingChange {
    inner: Arc<Mutex<PendingState>>,
    wake_watchdog: Sender<()>,
}

// In-process guard prevents overlapping settings transactions and crossed
// watchdogs. Windows Display settings (or other apps) may still change externally.
static CHANGE_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

fn lock<'a>(m: &'a Mutex<PendingState>) -> MutexGuard<'a, PendingState> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn decode_wide(value: &[u16]) -> String {
    let count = value.iter().position(|&c| c == 0).unwrap_or(value.len());
    String::from_utf16_lossy(&value[..count])
}

fn empty_devmode() -> DEVMODEW {
    let mut dm = DEVMODEW::default();
    dm.dmSize = size_of::<DEVMODEW>() as u16;
    dm
}

fn current_mode(device_name: &str) -> Result<DEVMODEW, String> {
    let mut dm = empty_devmode();
    let name = wide(device_name);
    let success =
        unsafe { EnumDisplaySettingsExW(name.as_ptr(), ENUM_CURRENT_SETTINGS, &mut dm, 0) };
    if success == 0 {
        return Err(format!("{device_name} için güncel görüntü modu okunamadı."));
    }
    Ok(dm)
}

fn unpack_mode(dm: &DEVMODEW) -> Mode {
    Mode {
        width: dm.dmPelsWidth,
        height: dm.dmPelsHeight,
        hz: dm.dmDisplayFrequency,
        orientation: unsafe { dm.Anonymous1.Anonymous2.dmDisplayOrientation },
    }
}

fn position(dm: &DEVMODEW) -> (i32, i32) {
    let p = unsafe { dm.Anonymous1.Anonymous2.dmPosition };
    (p.x, p.y)
}

fn set_position(dm: &mut DEVMODEW, x: i32, y: i32) {
    dm.Anonymous1.Anonymous2.dmPosition = POINTL { x, y };
    dm.dmFields |= DM_POSITION;
}

fn adapters() -> Result<Vec<(String, String, bool)>, String> {
    let mut devices = Vec::new();
    for index in 0..128u32 {
        let mut dd = DISPLAY_DEVICEW::default();
        dd.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        if unsafe { EnumDisplayDevicesW(null(), index, &mut dd, 0) } == 0 {
            break;
        }
        if dd.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP == 0
            || dd.StateFlags & DISPLAY_DEVICE_MIRRORING_DRIVER != 0
        {
            continue;
        }
        let name = decode_wide(&dd.DeviceName);
        if name.is_empty() {
            continue;
        }
        let primary = dd.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE != 0;

        // Enumerate physical monitors under this display source to show a
        // useful human-readable model instead of just the graphics card name.
        let mut friendly = String::new();
        let wname = wide(&name);
        for i in 0..32u32 {
            let mut monitor = DISPLAY_DEVICEW::default();
            monitor.cb = size_of::<DISPLAY_DEVICEW>() as u32;
            if unsafe { EnumDisplayDevicesW(wname.as_ptr(), i, &mut monitor, 0) } == 0 {
                break;
            }
            if monitor.StateFlags & 1 != 0 {
                friendly = decode_wide(&monitor.DeviceString);
                if !friendly.is_empty() {
                    break;
                }
            }
        }
        if friendly.is_empty() {
            friendly = decode_wide(&dd.DeviceString);
        }
        if friendly.is_empty() {
            friendly = name.clone();
        }
        devices.push((name, friendly, primary));
    }
    if devices.is_empty() {
        Err("Windows tarafından yönetilen etkin ekran bulunamadı.".to_owned())
    } else {
        Ok(devices)
    }
}

/// Enumerate connected and active desktop displays. Safe and read-only.
pub fn enumerate() -> Result<Vec<Display>, String> {
    adapters()?
        .into_iter()
        .map(|(device_name, friendly_name, primary)| {
            let dm = current_mode(&device_name)?;
            let (x, y) = position(&dm);
            let mode = unpack_mode(&dm);
            Ok(Display {
                device_name,
                friendly_name,
                primary,
                x,
                y,
                width: mode.width,
                height: mode.height,
                hz: mode.hz,
                orientation: mode.orientation,
            })
        })
        .collect()
}

/// Enumerate only monitor-compatible resolutions, rates and rotations.
///
/// `EDS_ROTATEDMODE` is required to include portrait alternatives. Raw GPU
/// modes are intentionally excluded because the monitor may not support them.
pub fn available_modes(device_name: &str) -> Result<Vec<Mode>, String> {
    require_active(device_name)?;
    let mut modes = Vec::new();
    let mut seen = HashSet::new();
    let wname = wide(device_name);
    for index in 0..4096u32 {
        let mut dm = empty_devmode();
        if unsafe { EnumDisplaySettingsExW(wname.as_ptr(), index, &mut dm, EDS_ROTATEDMODE) } == 0 {
            break;
        }
        let mode = unpack_mode(&dm);
        if dm.dmBitsPerPel >= 32 && plausible_mode(&mode) && seen.insert(mode) {
            modes.push(mode);
        }
    }
    let current = unpack_mode(&current_mode(device_name)?);
    if plausible_mode(&current) && seen.insert(current) {
        modes.push(current);
    }
    modes.sort_unstable_by(|a, b| {
        b.width
            .cmp(&a.width)
            .then(b.height.cmp(&a.height))
            .then(b.hz.cmp(&a.hz))
            .then(a.orientation.cmp(&b.orientation))
    });
    Ok(modes)
}

fn plausible_mode(mode: &Mode) -> bool {
    mode.width > 0
        && mode.height > 0
        && mode.width <= 32768
        && mode.height <= 32768
        && mode.hz <= 1000
        && mode.orientation <= 3
}

fn require_active(device_name: &str) -> Result<(), String> {
    if adapters()?.iter().any(|(name, _, _)| name == device_name) {
        Ok(())
    } else {
        Err(format!("Ekran artık bağlı veya etkin değil: {device_name}"))
    }
}

fn best_driver_mode(device_name: &str, requested: Mode) -> Result<DEVMODEW, String> {
    if !plausible_mode(&requested) {
        return Err("Geçersiz ekran modu.".to_owned());
    }
    let wname = wide(device_name);
    for index in 0..4096u32 {
        let mut dm = empty_devmode();
        if unsafe { EnumDisplaySettingsExW(wname.as_ptr(), index, &mut dm, EDS_ROTATEDMODE) } == 0 {
            break;
        }
        if dm.dmBitsPerPel >= 32 && unpack_mode(&dm) == requested {
            return Ok(dm);
        }
    }
    // Drivers can report the current negotiated mode even when it is absent
    // from the normal enumeration (e.g. an EDID override).
    let current = current_mode(device_name)?;
    if unpack_mode(&current) == requested {
        return Ok(current);
    }
    Err(format!(
        "{} üzerinde {}×{} @ {} Hz, yön {} desteklenmiyor.",
        device_name, requested.width, requested.height, requested.hz, requested.orientation
    ))
}

/// Read current state for an explicit restore action. No mutation occurs.
pub fn snapshot() -> Result<DisplaySnapshot, String> {
    let modes = adapters()?
        .into_iter()
        .map(|(device_name, _, primary)| {
            let mode = current_mode(&device_name)?;
            Ok(SavedDisplay {
                device_name,
                mode,
                primary,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(DisplaySnapshot { modes })
}

fn change_one(device_name: &str, dm: &DEVMODEW, flags: u32) -> Result<(), String> {
    let name = wide(device_name);
    let code =
        unsafe { ChangeDisplaySettingsExW(name.as_ptr(), dm, null_mut_hwnd(), flags, null()) };
    if code == DISP_CHANGE_SUCCESSFUL {
        Ok(())
    } else {
        let reason = match code {
            DISP_CHANGE_BADMODE => "ekran modu desteklenmiyor",
            DISP_CHANGE_BADPARAM => "geçersiz görüntü parametresi",
            DISP_CHANGE_BADFLAGS => "geçersiz Windows API bayrağı",
            DISP_CHANGE_BADDUALVIEW => "DualView yapılandırması değişikliği engelliyor",
            DISP_CHANGE_NOTUPDATED => "görüntü ayarları kayıt defterine yazılamadı",
            DISP_CHANGE_RESTART => "değişiklik için Windows yeniden başlatılmalı",
            DISP_CHANGE_FAILED => "görüntü sürücüsü değişikliği reddetti",
            _ => "Windows görüntü değişikliğini reddetti",
        };
        Err(format!("{device_name}: {reason} (kod {code})"))
    }
}

fn null_mut_hwnd() -> windows_sys::Win32::Foundation::HWND {
    null::<core::ffi::c_void>() as windows_sys::Win32::Foundation::HWND
}

fn apply_registry_now() -> Result<(), String> {
    let code = unsafe { ChangeDisplaySettingsExW(null(), null(), null_mut_hwnd(), 0, null()) };
    if code == DISP_CHANGE_SUCCESSFUL {
        Ok(())
    } else {
        Err(format!("Windows ekran düzeni uygulanamadı (kod {code})."))
    }
}

/// Restore the snapshot temporarily. This does not change persisted settings.
///
/// If a pending preview is active, use its `revert` method instead.
pub fn restore(before: &DisplaySnapshot) -> Result<(), String> {
    let mut failures = Vec::new();
    let mut items = before.modes.iter().collect::<Vec<_>>();
    items.sort_by_key(|saved| !saved.primary);
    for saved in items {
        let flags = if saved.primary { CDS_SET_PRIMARY } else { 0 };
        if let Err(e) = change_one(&saved.device_name, &saved.mode, flags) {
            failures.push(e);
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Eski ekran düzeni tamamen geri alınamadı: {}",
            failures.join("; ")
        ))
    }
}

fn persist_requested(requested: &[(String, DEVMODEW, bool)]) -> Result<(), String> {
    for (name, mode, primary) in requested {
        let flags = CDS_UPDATEREGISTRY | CDS_NORESET | if *primary { CDS_SET_PRIMARY } else { 0 };
        change_one(name, mode, flags)?;
    }
    apply_registry_now()
}

fn restore_persistent(before: &DisplaySnapshot) -> Result<(), String> {
    let requested = before
        .modes
        .iter()
        .map(|old| (old.device_name.clone(), old.mode, old.primary))
        .collect::<Vec<_>>();
    persist_requested(&requested)
}

fn verify_current(requested: &[(String, DEVMODEW, bool)]) -> Result<(), String> {
    let current_primary = adapters()?
        .into_iter()
        .find(|(_, _, p)| *p)
        .map(|(id, _, _)| id);
    for (device_name, desired, is_primary) in requested {
        let actual = current_mode(device_name)?;
        if unpack_mode(&actual) != unpack_mode(desired) || position(&actual) != position(desired) {
            return Err(format!(
                "Windows {device_name} için istenen ekran modunu uygulamadı."
            ));
        }
        if *is_primary && current_primary.as_deref() != Some(device_name) {
            return Err(format!("{device_name} ana ekran yapılamadı."));
        }
    }
    Ok(())
}

fn verify_snapshot(before: &DisplaySnapshot) -> Result<(), String> {
    let current_primary = adapters()?.into_iter().find(|(_,_,primary)|*primary).map(|(id,_,_)|id);
    let expected_primary = before.modes.iter().find(|saved|saved.primary).map(|saved|saved.device_name.as_str());
    if current_primary.as_deref()!=expected_primary {
        return Err("Önceki ana ekran geri yüklenemedi.".into());
    }
    for saved in &before.modes {
        let current=current_mode(&saved.device_name)?;
        if unpack_mode(&current)!=unpack_mode(&saved.mode)
            || position(&current)!=position(&saved.mode) {
            return Err(format!("{} önceki çözünürlük/konumuna dönmedi.",saved.device_name));
        }
    }
    Ok(())
}

fn complete_rollback(state: &mut PendingState, expired: bool) -> Result<(), String> {
    if state.state != State::Pending {
        return Ok(());
    }
    // If the layout was interrupted, restore the previous temporary state.
    // All writes made by a trial use flags=0 and never reach the registry.
    let result = restore(&state.before).and_then(|_|verify_snapshot(&state.before));
    // A failed rollback is NOT a successful reversal. Retain the trial and
    // recovery guard so the watchdog can retry and the UI can offer Revert.
    result?;
    state.state = if expired {
        State::Expired
    } else {
        State::Reverted
    };
    CHANGE_IN_PROGRESS.store(false, Ordering::Release);
    Ok(())
}

/// Preview one or more display modes/locations with an automatic rollback.
///
/// `timeout` must be between 5 and 120 seconds. The calling UI should show
/// explicit "Keep changes" / "Revert" actions during this period.
pub fn apply(changes: &[DisplayChange], timeout: Duration) -> Result<PendingChange, String> {
    apply_internal(changes, None, timeout)
}

fn apply_internal(
    changes: &[DisplayChange],
    make_primary: Option<&str>,
    timeout: Duration,
) -> Result<PendingChange, String> {
    if timeout < Duration::from_secs(5) || timeout > Duration::from_secs(120) {
        return Err("Ekran ayarları onay süresi 5 ile 120 saniye arasında olmalı.".into());
    }
    if changes.is_empty() {
        return Err("Uygulanacak ekran değişikliği yok.".to_owned());
    }
    if CHANGE_IN_PROGRESS
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("Önce bekleyen ekran ayarı değişikliğini onaylayın veya geri alın.".into());
    }
    let operation = (|| -> Result<PendingChange, String> {
        let before = snapshot()?;
        let mut seen = HashSet::new();
        let mut requested = Vec::with_capacity(changes.len());
        for change in changes {
            if !seen.insert(change.device_name.clone()) {
                return Err(format!(
                    "Ekran iki kez değiştirilmeye çalışıldı: {}",
                    change.device_name
                ));
            }
            if !before
                .modes
                .iter()
                .any(|old| old.device_name == change.device_name)
            {
                return Err(format!("Bağlı olmayan ekran: {}", change.device_name));
            }
            if change.x.abs_diff(0) > 131072 || change.y.abs_diff(0) > 131072 {
                return Err("Ekran yerleşimi izin verilen koordinat aralığının dışında.".into());
            }
            let mut mode = best_driver_mode(&change.device_name, change.mode)?;
            mode.dmFields |= DM_PELSWIDTH
                | DM_PELSHEIGHT
                | DM_DISPLAYORIENTATION
                | DM_DISPLAYFREQUENCY
                | DM_BITSPERPEL;
            set_position(&mut mode, change.x, change.y);
            let is_primary = make_primary == Some(change.device_name.as_str());
            if is_primary && (change.x != 0 || change.y != 0) {
                return Err("Ana ekran (0, 0) konumunda olmalı.".into());
            }
            requested.push((change.device_name.clone(), mode, is_primary));
        }
        if let Some(primary) = make_primary {
            if !requested.iter().any(|(name, _, _)| name == primary) {
                return Err("Ana ekran seçimi görüntü değişikliklerine dahil edilmedi.".into());
            }
            requested.sort_by_key(|(_, _, primary)| !*primary);
        }

        // Validate every requested adapter before touching the current desktop.
        for (name, mode, primary) in &requested {
            let flags = CDS_TEST | if *primary { CDS_SET_PRIMARY } else { 0 };
            change_one(name, mode, flags)?;
        }
        for (name, mode, primary) in &requested {
            // flags=0 is a *temporary* dynamic change. Updating the registry
            // here would leave an unconfirmed configuration after a crash.
            let flags = if *primary { CDS_SET_PRIMARY } else { 0 };
            if let Err(e) = change_one(name, mode, flags) {
                return Err(match restore(&before) {
                    Ok(()) => e,
                    Err(rollback) => format!("{e}; geri alma hatası: {rollback}"),
                });
            }
        }
        if let Err(e) = verify_current(&requested) {
            return Err(match restore(&before) {
                Ok(()) => e,
                Err(rollback) => format!("{e}; geri alma hatası: {rollback}"),
            });
        }
        let deadline = Instant::now() + timeout;
        let state = Arc::new(Mutex::new(PendingState {
            state: State::Pending,
            before,
            requested,
            deadline,
        }));
        let (wake_watchdog, receive) = mpsc::channel::<()>();
        let worker_state = Arc::clone(&state);
        thread::spawn(move || {
            if receive.recv_timeout(timeout).is_ok() {return;}
            // A display driver may transiently refuse a mode change during
            // re-enumeration; keep trying instead of silently dropping the
            // restore transaction after one failure.
            loop {
                {
                    let mut state=lock(&worker_state);
                    if state.state!=State::Pending {return;}
                    if complete_rollback(&mut state,true).is_ok(){return;}
                }
                if receive.recv_timeout(Duration::from_secs(2)).is_ok(){return;}
            }
        });
        Ok(PendingChange {
            inner: state,
            wake_watchdog,
        })
    })();
    if operation.is_err() {
        CHANGE_IN_PROGRESS.store(false, Ordering::Release);
    }
    operation
}

/// Apply an enumerated mode for one display, leaving its position untouched.
pub fn apply_mode(
    device_name: &str,
    mode: Mode,
    timeout: Duration,
) -> Result<PendingChange, String> {
    let old = enumerate()?
        .into_iter()
        .find(|d| d.device_name == device_name)
        .ok_or_else(|| format!("Ekran bulunamadı: {device_name}"))?;
    apply(
        &[DisplayChange {
            device_name: device_name.to_owned(),
            mode,
            x: old.x,
            y: old.y,
        }],
        timeout,
    )
}

/// Preview a new virtual-desktop position for an existing display.
pub fn arrange(
    device_name: &str,
    x: i32,
    y: i32,
    timeout: Duration,
) -> Result<PendingChange, String> {
    let old = enumerate()?
        .into_iter()
        .find(|d| d.device_name == device_name)
        .ok_or_else(|| format!("Ekran bulunamadı: {device_name}"))?;
    apply(
        &[DisplayChange {
            device_name: device_name.to_owned(),
            mode: Mode {
                width: old.width,
                height: old.height,
                hz: old.hz,
                orientation: old.orientation,
            },
            x,
            y,
        }],
        timeout,
    )
}

/// Preview moving the Windows primary display.
///
/// All existing screen positions are translated together so that the selected
/// display moves to (0, 0) without destroying their relative arrangement.
pub fn set_primary(device_name: &str, timeout: Duration) -> Result<PendingChange, String> {
    let displays = enumerate()?;
    let primary = displays
        .iter()
        .find(|d| d.device_name == device_name)
        .ok_or_else(|| format!("Ekran bulunamadı: {device_name}"))?;
    let origin = (primary.x, primary.y);
    let changes =
        displays
            .into_iter()
            .map(|old| {
                Ok(DisplayChange {
                    device_name: old.device_name,
                    mode: Mode {
                        width: old.width,
                        height: old.height,
                        hz: old.hz,
                        orientation: old.orientation,
                    },
                    x: old.x.checked_sub(origin.0).ok_or_else(|| {
                        "Ekran konumu taşarken ana ekran değiştirilemez.".to_string()
                    })?,
                    y: old.y.checked_sub(origin.1).ok_or_else(|| {
                        "Ekran konumu taşarken ana ekran değiştirilemez.".to_string()
                    })?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
    apply_internal(&changes, Some(device_name), timeout)
}

impl PendingChange {
    /// Persist the preview once the user explicitly confirms it.
    pub fn confirm(&mut self) -> Result<(), String> {
        let mut state = lock(&self.inner);
        if state.state != State::Pending {
            return Err("Bu ekran değişikliği artık beklemede değil.".into());
        }
        if Instant::now() >= state.deadline {
            complete_rollback(&mut state, true)?;
            return Err("Ekran ayarı onay süresi doldu; önceki ayarlar geri yüklendi.".into());
        }
        if let Err(error) = verify_current(&state.requested) {
            let rollback = complete_rollback(&mut state, false);
            return Err(format!(
                "{error}; geri alma: {}",
                rollback.err().unwrap_or_else(|| "tamamlandı".into())
            ));
        }
        if let Err(error) = persist_requested(&state.requested) {
            let persistent_rollback = restore_persistent(&state.before);
            let dynamic_rollback = complete_rollback(&mut state, false);
            return Err(format!(
                "Ekran ayarları kalıcılaştırılamadı: {error}; kayıt defteri geri alma: {}; ekran geri alma: {}",
                persistent_rollback.err().unwrap_or_else(|| "tamamlandı".into()),
                dynamic_rollback.err().unwrap_or_else(|| "tamamlandı".into())
            ));
        }
        state.state = State::Confirmed;
        CHANGE_IN_PROGRESS.store(false, Ordering::Release);
        let _ = self.wake_watchdog.send(());
        Ok(())
    }

    /// Explicitly revert a preview before its timeout.
    pub fn revert(&mut self) -> Result<(), String> {
        let mut state = lock(&self.inner);
        let result = complete_rollback(&mut state, false);
        if result.is_ok() {let _ = self.wake_watchdog.send(());}
        result
    }

    pub fn is_pending(&self) -> bool {
        lock(&self.inner).state == State::Pending
    }

    pub fn seconds_left(&self) -> u64 {
        let state = lock(&self.inner);
        if state.state != State::Pending {
            return 0;
        }
        state
            .deadline
            .saturating_duration_since(Instant::now())
            .as_secs()
    }
}

impl Drop for PendingChange {
    fn drop(&mut self) {
        let _ = self.revert();
    }
}
