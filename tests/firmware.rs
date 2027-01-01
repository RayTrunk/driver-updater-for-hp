use drivercli::catalog::{
    BiosDetail, bios_package, driver_packages, fetch_catalog, firmware_packages, parse_catalog,
};
use drivercli::firmware::{BiosState, bios_state, flash_command, flash_result, prepare_bios};
use drivercli::outcome::DriverResult::*;
use drivercli::runner::{RunResult, process_exists, run_uninterrupted};
use std::path::Path;
use std::time::Duration;

const FIXTURE: &str = include_str!("fixtures/catalog.xml");

fn v70(version: &str) -> BiosDetail {
    BiosDetail { family: "V70".into(), version: version.into() }
}

#[test]
fn bios_und_firmware_stehen_getrennt_von_treibern() {
    let alle = parse_catalog(FIXTURE).unwrap();
    let bios = bios_package(&alle).unwrap();
    assert_eq!(bios.bios.as_ref().unwrap().family, "V70");
    assert!(bios.silent_install.contains("HpFirmwareUpdRec.exe"));
    let firmware = firmware_packages(&alle);
    assert!(firmware.iter().any(|p| p.name.contains("TPM")));
    assert!(firmware.iter().any(|p| p.name.contains("Dock")));
    assert!(firmware.iter().all(|p| p.id != bios.id));
    let id = bios.id.clone();
    assert!(driver_packages(alle).iter().all(|p| p.id != id && !p.name.contains("Firmware")));
}

#[test]
fn bios_version_vergleichen() {
    let stand = |i: &str| bios_state(i, &v70("01.14.02"));
    assert_eq!(stand("V70 Ver. 01.13.09").unwrap(), BiosState::Outdated);
    assert_eq!(stand("V70 Ver. 01.14.02").unwrap(), BiosState::Current);
    assert_eq!(stand("V70 Ver. 01.15.00").unwrap(), BiosState::Current, "nie zurückstufen");
    for falsch in ["U23 Ver. 01.01.01", "A.M0", "", "V70 Ver. ", "V70 Ver. 1.x"] {
        assert!(stand(falsch).is_err(), "{falsch}");
    }
    assert!(bios_state("V70 Ver. 01.13.09", &v70("")).is_err());
}

#[test]
fn nur_der_bekannte_stille_aufruf() {
    let (exe, args) = flash_command(r#""HpFirmwareUpdRec.exe"  -s -b -r"#).unwrap();
    assert_eq!(exe, "HpFirmwareUpdRec.exe");
    assert_eq!(args, ["-s", "-b", "-r"]);
    for falsch in [
        "HPUP.exe silent",
        r#""HpFirmwareUpdRec.exe" -s -b"#,    // würde neu starten
        r#""HpFirmwareUpdRec.exe" -b -r"#,    // würde fragen
        r#""HpFirmwareUpdRec.exe" -s -r -a"#, // würde zurückstufen
        r#""..\HpFirmwareUpdRec.exe" -s -r"#,
        "",
    ] {
        assert!(flash_command(falsch).is_err(), "{falsch}");
    }
}

#[test]
fn exitcodes_des_bios_werkzeugs() {
    assert_eq!(flash_result(RunResult::Exited(3010)), InstalledRebootRequired);
    assert_eq!(flash_result(RunResult::Exited(282)), NotNeeded);
    assert_eq!(flash_result(RunResult::Exited(273)), NotNeeded);
    for code in [0, 128, 259, 290, 1602, 3011, 3012] {
        assert!(matches!(flash_result(RunResult::Exited(code)), Failed(_)), "{code}");
    }
    let Failed(text) = flash_result(RunResult::Exited(128)) else { panic!() };
    assert!(text.contains("--password-file"), "{text}");
    let Failed(text) = flash_result(RunResult::TimedOut) else { panic!() };
    assert!(text.contains("nicht ausschalten"), "{text}");
}

/// Lädt rund 20 MB von HP, startet das Update aber nicht.
#[test]
#[ignore = "braucht Internet"]
fn echtes_bios_paket_vorbereiten() {
    let alle = fetch_catalog("8AC9", &"win11-25H2".parse().unwrap()).unwrap().packages;
    let paket = bios_package(&alle).unwrap();
    assert_eq!(paket.bios.as_ref().unwrap().family, "U23");
    let work = tempfile::tempdir().unwrap();
    let (exe, args) = prepare_bios(paket, work.path()).unwrap();
    assert!(exe.is_file());
    assert_eq!(args, ["-s", "-b", "-r"]);
    let images = std::fs::read_dir(exe.parent().unwrap()).unwrap().flatten();
    assert_eq!(images.filter(|f| f.path().extension().is_some_and(|e| e.eq_ignore_ascii_case("bin"))).count(), 1);
}

#[test]
fn laufenden_prozess_erkennen() {
    let selbst = std::env::current_exe().unwrap();
    let name = selbst.file_name().unwrap().to_str().unwrap().to_uppercase();
    assert!(process_exists(&["gibt-es-nicht.exe", &name]).unwrap());
    assert!(!process_exists(&["gibt-es-nicht.exe"]).unwrap());
}

#[test]
fn bios_werkzeug_wird_nie_abgebrochen() {
    let dir = tempfile::tempdir().unwrap();
    let marke = dir.path().join("fertig.txt");
    let bat = dir.path().join("t.cmd");
    std::fs::write(&bat, format!("@ping -n 4 127.0.0.1 >nul\r\n@echo x>{}\r\n", marke.display())).unwrap();
    let cmd = Path::new(r"C:\Windows\System32\cmd.exe");
    let r = run_uninterrupted(cmd, &["/c".into(), bat.into()], Duration::from_millis(500)).unwrap();
    assert_eq!(r, RunResult::TimedOut);
    assert!(!marke.exists());
    std::thread::sleep(Duration::from_secs(5));
    assert!(marke.exists(), "Programm wurde beendet");
    let r = run_uninterrupted(cmd, &["/c".into(), "exit 9".into()], Duration::from_secs(20)).unwrap();
    assert_eq!(r, RunResult::Exited(9));
}
