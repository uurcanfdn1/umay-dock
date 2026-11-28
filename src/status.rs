use super::*;
use std::sync::{Mutex, OnceLock};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation};

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Network {
    Wifi,
    WifiIdle,
    Ethernet,
    Cellular,
    #[default]
    Disconnected,
}
impl Network {
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Wifi | Self::WifiIdle => "\u{E701}",
            Self::Ethernet => "\u{E839}",
            Self::Cellular => "\u{E870}",
            Self::Disconnected => "\u{E774}",
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Radios {
    wifi: bool,
    bluetooth: Option<bool>,
}

impl Radios {
    fn read() -> windows::core::Result<Self> {
        let mut radios = Self::default();
        let devices = Radio::GetRadiosAsync()?.join()?;
        for device in devices {
            match device.Kind() {
                Ok(RadioKind::WiFi) => radios.wifi = true,
                Ok(RadioKind::Bluetooth) => {
                    let on = device.State().is_ok_and(|state| state == RadioState::On);
                    radios.bluetooth = Some(radios.bluetooth.unwrap_or(false) || on);
                }
                _ => {}
            }
        }
        Ok(radios)
    }

    fn cached() -> Self {
        static START: OnceLock<()> = OnceLock::new();
        static CACHE: Mutex<Radios> = Mutex::new(Radios {
            wifi: false,
            bluetooth: None,
        });
        START.get_or_init(|| {
            let _ = std::thread::Builder::new()
                .name("windows-radios".into())
                .spawn(|| unsafe {
                    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
                    if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                        return;
                    }
                    loop {
                        if let Ok(radios) = Self::read() {
                            *CACHE.lock().unwrap() = radios;
                        }
                        std::thread::sleep(std::time::Duration::from_secs(4));
                    }
                });
        });
        *CACHE.lock().unwrap()
    }
}

fn airplane_mode() -> bool {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // This Windows setting is optional. The default DWORD is read only.
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            windows_sys::core::w!(
                "SYSTEM\\CurrentControlSet\\Control\\RadioManagement\\SystemRadioState"
            ),
            null(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    result == ERROR_SUCCESS && value == 1
}
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Status {
    pub battery: bool,
    pub percent: Option<u8>,
    pub charging: bool,
    pub network: Network,
    pub bluetooth: Option<bool>,
    pub airplane: bool,
}
fn has_battery(ok: bool, flag: u8) -> bool {
    ok && flag != 255 && flag & 128 == 0
}
impl Status {
    pub fn slots(&self) -> hover::StatusSlots {
        hover::StatusSlots {
            battery: self.battery,
            bluetooth: self.bluetooth.is_some(),
            airplane: self.airplane,
        }
    }

    pub fn battery_glyph(&self) -> &'static str {
        let level = self.percent.unwrap_or(0) / 10;
        const BATTERY: [&str; 11] = [
            "\u{E850}", "\u{E851}", "\u{E852}", "\u{E853}", "\u{E854}", "\u{E855}", "\u{E856}",
            "\u{E857}", "\u{E858}", "\u{E859}", "\u{E83F}",
        ];
        const CHARGING: [&str; 10] = [
            "\u{E85A}", "\u{E85B}", "\u{E85C}", "\u{E85D}", "\u{E85E}", "\u{E85F}", "\u{E860}",
            "\u{E861}", "\u{E862}", "\u{E83E}",
        ];
        if self.charging {
            CHARGING[usize::from(level.min(9))]
        } else {
            BATTERY[usize::from(level)]
        }
    }

    pub unsafe fn read() -> Self {
        let mut power: SYSTEM_POWER_STATUS = zeroed();
        let battery = has_battery(GetSystemPowerStatus(&mut power) != 0, power.BatteryFlag);
        let radios = Radios::cached();
        let airplane = airplane_mode();
        let network = (|| -> windows::core::Result<Network> {
            let profile = NetworkInformation::GetInternetConnectionProfile()?;
            if profile.GetNetworkConnectivityLevel()? == NetworkConnectivityLevel::None {
                return Ok(Network::Disconnected);
            }
            if profile.IsWlanConnectionProfile()? {
                Ok(Network::Wifi)
            } else if profile.IsWwanConnectionProfile()? {
                Ok(Network::Cellular)
            } else {
                Ok(Network::Ethernet)
            }
        })()
        .unwrap_or_default();
        Self {
            battery,
            percent: if battery && power.BatteryLifePercent <= 100 {
                Some(power.BatteryLifePercent)
            } else {
                None
            },
            charging: battery && power.BatteryFlag & 8 != 0,
            network: if network == Network::Disconnected && radios.wifi && !airplane {
                Network::WifiIdle
            } else {
                network
            },
            bluetooth: radios.bluetooth,
            airplane,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_or_unknown_battery_never_shows_indicator() {
        assert!(!has_battery(true, 128));
        assert!(!has_battery(true, 255));
        assert!(!has_battery(false, 0));
        assert!(has_battery(true, 0));
        assert!(has_battery(true, 8));
    }
}
