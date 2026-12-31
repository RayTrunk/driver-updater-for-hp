use drivercli::bitlocker::{BitLocker, read_bitlocker, read_recovery_ids, require_recovery_key};

#[test]
fn update_nur_mit_wiederherstellungsschluessel() {
    assert!(require_recovery_key(&BitLocker::Off).is_ok());
    assert!(require_recovery_key(&BitLocker::Suspended).is_ok());
    assert!(require_recovery_key(&BitLocker::On { recovery_ids: vec!["{A}".into()] }).is_ok());
    let e = require_recovery_key(&BitLocker::On { recovery_ids: vec![] }).unwrap_err();
    assert!(e.to_string().contains("Wiederherstellungsschlüssel"), "{e}");
}

#[test]
fn anzeige_nennt_die_kennung() {
    let text = BitLocker::On { recovery_ids: vec!["{A}".into(), "{B}".into()] }.to_string();
    assert!(text.contains("aktiv") && text.contains("{A}, {B}"), "{text}");
    assert!(BitLocker::Suspended.to_string().contains("ausgesetzt"));
}

/// Ohne Adminrechte verweigert Windows die Auskunft, dann muss ein Fehler kommen.
#[test]
fn zustand_dieses_rechners() {
    if drivercli::system::require_admin().is_err() {
        assert!(read_bitlocker().is_err());
        return;
    }
    println!("Zustand: {}", read_bitlocker().unwrap());
    println!("Kennungen: {}", read_recovery_ids().unwrap().len());
}
