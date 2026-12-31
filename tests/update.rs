use drivercli::package::sha256_file;
use drivercli::update::{
    PUBLIC_KEYS, Version, download_version, in_winget_folder, latest_version, parse_checksum, replace_exe, verify_signature,
    version_from_url,
};
use std::fs;
use std::os::windows::fs::OpenOptionsExt;

fn v(s: &str) -> Version {
    s.parse().unwrap()
}

#[test]
fn versionen_vergleichen() {
    assert!(v("0.10.0") > v("0.9.9"));
    assert!(v("1.0.0") > v("0.99.99"));
    assert_eq!(v("0.5.0").to_string(), "0.5.0");
    for falsch in ["", "1", "1.2", "1.2.3.4", "1.2.x", "1.2.3-beta", "+1.2.3", "v1.2.3", "1.2.3/../x"] {
        assert!(falsch.parse::<Version>().is_err(), "{falsch}");
    }
}

#[test]
fn nur_das_eigene_projekt() {
    let basis = env!("CARGO_PKG_REPOSITORY");
    assert_eq!(version_from_url(&format!("{basis}/releases/tag/v1.2.3")).unwrap(), v("1.2.3"));
    for falsch in [
        format!("{basis}/releases"), // so antwortet GitHub ohne Release
        format!("{basis}-kopie/releases/tag/v9.9.9"),
        "https://example.com/releases/tag/v9.9.9".into(),
        format!("{basis}/releases/tag/v9.9.9?x"),
    ] {
        assert!(version_from_url(&falsch).is_err(), "{falsch}");
    }
}

#[test]
fn pruefsumme_lesen() {
    let summe = "ab".repeat(32);
    assert_eq!(parse_checksum(&format!("{summe}  drivercli.exe\n")).unwrap(), "AB".repeat(32));
    for falsch in ["", "abc  drivercli.exe", "<html>", &"zz".repeat(32)] {
        assert!(parse_checksum(falsch).is_err(), "{falsch}");
    }
}

#[test]
fn ersetzen_und_im_fehlerfall_behalten() {
    let dir = tempfile::tempdir().unwrap();
    let (exe, neu) = (dir.path().join("drivercli.exe"), dir.path().join("geladen.exe"));
    fs::write(&exe, "alt").unwrap();
    fs::write(&neu, "neu").unwrap();
    let summe = sha256_file(&neu).unwrap();
    let inhalt = || fs::read_to_string(&exe).unwrap();
    let reste = || fs::read_dir(dir.path()).unwrap().count();

    assert!(replace_exe(&neu, &"00".repeat(32), &exe).is_err(), "falsche Prüfsumme");
    assert_eq!((inhalt().as_str(), reste()), ("alt", 2));

    // Gesperrt, etwa durch einen Virenscanner
    let gesperrt = fs::OpenOptions::new().read(true).share_mode(1).open(&exe).unwrap();
    assert!(replace_exe(&neu, &summe, &exe).is_err());
    drop(gesperrt);
    assert_eq!((inhalt().as_str(), reste()), ("alt", 2));

    replace_exe(&neu, &summe, &exe).unwrap();
    assert_eq!(inhalt(), "neu");
    assert_eq!(fs::read_to_string(dir.path().join("drivercli.exe.old")).unwrap(), "alt");
    replace_exe(&neu, &summe, &exe).unwrap(); // eine alte .old-Datei stört nicht
    assert_eq!(inhalt(), "neu");
}

#[test]
#[ignore = "braucht Internet"]
fn echtes_release_laden() {
    assert!(latest_version().unwrap() >= v("0.4.0"));
    let dir = tempfile::tempdir().unwrap();
    // Ältere Releases sind nicht signiert und dürfen nicht mehr angenommen werden.
    let e = download_version(v("0.5.2"), dir.path(), PUBLIC_KEYS).unwrap_err();
    assert!(format!("{e:#}").contains("Signatur"), "{e:#}");
    assert!(download_version(v("0.0.1"), dir.path(), PUBLIC_KEYS).is_err(), "gibt es nicht");
}

fn unterschreiben(datei: &[u8]) -> (String, String) {
    let paar = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap();
    let signatur = minisign::sign(None, &paar.sk, datei, Some("drivercli"), None).unwrap();
    (paar.pk.to_base64(), signatur.into_string())
}

#[test]
fn eingebaute_schluessel_sind_lesbar() {
    assert!(!PUBLIC_KEYS.is_empty());
    assert!(PUBLIC_KEYS.iter().all(|k| minisign_verify::PublicKey::from_base64(k).is_ok()));
}

#[test]
fn nur_unterschriebene_dateien() {
    let (schluessel, signatur) = unterschreiben(b"echt");
    let (fremd, fremde_signatur) = unterschreiben(b"echt");
    assert!(verify_signature(b"echt", &signatur, &[&schluessel]).is_ok());
    assert!(verify_signature(b"echt", &signatur, &[&fremd, &schluessel]).is_ok(), "zweiter Schlüssel");
    assert!(verify_signature(b"falsch", &signatur, &[&schluessel]).is_err(), "veränderte Datei");
    assert!(verify_signature(b"echt", &fremde_signatur, &[&schluessel]).is_err(), "fremder Schlüssel");
    assert!(verify_signature(b"echt", &signatur, &[]).is_err(), "ohne Schlüssel nie gültig");
    assert!(verify_signature(b"echt", "", &[&schluessel]).is_err());
    assert!(verify_signature(b"echt", "<html>", &[&schluessel]).is_err());
    assert!(verify_signature(b"echt", &signatur, &["kaputt"]).is_err());
}

/// Mit dem Werkzeug aus sign.ps1 erzeugt: DRIVERCLI_TEST_SIGNED zeigt auf einen Ordner mit
/// `datei`, `datei.minisig` und `key.pub`.
#[test]
#[ignore = "braucht DRIVERCLI_TEST_SIGNED"]
fn signatur_von_rsign() {
    let dir = std::path::PathBuf::from(std::env::var("DRIVERCLI_TEST_SIGNED").unwrap());
    let text = |n: &str| fs::read_to_string(dir.join(n)).unwrap();
    let schluessel = text("key.pub").lines().last().unwrap().trim().to_string();
    verify_signature(&fs::read(dir.join("datei")).unwrap(), &text("datei.minisig"), &[&schluessel]).unwrap();
}

#[test]
fn winget_installation_erkennen() {
    for ja in [
        r"C:\Users\a\AppData\Local\Microsoft\WinGet\Packages\RayTrunk.drivercli_Source\drivercli.exe",
        r"C:\Users\a\AppData\Local\Microsoft\WinGet\Links\drivercli.exe",
        r"\\?\C:\Program Files\winget\packages\RayTrunk.drivercli\drivercli.exe",
    ] {
        assert!(in_winget_folder(ja.as_ref()), "{ja}");
    }
    for nein in [r"C:\temp\drivercli.exe", r"C:\winget\drivercli.exe", r"C:\Packages\WinGet\drivercli.exe"] {
        assert!(!in_winget_folder(nein.as_ref()), "{nein}");
    }
}
