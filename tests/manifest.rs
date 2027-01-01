use drivercli::catalog::CatalogPackage;
use drivercli::manifest::{Manifest, build_store, copy_verified, index_package, load, save, store_dir, store_package};
use drivercli::outcome::AppError;
use drivercli::system::{OsId, require_space};
use std::fs;
use std::path::Path;

fn os() -> OsId {
    "win11-25H2".parse().unwrap()
}

fn inf(klasse: &str) -> String {
    format!(
        "[Version]\nClass={klasse}\nProvider=x\nDriverVer=03/15/2026,1.2.3.4\n\
         [Manufacturer]\nx=M,NTamd64\n[M.NTamd64]\na=b,PCI\\VEN_1&DEV_2\n"
    )
}

/// Legt ein Paket an, wie es nach dem Entpacken aussieht, und baut daraus einen Treiberordner.
fn bauen(quelle: &Path) -> Manifest {
    let roh = tempfile::tempdir().unwrap();
    let netz = roh.path().join(r"src\Netz Ü");
    fs::create_dir_all(netz.join("x64")).unwrap();
    fs::create_dir_all(roh.path().join(r"src\fw")).unwrap();
    fs::write(roh.path().join("HPUP.exe"), "setup").unwrap();
    fs::write(netz.join("n.INF"), inf("Net")).unwrap();
    fs::write(netz.join(r"x64\n.sys"), "treiber").unwrap();
    fs::write(netz.join("kaputt.inf"), "[Version]\n").unwrap();
    fs::write(roh.path().join(r"src\fw\f.inf"), inf("Firmware")).unwrap();

    let base = store_dir(quelle, "8B41", &os());
    fs::create_dir_all(&base).unwrap();
    assert!(store_package(roh.path(), &base, "sp1", true).unwrap());
    let (drivers, files) = index_package(&base, "sp1", "Netzwerk", "routine", &mut |_| {}).unwrap();
    let mut m = Manifest::new("8b41", &os());
    m.drivers = drivers;
    m.files = files;
    save(&base, &m).unwrap();
    m
}

