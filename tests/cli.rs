use drivercli::outcome::{AppError, DriverResult::*, overall_exit_code};
use drivercli::system::{OsId, RunLock, SystemInfo, UntilReboot, WorkDir, owned_by_admin, read_system, remove_leftovers};
use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::process::Command;
use std::time::Duration;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

fn system(manufacturer: &str) -> SystemInfo {
    SystemInfo {
        manufacturer: manufacturer.into(),
        model: "Modell".into(),
        platform_id: "8b41".into(),
        os: "win11-25H2".parse().unwrap(),
        computer_name: None,
        bios_version: None,
    }
}

#[test]
fn gesamtcode() {
    assert_eq!(overall_exit_code(&[]), 0);
    assert_eq!(overall_exit_code(&[Installed, NotNeeded]), 0);
    assert_eq!(overall_exit_code(&[Installed, InstalledRebootRequired]), 3010);
    assert_eq!(overall_exit_code(&[InstalledRebootRequired, Failed("x".into())]), 1);
}

#[test]
fn fehlercodes() {
    assert_eq!(AppError::NotHp("x".into()).exit_code(), 3);
    assert_eq!(AppError::UnknownPlatform("x".into()).exit_code(), 3);
    assert_eq!(AppError::Source("x".into()).exit_code(), 4);
    assert_eq!(AppError::AlreadyRunning.exit_code(), 5);
    assert_eq!(AppError::NotAdmin.exit_code(), 6);
}

#[test]
fn windows_version_lesen() {
    assert_eq!("win11-24H2".parse::<OsId>().unwrap().to_string(), "win11-24H2");
    assert_eq!("WIN10-22h2".parse::<OsId>().unwrap().to_string(), "win10-22H2");
    for falsch in ["11", "win11", "win12-24H2", "win11-", r"win11-..\x"] {
        assert!(falsch.parse::<OsId>().is_err(), "{falsch}");
    }
}

#[test]
fn nur_hp() {
    assert!(system("HP").require_hp().is_ok());
    assert!(system("Hewlett-Packard").require_hp().is_ok());
    let e = system("Micro-Star International Co., Ltd.").require_hp().unwrap_err();
    assert_eq!(e.exit_code(), 3);
}

#[test]
fn sperre_verhindert_zweiten_lauf() {
    let dir = tempfile::tempdir().unwrap();
    let datei = dir.path().join("run.lock");
    let erste = RunLock::at(&datei).unwrap();
    let e = RunLock::at(&datei).unwrap_err();
    assert_eq!(e.downcast_ref::<AppError>().unwrap().exit_code(), 5);
    drop(erste);
    assert!(RunLock::at(&datei).is_ok());
}

#[test]
fn rechner_lesen() {
    let s = read_system().unwrap();
    assert!(!s.manufacturer.is_empty());
    assert!(!s.platform_id.is_empty());
}

#[test]
fn aufruf_zeigt_version_autor_und_lizenz() {
    let exe = env!("CARGO_BIN_EXE_drivercli");
    let kopf = format!("drivercli {}\nAutor:  Rainer Trunk\nLizenz: MIT\nInoffizielles Projekt, nicht mit HP Inc. verbunden.\n", env!("CARGO_PKG_VERSION"));
    let ohne = Command::new(exe).args(["--lang", "de"]).output().unwrap();
    let text = String::from_utf8_lossy(&ohne.stderr).replace("\r\n", "\n");
    assert!(text.starts_with(&kopf), "{text}");
    assert!(text.contains("install"), "{text}");
    let hilfe = Command::new(exe).args(["--help", "--lang", "de"]).output().unwrap();
    let text = String::from_utf8_lossy(&hilfe.stdout).replace("\r\n", "\n");
    assert!(text.starts_with(&kopf), "{text}");
}

fn aufruf(args: &[&str]) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_drivercli")).args(args).args(["--lang", "de"]).output().unwrap();
    (o.status.code(), String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned())
}

#[test]
fn bios_ist_nicht_mit_treibern_kombinierbar() {
    for args in [
        &["install", "--flash-bios"][..],
        &["install", "firmware"],
        &["firmware", "install"],
        &["firmware", "--flash-bios", "--source", "x"],
        &["scan", "--flash-bios"],
        &["--flash-bios"],
        &["firmware", "--password-file", "x"],
    ] {
        assert_eq!(aufruf(args).0, Some(2), "{args:?}");
    }
    let (code, hilfe) = aufruf(&["firmware", "--help"]);
    assert_eq!(code, Some(0));
    assert!(hilfe.contains("WARNUNG: BIOS-UPDATE") && hilfe.contains("--flash-bios"), "{hilfe}");
    let (_, hilfe) = aufruf(&["install", "--help"]);
    assert!(!hilfe.contains("bios"), "{hilfe}");
}

