//! Geräte über SetupAPI. Die Ausgabe von pnputil ist übersetzt und dafür ungeeignet.

use crate::inf::{Date, parse_version};
use time::OffsetDateTime;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_ALLCLASSES, DIGCF_PRESENT, HDEVINFO, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDevicePropertyW,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_Class, DEVPKEY_Device_CompatibleIds, DEVPKEY_Device_DeviceDesc,
    DEVPKEY_Device_DriverDate, DEVPKEY_Device_MatchingDeviceId,
    DEVPKEY_Device_DriverProvider, DEVPKEY_Device_DriverVersion, DEVPKEY_Device_FriendlyName,
    DEVPKEY_Device_HardwareIds, DEVPROPTYPE,
};
use windows::Win32::Foundation::DEVPROPKEY;
use windows::core::PCWSTR;

#[derive(Debug, Clone)]
pub struct Device {
    pub name: String,
    /// Leer, solange kein Treiber installiert ist
    pub class: String,
    /// Hardware- und kompatible IDs in Großbuchstaben
    pub ids: Vec<String>,
    pub installed: Option<InstalledDriver>,
}

#[derive(Debug, Clone)]
pub struct InstalledDriver {
    pub provider: String,
    pub date: Date,
    pub version: [u16; 4],
    /// Geräte-ID, über die der Treiber gewählt wurde
    pub matching_id: String,
}

struct DeviceSet(HDEVINFO);

impl Drop for DeviceSet {
    fn drop(&mut self) {
        unsafe { SetupDiDestroyDeviceInfoList(self.0) }.ok();
    }
}

impl DeviceSet {
    fn property(&self, device: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<Vec<u8>> {
        let mut kind = DEVPROPTYPE::default();
        let mut size = 0;
        unsafe {
            // Der erste Aufruf scheitert absichtlich und liefert die Größe.
            let _ = SetupDiGetDevicePropertyW(self.0, device, key, &mut kind, None, Some(&mut size), 0);
            if size == 0 {
                return None;
            }
            let mut buf = vec![0; size as usize];
            SetupDiGetDevicePropertyW(self.0, device, key, &mut kind, Some(&mut buf), None, 0).ok()?;
            Some(buf)
        }
    }

    /// Eine oder mehrere nullterminierte Zeichenketten
    fn strings(&self, device: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Vec<String> {
        let bytes = self.property(device, key).unwrap_or_default();
        let wide: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        wide.split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
    }

    fn string(&self, device: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<String> {
        self.strings(device, key).into_iter().next()
    }
}

fn date_from_filetime(bytes: &[u8]) -> Option<Date> {
    let ticks = u64::from_le_bytes(bytes.try_into().ok()?);
    let unix = i64::try_from(ticks / 10_000_000).ok()? - 11_644_473_600;
    let d = OffsetDateTime::from_unix_timestamp(unix).ok()?;
    Some((d.year().try_into().ok()?, d.month().into(), d.day()))
}

/// Alle zurzeit vorhandenen Geräte.
pub fn list_devices() -> anyhow::Result<Vec<Device>> {
    let set = DeviceSet(unsafe {
        SetupDiGetClassDevsW(None, PCWSTR::null(), None, DIGCF_ALLCLASSES | DIGCF_PRESENT)
    }?);
    let mut devices = Vec::new();
    let mut data = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
    while unsafe { SetupDiEnumDeviceInfo(set.0, devices.len() as u32, &mut data) }.is_ok() {
        let mut ids = set.strings(&data, &DEVPKEY_Device_HardwareIds);
        ids.extend(set.strings(&data, &DEVPKEY_Device_CompatibleIds));
        let installed = set.string(&data, &DEVPKEY_Device_DriverVersion).map(|version| InstalledDriver {
            provider: set.string(&data, &DEVPKEY_Device_DriverProvider).unwrap_or_default(),
            date: set
                .property(&data, &DEVPKEY_Device_DriverDate)
                .and_then(|b| date_from_filetime(&b))
                .unwrap_or_default(),
            version: parse_version(&version).unwrap_or_default(),
            matching_id: set
                .string(&data, &DEVPKEY_Device_MatchingDeviceId)
                .unwrap_or_default()
                .to_uppercase(),
        });
        devices.push(Device {
            name: set
                .string(&data, &DEVPKEY_Device_FriendlyName)
                .or_else(|| set.string(&data, &DEVPKEY_Device_DeviceDesc))
                .or_else(|| ids.first().cloned())
                .unwrap_or_else(|| t!("Unbekanntes Gerät", "Unknown device")),
            class: set.string(&data, &DEVPKEY_Device_Class).unwrap_or_default(),
            ids: ids.iter().map(|i| i.to_uppercase()).collect(),
            installed,
        });
    }
    Ok(devices)
}
