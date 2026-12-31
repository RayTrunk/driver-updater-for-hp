//! BitLocker-Zustand des Windows-Laufwerks über WMI. `manage-bde` taugt dafür nicht:
//! Es meldet ohne Schutz denselben Code wie bei einem Fehler.

use crate::system::windows_dir;
use crate::wmi::{connect, limited, number, property, query, text};
use anyhow::Context;
use std::fmt;
use windows::Win32::System::Ole::{SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound};
use windows::Win32::System::Variant::{VARIANT, VT_ARRAY, VT_BSTR};
use windows::Win32::System::Wmi::{IWbemClassObject, IWbemServices, WBEM_FLAG_RETURN_WBEM_COMPLETE};
use windows::core::{BSTR, HSTRING};

const NAMESPACE: &str = r"ROOT\CIMV2\Security\MicrosoftVolumeEncryption";
const CLASS: &str = "Win32_EncryptableVolume";
/// Schutzart „numerisches Kennwort“, also der 48-stellige Wiederherstellungsschlüssel
const RECOVERY_PASSWORD: i32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BitLocker {
    /// Nicht verschlüsselt oder auf diesem Windows nicht vorhanden
    Off,
    /// Verschlüsselt, der Schutz ist aber ausgesetzt oder noch nicht aktiv
    Suspended,
    /// Nur die Kennungen, der Schlüssel selbst wird nie gelesen
    On { recovery_ids: Vec<String> },
}

impl fmt::Display for BitLocker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BitLocker::Off => write!(f, "{}", t!("nicht aktiv", "not active")),
            BitLocker::Suspended => write!(f, "{}", t!("verschlüsselt, Schutz ausgesetzt", "encrypted, protection suspended")),
            BitLocker::On { recovery_ids } if recovery_ids.is_empty() => {
                write!(f, "{}", t!("aktiv, KEIN Wiederherstellungsschlüssel eingerichtet", "active, NO recovery key set up"))
            }
            BitLocker::On { recovery_ids } => {
                write!(f, "{}", t!("aktiv, Kennung des Wiederherstellungsschlüssels: {}", "active, recovery key ID: {}", recovery_ids.join(", ")))
            }
        }
    }
}

/// Ohne Wiederherstellungsschlüssel wären die Daten nach einem Problem verloren.
pub fn require_recovery_key(state: &BitLocker) -> anyhow::Result<()> {
    match state {
        BitLocker::On { recovery_ids } if recovery_ids.is_empty() => fail!(
            "BitLocker ist aktiv, aber ohne Wiederherstellungsschlüssel. BIOS-Update nicht gestartet", "BitLocker is active but has no recovery key. BIOS update not started"
        ),
        _ => Ok(()),
    }
}

fn windows_volume(services: &IWbemServices) -> anyhow::Result<IWbemClassObject> {
    let windows = windows_dir()?;
    let drive = windows.to_str().and_then(|p| p.get(..2)).with_context(|| t!("Windows-Laufwerk unbekannt", "Windows drive unknown"))?;
    query(services, &format!("SELECT * FROM {CLASS} WHERE DriveLetter = '{drive}'"))?
        .pop()
        .with_context(|| t!("Laufwerk {drive} nicht gefunden", "Drive {drive} not found"))
}

fn recovery_ids(services: &IWbemServices, volume: &IWbemClassObject) -> anyhow::Result<Vec<String>> {
    const METHOD: &str = "GetKeyProtectors";
    let path = text(volume, "__PATH")?.into();
    unsafe {
        let mut class = None;
        services.GetObject(&CLASS.into(), WBEM_FLAG_RETURN_WBEM_COMPLETE, None, Some(&mut class), None)?;
        let (mut input, mut output) = (None, None);
        class.with_context(|| t!("Klasse fehlt", "class missing"))?.GetMethod(&HSTRING::from(METHOD), 0, &mut input, &mut output)?;
        let input = input.with_context(|| t!("Parameter fehlen", "parameters missing"))?.SpawnInstance(0)?;
        input.Put(&HSTRING::from("KeyProtectorType"), 0, &VARIANT::from(RECOVERY_PASSWORD), 0)?;
        let mut result = None;
        let flags = WBEM_FLAG_RETURN_WBEM_COMPLETE;
        services.ExecMethod(&path, &METHOD.into(), flags, None, &input, Some(&mut result), None)?;
        let result = result.with_context(|| t!("keine Antwort", "no response"))?;
        let code = number(&result, "ReturnValue")?;
        if code != 0 {
            fail!("{METHOD} meldet 0x{code:08X}", "{METHOD} reports 0x{code:08X}");
        }
        strings(&property(&result, "VolumeKeyProtectorID")?)
    }
}

/// Leer, wenn der Wert keine Liste ist: WMI liefert ohne Treffer auch NULL.
fn strings(value: &VARIANT) -> anyhow::Result<Vec<String>> {
    unsafe {
        let inner = &value.Anonymous.Anonymous;
        if inner.vt.0 != VT_ARRAY.0 | VT_BSTR.0 || inner.Anonymous.parray.is_null() {
            return Ok(Vec::new());
        }
        let array = inner.Anonymous.parray;
        (SafeArrayGetLBound(array, 1)?..=SafeArrayGetUBound(array, 1)?)
            .map(|i| {
                let mut text = BSTR::new();
                SafeArrayGetElement(array, &i, (&raw mut text).cast())?;
                Ok(String::from_utf16_lossy(&text))
            })
            .collect()
    }
}

fn read() -> anyhow::Result<BitLocker> {
    let Some(services) = connect(NAMESPACE)? else { return Ok(BitLocker::Off) };
    let volume = windows_volume(&services)?;
    match (number(&volume, "ProtectionStatus")?, number(&volume, "ConversionStatus")?) {
        (1, _) => Ok(BitLocker::On { recovery_ids: recovery_ids(&services, &volume)? }),
        (0, 0) => Ok(BitLocker::Off),
        (0, _) => Ok(BitLocker::Suspended),
        (status, _) => fail!("unbekannter Schutzstatus {status}", "unknown protection status {status}"),
    }
}

/// Braucht Adminrechte.
pub fn read_bitlocker() -> anyhow::Result<BitLocker> {
    limited(read).with_context(|| t!("BitLocker-Zustand nicht lesbar", "BitLocker status not readable"))
}

/// Kennungen auch ohne aktiven Schutz, damit sich der Abfrageweg überall testen lässt.
#[doc(hidden)]
pub fn read_recovery_ids() -> anyhow::Result<Vec<String>> {
    let services = connect(NAMESPACE)?.with_context(|| t!("BitLocker nicht vorhanden", "BitLocker not available"))?;
    recovery_ids(&services, &windows_volume(&services)?)
}
