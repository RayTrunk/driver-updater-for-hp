//! Lesende WMI-Abfragen.

use anyhow::Context;
use std::time::Duration;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoInitializeSecurity,
    CoSetProxyBlanket, EOAC_NONE, RPC_C_AUTHN_LEVEL_PKT_PRIVACY, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::{VARIANT, VT_BSTR};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WBEM_E_INVALID_NAMESPACE, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WbemLocator,
};
use windows::core::{BSTR, HSTRING, IUnknown, Interface};

const QUERY_TIMEOUT_MS: i32 = 30_000;
const TOTAL_TIMEOUT: Duration = Duration::from_secs(90);

/// Manche WMI-Aufrufe kennen kein Zeitlimit. Bei einem gestörten Dienst bleibt der Faden
/// zurück und endet mit dem Programm.
pub fn limited<T: Send + 'static>(
    action: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> anyhow::Result<T> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || sender.send(action()).ok());
    receiver
        .recv_timeout(TOTAL_TIMEOUT)
        .unwrap_or_else(|_| fail!("Windows (WMI) antwortet nicht", "Windows (WMI) does not respond"))
}

fn protect(proxy: &IUnknown) -> windows::core::Result<()> {
    unsafe {
        CoSetProxyBlanket(
            proxy,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            None,
            // BitLocker und TPM verlangen verschlüsselte Aufrufe.
            RPC_C_AUTHN_LEVEL_PKT_PRIVACY,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
    }
}

/// `None`, wenn es den Namensraum auf diesem Windows nicht gibt.
pub fn connect(namespace: &str) -> anyhow::Result<Option<IWbemServices>> {
    unsafe {
        // Schon initialisiert ist kein Fehler, sonst scheitert der nächste Aufruf.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        // Ohne diese Vorgabe lädt Windows den BitLocker-Anbieter nicht (0x80041013). Gilt für
        // den ganzen Prozess und nur einmal, ein zweiter Aufruf scheitert folgenlos.
        let _ = CoInitializeSecurity(
            None,
            -1,
            None,
            None,
            RPC_C_AUTHN_LEVEL_PKT_PRIVACY,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
            None,
        );
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let none = BSTR::new();
        match locator.ConnectServer(&namespace.into(), &none, &none, &none, 0, &none, None) {
            Ok(services) => {
                protect(&services.cast()?)?;
                Ok(Some(services))
            }
            Err(e) if e.code().0 == WBEM_E_INVALID_NAMESPACE.0 => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}

pub fn query(services: &IWbemServices, wql: &str) -> anyhow::Result<Vec<IWbemClassObject>> {
    let mut found = Vec::new();
    unsafe {
        let flags = WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY;
        let rows = services.ExecQuery(&"WQL".into(), &wql.into(), flags, None)?;
        protect(&rows.cast()?)?;
        loop {
            let (mut row, mut count) = ([None], 0);
            let status = rows.Next(QUERY_TIMEOUT_MS, &mut row, &mut count);
            status.ok()?;
            match row[0].take() {
                Some(object) => found.push(object),
                // 1 heißt „keine weiteren Zeilen“, andere positive Codes sind etwa ein Zeitablauf.
                None if status.0 == 1 => return Ok(found),
                None => fail!("Abfrage unvollständig (0x{:08X})", "query incomplete (0x{:08X})", status.0),
            }
        }
    }
}

pub fn property(object: &IWbemClassObject, name: &str) -> anyhow::Result<VARIANT> {
    let mut value = VARIANT::default();
    unsafe { object.Get(&HSTRING::from(name), 0, &mut value, None, None) }.with_context(|| t!("{name} fehlt", "{name} missing"))?;
    Ok(value)
}

pub fn number(object: &IWbemClassObject, name: &str) -> anyhow::Result<i32> {
    i32::try_from(&property(object, name)?).with_context(|| t!("{name} ist keine Zahl", "{name} is not a number"))
}

pub fn text(object: &IWbemClassObject, name: &str) -> anyhow::Result<String> {
    let value = property(object, name)?;
    unsafe {
        let inner = &value.Anonymous.Anonymous;
        if inner.vt != VT_BSTR {
            fail!("{name} ist kein Text", "{name} is not text");
        }
        Ok(String::from_utf16_lossy(&inner.Anonymous.bstrVal))
    }
}
