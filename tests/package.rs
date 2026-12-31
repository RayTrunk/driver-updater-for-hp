use drivercli::catalog::CatalogPackage;
use drivercli::package::{download, extract, sha256_file, verify_hp_signature};
use drivercli::runner::{RunResult, run};
use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::time::{Duration, Instant};

fn cmd(args: &[&str], limit: Duration) -> RunResult {
    let args: Vec<OsString> = args.iter().map(Into::into).collect();
    run(Path::new(r"C:\Windows\System32\cmd.exe"), &args, limit).unwrap()
}

#[test]
fn exitcode_wird_gemeldet() {
    assert_eq!(cmd(&["/c", "exit 7"], Duration::from_secs(20)), RunResult::Exited(7));
}

#[test]
fn viel_ausgabe_blockiert_nicht() {
    let r = cmd(&["/c", "for /L %i in (1,1,20000) do @echo 0123456789012345678901234567890123456789"],
        Duration::from_secs(60));
    assert_eq!(r, RunResult::Exited(0));
}

#[test]
fn zeitlimit_beendet_auch_kindprozesse() {
    let dir = tempfile::tempdir().unwrap();
    let marke = dir.path().join("lebt.txt");
    // Das Kind würde nach etwa vier Sekunden eine Datei anlegen.
    let kind = format!(
        "start /b cmd /c ping -n 5 127.0.0.1 ^>nul ^& echo x^>{} & ping -n 30 127.0.0.1",
        marke.display()
    );
    let bat = dir.path().join("t.cmd");
    std::fs::write(&bat, format!("@{kind}\r\n")).unwrap();
    let start = Instant::now();
    assert_eq!(cmd(&["/c", bat.to_str().unwrap()], Duration::from_secs(2)), RunResult::TimedOut);
    assert!(start.elapsed() < Duration::from_secs(5));
    std::thread::sleep(Duration::from_secs(5));
    assert!(!marke.exists(), "Kindprozess lief weiter");
}

#[test]
fn fehlendes_programm_ist_fehler() {
    assert!(run(Path::new(r"C:\gibt\es\nicht.exe"), &[], Duration::from_secs(1)).is_err());
}

fn server(kopf_laenge: usize, inhalt: &'static [u8]) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/sp1.exe", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let _ = s.read(&mut [0; 4096]);
            let kopf = format!("HTTP/1.1 200 OK\r\nContent-Length: {kopf_laenge}\r\nConnection: close\r\n\r\n");
            let _ = s.write_all(kopf.as_bytes());
            let _ = s.write_all(inhalt);
        }
    });
    url
}

fn paket(url: String, sha256: &str) -> CatalogPackage {
    CatalogPackage {
        id: "sp1".into(),
        name: "Test".into(),
        category: "Driver - Network".into(),
        version: "1".into(),
        url,
        sha256: Some(sha256.into()),
        size: 5,
        ..Default::default()
    }
}

// SHA-256 von "hallo"
const HALLO: &str = "D3751D33F9CD5049C4AF2B462735457E4D3BAF130BCBB87F389E349FBAEB20B9";

#[test]
fn download_mit_richtiger_pruefsumme() {
    let dir = tempfile::tempdir().unwrap();
    let datei = download(&paket(server(5, b"hallo"), HALLO), dir.path(), None).unwrap();
    assert_eq!(std::fs::read(&datei).unwrap(), b"hallo");
    assert_eq!(sha256_file(&datei).unwrap(), HALLO);
    // Zweiter Aufruf nutzt die vorhandene Datei, der Server ist nicht erreichbar.
    assert!(download(&paket("http://127.0.0.1:1/sp1.exe".into(), HALLO), dir.path(), None).is_ok());
}

#[test]
fn keine_halbe_datei_bleibt_liegen() {
    let falsch = paket(server(5, b"hullo"), HALLO);
    let abgebrochen = paket(server(5000, b"hallo"), HALLO);
    for p in [falsch, abgebrochen] {
        let dir = tempfile::tempdir().unwrap();
        assert!(download(&p, dir.path(), None).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}

#[test]
fn fremde_signatur_wird_abgelehnt() {
    let dir = tempfile::tempdir().unwrap();
    let datei = dir.path().join("x.exe");
    std::fs::write(&datei, b"MZ").unwrap();
    assert!(verify_hp_signature(&datei).is_err());
    // cargo.exe bzw. diese Testdatei: vorhanden, aber nicht von HP signiert
    assert!(verify_hp_signature(&std::env::current_exe().unwrap()).is_err());
    assert!(verify_hp_signature(Path::new(r"C:\Windows\explorer.exe")).is_err());
}

/// Braucht ein echtes SoftPaq: HPDRV_TEST_SOFTPAQ=<Pfad>
#[test]
#[ignore]
fn echtes_softpaq_entpacken() {
    let sp = std::env::var_os("HPDRV_TEST_SOFTPAQ").expect("HPDRV_TEST_SOFTPAQ setzen");
    let dir = tempfile::tempdir().unwrap();
    let ziel = dir.path().join("Treiber für HP");
    verify_hp_signature(Path::new(&sp)).unwrap();
    extract(Path::new(&sp), &ziel, Duration::from_secs(120)).unwrap();
    assert!(std::fs::read_dir(&ziel).unwrap().count() > 0);
}