#[test]
fn schreiben_laden_kopieren() {
    let dir = tempfile::tempdir().unwrap();
    // Leerzeichen, Umlaut und Backslash am Ende
    let quelle = format!(r"{}\Treiber für HP\", dir.path().display());
    let m = bauen(Path::new(&quelle));
    assert_eq!(m.drivers.len(), 1, "Firmware und kaputte INF gehören nicht hinein");
    assert_eq!(m.drivers[0].inf, r"sp1\src\Netz Ü\n.INF");
    assert!(m.files.iter().all(|f| !f.path.contains("HPUP") && !f.path.contains(r"\fw\")));

    let (base, geladen) = load(Path::new(&quelle), "8b41", &os()).unwrap();
    assert_eq!(geladen, m);
    let ziel = dir.path().join("lokal");
    let lokal = copy_verified(&base, &geladen, &geladen.drivers[0], &ziel).unwrap();
    assert!(lokal.starts_with(&ziel) && lokal.is_file());
    assert_eq!(fs::read(lokal.with_file_name("x64").join("n.sys")).unwrap(), b"treiber");
}

#[test]
fn freigabe_als_unc_pfad() {
    let dir = tempfile::tempdir().unwrap();
    bauen(dir.path());
    let p = dir.path().to_str().unwrap().replacen(':', "$", 1);
    let unc = format!(r"\\localhost\{p}\");
    if !Path::new(&unc).exists() {
        eprintln!("übersprungen: {unc} nicht erreichbar");
        return;
    }
    let (base, m) = load(Path::new(&unc), "8b41", &os()).unwrap();
    let ziel = tempfile::tempdir().unwrap();
    copy_verified(&base, &m, &m.drivers[0], ziel.path()).unwrap();
}

#[test]
fn veraenderte_datei_wird_abgelehnt() {
    let dir = tempfile::tempdir().unwrap();
    let m = bauen(dir.path());
    let base = store_dir(dir.path(), "8b41", &os());
    fs::write(base.join(r"sp1\src\Netz Ü\x64\n.sys"), "manipuliert").unwrap();
    let ziel = tempfile::tempdir().unwrap();
    assert!(copy_verified(&base, &m, &m.drivers[0], ziel.path()).is_err());
}

#[test]
fn pfade_ausserhalb_werden_abgelehnt() {
    for boese in [r"..\x.inf", r"sp1\..\..\x.inf", r"C:\x.inf", r"\x.inf", r"\\srv\x\y.inf", "../x.inf", ""] {
        let dir = tempfile::tempdir().unwrap();
        let gut = bauen(dir.path());
        let base = store_dir(dir.path(), "8b41", &os());
        let mut a = gut.clone();
        a.drivers[0].inf = boese.into();
        let mut b = gut.clone();
        b.files[0].path = boese.into();
        for m in [a, b] {
            save(&base, &m).unwrap();
            let e = load(dir.path(), "8b41", &os()).unwrap_err();
            assert!(matches!(e, AppError::Source(_)), "{boese}: {e}");
        }
    }
}

#[test]
fn fehlende_quelle_und_fehlendes_modell() {
    let dir = tempfile::tempdir().unwrap();
    bauen(dir.path());
    let code = |p: &Path, id: &str, os: &str| load(p, id, &os.parse().unwrap()).unwrap_err().exit_code();
    assert_eq!(code(&dir.path().join("fehlt"), "8b41", "win11-25H2"), 4);
    assert_eq!(code(dir.path(), "ffff", "win11-25H2"), 3);
    let e = load(dir.path(), "8b41", &"win11-24H2".parse().unwrap()).unwrap_err();
    assert_eq!(e.exit_code(), 3);
    assert!(e.to_string().contains("win11-25H2"), "{e}");
    fs::write(store_dir(dir.path(), "8b41", &os()).join("manifest.json"), "{").unwrap();
    assert_eq!(code(dir.path(), "8b41", "win11-25H2"), 4);
}

#[test]
fn leeres_manifest_ist_kein_erfolg() {
    let dir = tempfile::tempdir().unwrap();
    let base = store_dir(dir.path(), "8b41", &os());
    fs::create_dir_all(&base).unwrap();
    save(&base, &Manifest::new("8b41", &os())).unwrap();
    assert_eq!(load(dir.path(), "8b41", &os()).unwrap_err().exit_code(), 4);
}

#[test]
fn gescheitertes_fetch_behaelt_das_gute_manifest() {
    let kaputt = CatalogPackage {
        id: "sp9".into(),
        name: "x".into(),
        category: "Driver - Network".into(),
        version: "1".into(),
        url: "https://127.0.0.1:1/sp9.exe".into(),
        sha256: None, // scheitert ohne Netzzugriff
        size: 1,
        ..Default::default()
    };
    let work = tempfile::tempdir().unwrap();
    let lauf = |out: &Path| {
        build_store("8b41", &os(), std::slice::from_ref(&kaputt), out, work.path(), None, &mut |_| {}).unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let gut = bauen(dir.path());
    assert_eq!(lauf(dir.path()).failures.len(), 1);
    assert_eq!(load(dir.path(), "8b41", &os()).unwrap().1, gut);
    // Ohne Vorgänger stehen die Fehler im Manifest.
    let neu = tempfile::tempdir().unwrap();
    lauf(neu.path());
    assert_eq!(load(neu.path(), "8b41", &os()).unwrap().1.failures.len(), 1);
}

#[test]
fn gleichzeitige_laeufe_ergeben_vollstaendige_pakete() {
    let roh = tempfile::tempdir().unwrap();
    fs::write(roh.path().join("n.inf"), inf("Net")).unwrap();
    for i in 0..150 {
        fs::write(roh.path().join(format!("{i}.sys")), "x").unwrap();
    }
    for _ in 0..5 {
        let base = tempfile::tempdir().unwrap();
        std::thread::scope(|s| {
            for _ in 0..3 {
                s.spawn(|| assert!(store_package(roh.path(), base.path(), "sp1", true).unwrap()));
            }
        });
        assert_eq!(fs::read_dir(base.path().join("sp1")).unwrap().count(), 151);
        assert_eq!(fs::read_dir(base.path()).unwrap().count(), 1, "keine Reste");
    }
}

#[test]
fn paket_ohne_inf() {
    let roh = tempfile::tempdir().unwrap();
    fs::write(roh.path().join("PPM.dll"), "x").unwrap();
    let base = tempfile::tempdir().unwrap();
    assert!(!store_package(roh.path(), base.path(), "sp2", true).unwrap());
    assert_eq!(fs::read_dir(base.path()).unwrap().count(), 0);
}

/// HPDRV_TEST_EXTRACT=<Ordner mit entpackten SoftPaqs>
#[test]
#[ignore]
fn echte_inf_dateien() {
    let wurzel = std::env::var("HPDRV_TEST_EXTRACT").expect("HPDRV_TEST_EXTRACT setzen");
    let (mut gut, mut ohne_id, mut fehler) = (0, 0, vec![]);
    let mut stapel = vec![std::path::PathBuf::from(wurzel)];
    while let Some(d) = stapel.pop() {
        for e in fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stapel.push(p);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("inf")) {
                match drivercli::inf::parse_inf(&fs::read(&p).unwrap()) {
                    Ok(i) if i.hardware_ids.is_empty() => {
                        ohne_id += 1;
                        println!("ohne ID: {}", p.display());
                    }
                    Ok(_) => gut += 1,
                    Err(e) => fehler.push(format!("{}: {e}", p.display())),
                }
            }
        }
    }
    println!("gelesen {gut}, ohne ID {ohne_id}, Fehler {}", fehler.len());
    assert!(gut > 0 && fehler.is_empty(), "{fehler:#?}");
}

#[test]
fn verknuepfen_spart_platz_und_kopieren_bleibt_unabhaengig() {
    for link in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let (roh, base) = (dir.path().join("roh"), dir.path().join("base"));
        fs::create_dir_all(&roh).unwrap();
        fs::create_dir_all(&base).unwrap();
        fs::write(roh.join("n.inf"), inf("Net")).unwrap();
        fs::write(roh.join("n.sys"), "original").unwrap();
        assert!(store_package(&roh, &base, "sp1", link).unwrap());
        fs::write(roh.join("n.sys"), "geändert").unwrap();
        let ziel = fs::read_to_string(base.join(r"sp1\n.sys")).unwrap();
        assert_eq!(ziel == "geändert", link, "nur Verknüpfungen teilen den Inhalt");
        fs::remove_dir_all(&roh).unwrap();
        assert!(base.join(r"sp1\n.sys").is_file(), "überlebt das Aufräumen");
    }
}

#[test]
fn volles_laufwerk_wird_vorher_erkannt() {
    let dir = tempfile::tempdir().unwrap();
    assert!(require_space(dir.path(), 1).is_ok());
    let e = require_space(dir.path(), u64::MAX).unwrap_err().to_string();
    assert!(e.contains("Zu wenig Speicherplatz"), "{e}");
}