#[test]
fn reste_abgebrochener_laeufe() {
    let temp = tempfile::tempdir().unwrap();
    let ordner = |name: &str, sperre: bool| {
        let p = temp.path().join(name);
        fs::create_dir_all(p.join("hp")).unwrap();
        fs::write(p.join(r"hp\gross.bin"), "x").unwrap();
        if sperre {
            fs::write(p.join(".lock"), "").unwrap();
        }
        p
    };
    let verwaist = ordner("drivercli-1", true);
    let benutzt = ordner("drivercli-2", true);
    let alt = ordner("drivercli-3", false); // von Version 0.1
    let fremd = ordner("anderes", true);
    assert_eq!(remove_leftovers(temp.path(), Duration::ZERO, |_| false), 0, "fremder Besitzer");
    let datei = fs::OpenOptions::new().write(true).share_mode(0).open(benutzt.join(".lock")).unwrap();
    assert_eq!(remove_leftovers(temp.path(), Duration::from_secs(3600), |_| true), 1);
    assert!(!verwaist.exists() && benutzt.exists() && alt.exists() && fremd.exists());
    assert_eq!(remove_leftovers(temp.path(), Duration::ZERO, |_| true), 1);
    assert!(!alt.exists() && benutzt.join(r"hp\gross.bin").exists() && fremd.exists());
    drop(datei);
    assert_eq!(remove_leftovers(temp.path(), Duration::ZERO, |_| true), 1);
    assert!(!benutzt.exists());
}

/// Legt C:\Windows\drivercli\lock an.
#[test]
#[ignore = "braucht Adminrechte"]
fn echte_sperre() {
    let erste = RunLock::acquire().unwrap();
    assert!(RunLock::acquire().is_err());
    drop(erste);
    RunLock::acquire().unwrap();
}

#[test]
fn merker_bis_zum_neustart() {
    // Im Benutzerzweig, damit der Test den echten Merker nicht berührt.
    let merker = UntilReboot { root: HKEY_CURRENT_USER, key: r"Software\drivercli-test-merker" };
    assert!(!merker.is_set());
    merker.set().unwrap();
    merker.set().unwrap();
    assert!(merker.is_set());
    merker.clear().unwrap();
    assert!(!merker.is_set());
}

#[test]
fn arbeitsordner_wird_geloescht_oder_behalten() {
    let w = WorkDir::create().unwrap();
    let p = w.path().to_path_buf();
    fs::write(p.join("a.txt"), "x").unwrap();
    assert!(fs::OpenOptions::new().write(true).open(p.join(".lock")).is_err(), "gesperrt");
    if drivercli::system::require_admin().is_ok() {
        assert!(owned_by_admin(&p), "eigene Ordner müssen erkannt werden");
    }
    w.remove().unwrap();
    assert!(!p.exists());
    let w = WorkDir::create().unwrap();
    let p = w.path().to_path_buf();
    w.keep();
    assert!(p.exists() && !p.join(".lock").exists());
    fs::remove_dir_all(p).unwrap();
}

#[test]
fn dateieigenschaften_und_icon() {
    let exe = env!("CARGO_BIN_EXE_drivercli");
    let script = format!(
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Add-Type -AssemblyName System.Drawing; \
         $v=(Get-Item '{exe}').VersionInfo; \
         $v.FileDescription,$v.ProductName,$v.CompanyName,$v.LegalCopyright,$v.FileVersion,$v.ProductVersion,\
         $v.OriginalFilename -join '|'; \
         [Drawing.Icon]::ExtractAssociatedIcon('{exe}').ToBitmap().GetPixel(16,12).B -gt 150"
    );
    let o = Command::new("powershell.exe").args(["-NoProfile", "-Command", &script]).output().unwrap();
    let v = env!("CARGO_PKG_VERSION");
    let text = String::from_utf8_lossy(&o.stdout).into_owned();
    let mut zeilen = text.lines();
    assert_eq!(
        zeilen.next().unwrap().trim_start_matches('\u{feff}'),
        format!(
            "Treiber für HP-Geräte installieren (inoffiziell)|driver-updater-for-hp|Rainer Trunk|© 2026 Rainer Trunk, MIT-Lizenz|{v}|{v}|drivercli.exe"
        )
    );
    assert_eq!(zeilen.next(), Some("True"), "der blaue Pfeil des Logos");
}

#[test]
fn programm_exitcodes() {
    let exe = env!("CARGO_BIN_EXE_drivercli");
    let ohne = Command::new(exe).args(["--lang", "de"]).output().unwrap();
    assert_eq!(ohne.status.code(), Some(2));
    let info = Command::new(exe).arg("info").output().unwrap();
    assert_eq!(info.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&info.stdout).contains("Platform-ID"));
}
