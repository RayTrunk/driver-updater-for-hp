use drivercli::cache::Cache;
use drivercli::choose::choices;
use drivercli::devices::{Device, InstalledDriver, list_devices};
use drivercli::inf::InfInfo;
use drivercli::install::{Host, LocalSource, OnlineSource, install, map_pnputil, publisher_unconfirmed};
use drivercli::manifest::{DriverEntry, FileHash, Manifest, Store, save, store_dir};
use drivercli::outcome::DriverResult::{self, *};
use drivercli::package::sha256_file;
use drivercli::report::{Report, change_text, write_scan_json};
use drivercli::runner::RunResult;
use drivercli::select::{Reason, select};
use drivercli::system::SystemInfo;
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type Stand<'a> = Option<(&'a str, (u16, u8, u8), [u16; 4])>;

fn geraet(id: &str, installiert: Stand) -> Device {
    Device {
        name: format!("Gerät {id}"),
        class: String::new(),
        ids: vec![id.into()],
        installed: installiert.map(|(p, date, version)| InstalledDriver {
            provider: p.into(),
            date,
            version,
            matching_id: id.into(),
        }),
    }
}

fn treiber(name: &str, klasse: &str, id: &str) -> DriverEntry {
    DriverEntry {
        package_id: "sp1".into(),
        package_name: "Paket".into(),
        release_type: "routine".into(),
        inf: format!(r"sp1\{name}\{name}.inf"),
        info: InfInfo {
            class: klasse.into(),
            class_guid: String::new(),
            provider: "Intel".into(),
            date: (2026, 3, 15),
            version: [2, 0, 0, 0],
            hardware_ids: vec![id.into()],
        },
    }
}

fn manifest(drivers: Vec<DriverEntry>) -> Manifest {
    let mut m = Manifest::new("8b41", &"win11-25H2".parse().unwrap());
    m.drivers = drivers;
    m
}

fn grund(installiert: Stand, klasse: &str) -> Option<Reason> {
    let m = manifest(vec![treiber("a", klasse, "ID1")]);
    select(&m, &[geraet("ID1", installiert)], &[]).first().map(|c| c.reason)
}

#[test]
fn auswahl_nach_version() {
    assert_eq!(grund(None, "Net"), Some(Reason::Missing));
    assert_eq!(grund(Some(("Intel", (2025, 12, 31), [9, 0, 0, 0])), "Net"), Some(Reason::Newer));
    assert_eq!(grund(Some(("Intel", (2026, 3, 15), [1, 9, 0, 0])), "Net"), Some(Reason::Newer));
    assert_eq!(grund(Some(("Intel", (2026, 3, 15), [2, 0, 0, 0])), "Net"), None);
    assert_eq!(grund(Some(("Intel", (2026, 4, 1), [1, 0, 0, 0])), "Net"), None);
    assert_eq!(grund(Some(("Microsoft", (2027, 1, 1), [10, 0, 0, 0])), "Net"), Some(Reason::Unclear));
    assert_eq!(grund(Some(("Intel", (2027, 1, 1), [9, 0, 0, 0])), "Extension"), Some(Reason::Unclear));
}

#[test]
fn genauerer_treffer_geht_vor_datum() {
    // Die Geräte-IDs stehen von genau nach allgemein.
    let mut g = geraet("GENAU", Some(("Intel", (2027, 1, 1), [9, 0, 0, 0])));
    g.ids = vec!["GENAU".into(), "ALLGEMEIN".into()];
    let grund = |g: &Device, id: &str| {
        select(&manifest(vec![treiber("a", "Net", id)]), std::slice::from_ref(g), &[]).first().map(|c| c.reason)
    };
    assert_eq!(grund(&g, "GENAU"), None);
    g.installed.as_mut().unwrap().matching_id = "ALLGEMEIN".into();
    assert_eq!(grund(&g, "GENAU"), Some(Reason::Unclear), "älter, aber genauer");
    let i = g.installed.as_mut().unwrap();
    i.matching_id = "GENAU".into();
    i.date = (2020, 1, 1);
    assert_eq!(grund(&g, "ALLGEMEIN"), Some(Reason::Unclear), "neuer, aber ungenauer");
    let i = g.installed.as_mut().unwrap();
    i.date = (2027, 1, 1);
    i.provider = "Anderer Hersteller".into();
    assert_eq!(grund(&g, "GENAU"), Some(Reason::Unclear));
}

#[test]
fn skip_class_gilt_auch_fuer_erweiterungen_des_geraets() {
    let m = manifest(vec![treiber("ext", "Extension", "ID1"), treiber("ext2", "Extension", "ID2")]);
    let mut anzeige = geraet("ID1", None);
    anzeige.class = "Display".into();
    let namen: Vec<_> = select(&m, &[anzeige, geraet("ID2", None)], &["display".into()])
        .iter()
        .map(|c| c.driver.inf.clone())
        .collect();
    assert_eq!(namen, [r"sp1\ext2\ext2.inf"]);
}

#[test]
fn auswahl_nach_geraet_klasse_und_reihenfolge() {
    let m = manifest(vec![
        treiber("netz", "net", "ID1"),
        treiber("audio", "MEDIA", "ID2"),
        treiber("fremd", "System", "ID9"),
    ]);
    let geraete = [geraet("ID1", None), geraet("ID1", None), geraet("ID2", None)];
    let namen = |skip: &[String]| -> Vec<String> {
        select(&m, &geraete, skip).iter().map(|c| c.driver.inf.clone()).collect()
    };
    assert_eq!(namen(&[]), [r"sp1\audio\audio.inf", r"sp1\netz\netz.inf"]);
    assert_eq!(namen(&["NET".into()]), [r"sp1\audio\audio.inf"]);
}

#[test]
fn pnputil_codes() {
    assert_eq!(map_pnputil(RunResult::Exited(0)), Installed);
    assert_eq!(map_pnputil(RunResult::Exited(259)), NotNeeded);
    assert_eq!(map_pnputil(RunResult::Exited(3010)), InstalledRebootRequired);
    assert!(matches!(map_pnputil(RunResult::Exited(5)), Failed(_)));
    assert!(matches!(map_pnputil(RunResult::Exited(112)), Failed(t) if t.contains("Speicherplatz")));
    assert!(matches!(map_pnputil(RunResult::TimedOut), Failed(_)));
}

#[test]
fn geraete_dieses_rechners() {
    let d = list_devices().unwrap();
    assert!(d.len() > 20, "{}", d.len());
    assert!(d.iter().filter(|g| !g.ids.is_empty()).count() > 20);
    assert!(d.iter().any(|g| g.installed.as_ref().is_some_and(|i| i.date.0 > 2000)));
    assert!(d.iter().flat_map(|g| &g.ids).all(|i| *i == i.to_uppercase()));
}

/// Ersatz für Windows: je Durchgang eine Geräteliste, je INF ein Ergebnis.
struct Attrappe {
    durchgaenge: RefCell<Vec<Vec<Device>>>,
    codes: fn(&str) -> RunResult,
    aufrufe: RefCell<Vec<String>>,
    erwartet_lokal: Vec<PathBuf>,
    fragt: fn(&str) -> bool,
}

impl Host for Attrappe {
    fn devices(&self) -> anyhow::Result<Vec<Device>> {
        let mut d = self.durchgaenge.borrow_mut();
        Ok(if d.len() > 1 { d.remove(0) } else { d[0].clone() })
    }
    fn add_driver(&self, inf: &Path) -> anyhow::Result<RunResult> {
        assert!(inf.is_file());
        for p in &self.erwartet_lokal {
            assert!(p.is_file(), "{} fehlt vor der ersten Installation", p.display());
        }
        let name = inf.file_stem().unwrap().to_string_lossy().into_owned();
        self.aufrufe.borrow_mut().push(name.clone());
        Ok((self.codes)(&name))
    }
    fn would_ask(&self, inf: &Path) -> bool {
        (self.fragt)(&inf.file_stem().unwrap().to_string_lossy())
    }
}

struct Aufbau {
    dir: tempfile::TempDir,
    m: Manifest,
}

impl Aufbau {
    fn neu(namen: &[(&str, &str)]) -> Aufbau {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("quelle");
        let mut m = manifest(namen.iter().map(|(n, id)| treiber(n, "System", id)).collect());
        for d in &m.drivers {
            let datei = base.join(&d.inf);
            fs::create_dir_all(datei.parent().unwrap()).unwrap();
            fs::write(&datei, &d.inf).unwrap();
            m.files.push(FileHash { path: d.inf.clone(), sha256: sha256_file(&datei).unwrap() });
        }
        save(&base, &m).unwrap();
        Aufbau { dir, m }
    }

    fn lauf(&self, host: &Attrappe) -> Vec<(String, DriverResult)> {
        self.lauf_bis(host, Instant::now() + Duration::from_secs(600))
    }

    fn lauf_bis(&self, host: &Attrappe, frist: Instant) -> Vec<(String, DriverResult)> {
        let mut rep = Report::new(true, &self.dir.path().join("log.txt"), None);
        let mut quelle = |_: &[Device], _: &mut Report| {
            Ok(Store { base: self.dir.path().join("quelle"), manifest: self.m.clone(), failures: vec![] })
        };
        install(host, &mut quelle, &[], &self.dir.path().join("arbeit"), frist, &mut rep).unwrap()
    }
}

fn attrappe(durchgaenge: Vec<Vec<Device>>, codes: fn(&str) -> RunResult) -> Attrappe {
    Attrappe {
        durchgaenge: RefCell::new(durchgaenge),
        codes,
        aufrufe: RefCell::default(),
        erwartet_lokal: vec![],
        fragt: |_| false,
    }
}

#[test]
fn nach_fehler_geht_es_weiter_und_alles_ist_vorher_lokal() {
    let a = Aufbau::neu(&[("a", "ID1"), ("b", "ID2"), ("c", "ID3")]);
    let mut h = attrappe(
        vec![vec![geraet("ID1", None), geraet("ID2", None), geraet("ID3", None)]],
        |n| match n {
            "a" => RunResult::TimedOut,
            "b" => RunResult::Exited(3010),
            _ => RunResult::Exited(259),
        },
    );
    h.erwartet_lokal = a.m.drivers.iter().map(|d| a.dir.path().join("arbeit").join(&d.inf)).collect();
    let r = a.lauf(&h);
    assert_eq!(*h.aufrufe.borrow(), ["a", "b", "c"], "jede INF genau einmal");
    assert!(matches!(r[0].1, Failed(_)));
    assert_eq!(r[1].1, InstalledRebootRequired);
    assert_eq!(r[2].1, NotNeeded);
}

#[test]
fn treiber_mit_nachfrage_wird_ausgelassen() {
    let a = Aufbau::neu(&[("a", "ID1"), ("b", "ID2")]);
    let mut h = attrappe(vec![vec![geraet("ID1", None), geraet("ID2", None)]], |_| RunResult::Exited(0));
    h.fragt = |n| n == "a";
    let r = a.lauf(&h);
    assert_eq!(*h.aufrufe.borrow(), ["b"], "pnputil startet für a nie");
    assert!(matches!(&r[0].1, Skipped(grund) if grund.contains("nachfragen")));
    assert_eq!(r[1].1, Installed);
    let codes: Vec<_> = r.into_iter().map(|(_, r)| r).collect();
    assert_eq!(drivercli::outcome::overall_exit_code(&codes), 0, "kein Fehler");
    let log = fs::read_to_string(a.dir.path().join("log.txt")).unwrap();
    assert!(log.contains("ausgelassen: Windows würde nachfragen"), "{log}");
}

/// HPDRV_TEST_EXTRACT=<Ordner mit entpacktem sp175010>. Nur auf einem PC sinnvoll, der HP
/// nicht als Herausgeber eingetragen hat.
#[test]
#[ignore = "braucht HPDRV_TEST_EXTRACT"]
fn echte_signaturen() {
    let p = PathBuf::from(std::env::var("HPDRV_TEST_EXTRACT").unwrap()).join(r"sp175010\src");
    for von_microsoft in [r"Drivers\1.base\hpcustomcapdriver.inf", r"Drivers\2.ext\hpcustomcapext.inf", r"Drivers\3.Comp\hpcustomcapcomp.inf"] {
        let inf = p.join(von_microsoft);
        assert!(inf.is_file() && !publisher_unconfirmed(&inf), "{von_microsoft}");
    }
    let alt = p.join(r"legacy\AppEnablingServicesExtPre_x64\hpcustomcapcomp.inf");
    assert!(alt.is_file() && publisher_unconfirmed(&alt));
    assert!(!publisher_unconfirmed(Path::new(r"C:\gibt-es-nicht.inf")));
}

#[test]
fn spaeter_erscheinendes_geraet() {
    let a = Aufbau::neu(&[("a", "ID1"), ("b", "ID2")]);
    let h = attrappe(
        vec![vec![geraet("ID1", None)], vec![geraet("ID1", None), geraet("ID2", None)]],
        |_| RunResult::Exited(0),
    );
    assert_eq!(a.lauf(&h).len(), 2);
    assert_eq!(*h.aufrufe.borrow(), ["a", "b"]);
}

#[test]
fn hoechstens_drei_durchgaenge() {
    let a = Aufbau::neu(&[("a", "ID1"), ("b", "ID2"), ("c", "ID3"), ("d", "ID4")]);
    let h = attrappe(
        ["ID1", "ID2", "ID3", "ID4"].iter().map(|i| vec![geraet(i, None)]).collect(),
        |_| RunResult::Exited(0),
    );
    assert_eq!(a.lauf(&h).len(), 3);
}

#[test]
fn beschaedigte_datei_ist_nur_ein_treiberfehler() {
    let a = Aufbau::neu(&[("a", "ID1"), ("b", "ID2")]);
    fs::write(a.dir.path().join("quelle").join(&a.m.drivers[0].inf), "manipuliert").unwrap();
    let h = attrappe(vec![vec![geraet("ID1", None), geraet("ID2", None)]], |_| RunResult::Exited(0));
    let r = a.lauf(&h);
    assert_eq!(*h.aufrufe.borrow(), ["b"]);
    assert_eq!(r.iter().filter(|x| matches!(x.1, Failed(_))).count(), 1);
}

#[test]
fn nach_der_gesamtfrist_startet_nichts_mehr() {
    let a = Aufbau::neu(&[("a", "ID1"), ("b", "ID2")]);
    let h = attrappe(vec![vec![geraet("ID1", None), geraet("ID2", None)]], |_| RunResult::Exited(0));
    let r = a.lauf_bis(&h, Instant::now());
    assert!(h.aufrufe.borrow().is_empty());
    assert_eq!(r.iter().filter(|x| matches!(x.1, Failed(_))).count(), 2);
}

#[test]
fn quelle_wird_nur_einmal_gelesen() {
    let dir = tempfile::tempdir().unwrap();
    let sys = SystemInfo {
        manufacturer: "HP".into(),
        model: "EliteBook".into(),
        platform_id: "8b41".into(),
        os: "win11-25H2".parse().unwrap(),
        computer_name: Some("PC-01".into()),
        bios_version: Some("U23 Ver. 02.24.01".into()),
    };
    let base = store_dir(dir.path(), &sys.platform_id, &sys.os);
    fs::create_dir_all(&base).unwrap();
    let mut m = manifest(vec![treiber("a", "Net", "ID1")]);
    m.failures.push(("sp9".into(), "Prüfsumme".into()));
    save(&base, &m).unwrap();
    let mut quelle = LocalSource::new(dir.path(), &sys);
    let erster = quelle.stock().unwrap();
    assert_eq!(erster.failures.len(), 1, "beim fetch gescheiterte Pakete gelten als Fehler");
    fs::remove_file(base.join("manifest.json")).unwrap(); // Netz weg
    let zweiter = quelle.stock().unwrap();
    assert_eq!(zweiter.manifest, m);
    assert!(zweiter.failures.is_empty(), "nur einmal melden");
}

#[test]
fn nur_ausgewaehlte_pakete_aus_dem_ordner() {
    let dir = tempfile::tempdir().unwrap();
    let sys = pro_mini();
    let base = store_dir(dir.path(), &sys.platform_id, &sys.os);
    fs::create_dir_all(&base).unwrap();
    let mut b = treiber("b", "Net", "ID2");
    b.package_id = "sp2".into();
    let mut m = manifest(vec![treiber("a", "Net", "ID1"), b]);
    m.platform_id = "8ac9".into();
    m.failures = vec![("sp8".into(), "defekt".into()), ("sp9".into(), "defekt".into())];
    save(&base, &m).unwrap();
    let mut quelle = LocalSource::new(dir.path(), &sys);
    assert_eq!(quelle.stock().unwrap().manifest.drivers.len(), 2);
    let mut quelle = LocalSource::new(dir.path(), &sys);
    quelle.restrict(vec!["sp2".into(), "sp7".into(), "sp9".into()]);
    let s = quelle.stock().unwrap();
    assert_eq!(s.manifest.drivers.iter().map(|d| d.package_id.as_str()).collect::<Vec<_>>(), ["sp2"]);
    assert_eq!(s.failures.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["sp9", "sp7"], "sp7 fehlt im Ordner");
    let s = quelle.stock().unwrap();
    assert!(s.manifest.drivers.len() == 1 && s.failures.is_empty(), "gilt weiter, Fehler nur einmal");
}

fn pro_mini() -> SystemInfo {
    SystemInfo {
        manufacturer: "HP".into(),
        model: "Pro Mini 400 G9".into(),
        platform_id: "8AC9".into(),
        os: "win11-25H2".parse().unwrap(),
        computer_name: None,
        bios_version: None,
    }
}

/// Der Katalog allein muss zum selben Ergebnis kommen wie das geöffnete Paket.
#[test]
#[ignore = "braucht Internet"]
fn schneller_vergleich_ohne_download() {
    let sys = pro_mini();
    let fehlt = [geraet(r"ACPI\INTC1070", None)];
    let work = tempfile::tempdir().unwrap();
    let mut quelle = OnlineSource::new(&sys, work.path(), None, Cache::default());
    let schnell = quelle.quick_overview(&fehlt, &mut |t| assert!(!t.starts_with("Lade sp"), "{t}")).unwrap();
    assert!(!quelle.loaded() && !work.path().join("hp").exists(), "nichts geladen");
    assert!(schnell.estimated && !schnell.is_complete() && !schnell.notes().is_empty());
    let genau = quelle.overview(&fehlt, &mut |_| {}).unwrap();
    let kurz = |m: &Manifest, stand: Stand| {
        let g = [geraet(r"ACPI\INTC1070", stand)];
        select(m, &g, &[]).iter().map(|c| (c.driver.package_id.clone(), c.reason, c.driver.info.version)).collect::<Vec<_>>()
    };
    let info = &select(&genau.manifest, &fehlt, &[])[0].driver.info;
    for stand in [
        None,
        Some((info.provider.as_str(), (2020, 1, 1), [1, 0, 0, 0])),
        Some((info.provider.as_str(), info.date, info.version)),
        Some(("Microsoft", (2006, 6, 21), [10, 0, 0, 0])),
    ] {
        assert_eq!(kurz(&schnell.manifest, stand), kurz(&genau.manifest, stand), "{stand:?}");
    }
    // Einmal geöffnet, kommen die genauen Angaben aus dem Cache.
    let danach = quelle.quick_overview(&fehlt, &mut |_| {}).unwrap();
    assert!(!danach.estimated);
    assert_eq!(danach.manifest.drivers, genau.manifest.drivers);
}

/// Auswahl wie bei `--select`: schnelle Übersicht, ein Paket wählen, nur dieses laden.
#[test]
#[ignore = "braucht Internet"]
fn auswahl_nach_der_uebersicht() {
    let sys = pro_mini();
    let fehlt = [geraet(r"ACPI\INTC1070", None)];
    let work = tempfile::tempdir().unwrap();
    let mut quelle = OnlineSource::new(&sys, work.path(), None, Cache::default());
    let s = quelle.quick_overview(&fehlt, &mut |_| {}).unwrap();
    let liste = choices(&select(&s.manifest, &fehlt, &[]));
    assert_eq!(liste.len(), 1);
    assert!(!liste[0].release_type.is_empty());
    let id = liste[0].package_id.clone();
    quelle.restrict(vec![id.clone(), "sp1".into()]);
    quelle.force = true;
    let mut log = Vec::new();
    let s = quelle.stock(&fehlt, &[], &mut |t| log.push(t.to_string())).unwrap();
    assert_eq!(log.len(), 1, "nur der eine Download, keine Netzprüfung: {log:?}");
    assert!(log[0].starts_with(&format!("Lade {id} ")));
    assert!(s.manifest.drivers.iter().all(|d| d.package_id == id) && !s.manifest.drivers.is_empty());
    assert!(s.base.join(&s.manifest.drivers[0].inf).is_file(), "liegt bereit");
    assert_eq!(s.failures.len(), 1);
    assert_eq!(s.failures[0].0, "sp1", "nicht im Katalog");
    // Andere Pakete bleiben im Cache.
    assert!(quelle.stock(&fehlt, &[], &mut |_| {}).unwrap().failures.is_empty(), "nur einmal melden");
}

/// Lädt wenige MB von HP: cargo test --test install -- --ignored
#[test]
#[ignore = "braucht Internet"]
fn zweiter_lauf_laedt_nichts_mehr() {
    let sys = SystemInfo {
        manufacturer: "HP".into(),
        model: "Pro Mini 400 G9".into(),
        platform_id: "8AC9".into(),
        os: "win11-25H2".parse().unwrap(),
        computer_name: Some("PC-01".into()),
        bios_version: Some("U23 Ver. 02.24.01".into()),
    };
    // Liefert Cache, Manifest und Zahl der Downloads.
    let lauf = |cache: Cache, geraete: &[Device], uebersicht: bool| {
        let work = tempfile::tempdir().unwrap();
        let mut log = Vec::new();
        let mut quelle = OnlineSource::new(&sys, work.path(), None, cache);
        let mut l = |t: &str| log.push(t.to_string());
        let s = if uebersicht { quelle.overview(geraete, &mut l) } else { quelle.stock(geraete, &[], &mut l) };
        let s = s.unwrap();
        assert!(s.failures.is_empty(), "{:?}", s.failures);
        let geladen = log.iter().filter(|t| t.starts_with("Lade sp")).count();
        assert_eq!(quelle.loaded(), geladen > 0);
        if uebersicht {
            assert_eq!(quelle.settled_packages(geraete).len(), 1, "schon von install geprüft");
        } else {
            let fertig: Vec<_> =
                select(&s.manifest, geraete, &[]).iter().map(|c| (c.driver.inf.clone(), NotNeeded)).collect();
            quelle.settle(geraete, &[], &fertig);
        }
        (quelle.cache, s.manifest, geladen)
    };
    let fehlt = [geraet(r"ACPI\INTC1070", None)];
    let (cache, m, geladen) = lauf(Cache::default(), &fehlt, false);
    assert_eq!(geladen, 1);
    let info = select(&m, &fehlt, &[])[0].driver.info.clone();
    // Windows hat den Treiber übernommen.
    let mut g = geraet(r"ACPI\INTC1070", Some((&info.provider, info.date, info.version)));
    let (cache, m2, geladen) = lauf(cache, std::slice::from_ref(&g), false);
    assert_eq!((geladen, m2.drivers.len()), (0, 0));
    // scan kennt die Angaben ohne Download.
    let (cache, m3, geladen) = lauf(cache, std::slice::from_ref(&g), true);
    assert_eq!(geladen, 0);
    assert_eq!(m3.drivers, m.drivers);
    // Ein zurückgesetzter Treiber wird wieder erkannt.
    g.installed.as_mut().unwrap().date = (2020, 1, 1);
    assert_eq!(lauf(cache, &[g], false).2, 1);
}

#[test]
fn scan_json() {
    let dir = tempfile::tempdir().unwrap();
    let datei = dir.path().join(r"neu\scan.json");
    let sys = SystemInfo {
        manufacturer: "HP".into(),
        model: "Pro Mini".into(),
        platform_id: "8AC9".into(),
        os: "win11-25H2".parse().unwrap(),
        computer_name: Some("PC-01".into()),
        bios_version: Some("U23 Ver. 02.24.01".into()),
    };
    let m = manifest(vec![treiber("a", "Net", "ID1"), treiber("b", "Net", "ID2")]);
    let geraete = [geraet("ID1", None), geraet("ID2", Some(("Intel", (2020, 1, 1), [1, 0, 0, 0])))];
    write_scan_json(&datei, &sys, Some(&"win11-24H2".parse().unwrap()), &select(&m, &geraete, &[]), &[], false, 10).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&fs::read(&datei).unwrap()).unwrap();
    assert_eq!(v["exit_code"], 10);
    assert_eq!(v["updates_available"], true);
    assert_eq!(v["catalog_os"], "win11-24H2");
    assert_eq!(v["complete"], false);
    assert_eq!(v["platform_id"], "8AC9");
    assert_eq!(v["computer_name"], "PC-01");
    assert_eq!(v["bios_version"], "U23 Ver. 02.24.01");
    let zeile = |s: &str| v["drivers"].as_array().unwrap().iter().find(|d| d["status"] == s).unwrap().clone();
    assert_eq!(zeile("missing")["installed"], serde_json::Value::Null);
    assert_eq!(zeile("missing")["release_type"], "routine");
    assert_eq!(zeile("outdated")["installed"], "1.0.0.0");
    assert_eq!(zeile("outdated")["available"], "2.0.0.0");
    assert_eq!(zeile("outdated")["installed_date"], "2020-01-01");
    assert_eq!(zeile("outdated")["available_date"], "2026-03-15");
    assert_eq!(zeile("missing")["installed_date"], serde_json::Value::Null);
}

#[test]
fn datum_nur_wenn_die_version_nichts_erklaert() {
    let m = manifest(vec![treiber("a", "Net", "ID1")]);
    let text = |stand: Stand| change_text(&select(&m, &[geraet("ID1", stand)], &[])[0]);
    let paar = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(text(Some(("Intel", (2025, 1, 2), [1, 0, 0, 0]))), paar("1.0.0.0", "2.0.0.0"));
    assert_eq!(text(Some(("Intel", (2025, 1, 2), [2, 0, 0, 0]))), paar("2.0.0.0 (2025-01-02)", "2.0.0.0 (2026-03-15)"));
    assert_eq!(text(Some(("Intel", (2025, 1, 2), [9, 0, 0, 0]))), paar("9.0.0.0 (2025-01-02)", "2.0.0.0 (2026-03-15)"));
    assert_eq!(text(None), paar("-", "2.0.0.0"));
    assert_eq!(text(Some(("Anderer", (2027, 1, 1), [9, 0, 0, 0]))), paar("-", "2.0.0.0"), "Windows entscheidet");
}

#[test]
fn json_bei_fehler_und_neustart() {
    let dir = tempfile::tempdir().unwrap();
    let (log, json) = (dir.path().join(r"neu\log.txt"), dir.path().join(r"neu\e.json"));
    let mut rep = Report::new(true, &log, Some(&json));
    let d = treiber("a", "Net", "ID1");
    rep.driver(&d, &InstalledRebootRequired);
    rep.driver(&d, &Failed("Code 5".into()));
    let sys = SystemInfo {
        manufacturer: "HP".into(),
        model: "EliteBook".into(),
        platform_id: "8b41".into(),
        os: "win11-25H2".parse().unwrap(),
        computer_name: Some("PC-01".into()),
        bios_version: Some("U23 Ver. 02.24.01".into()),
    };
    rep.finish(Some(&sys), 1);
    let v: serde_json::Value = serde_json::from_slice(&fs::read(&json).unwrap()).unwrap();
    assert_eq!(v["exit_code"], 1);
    assert_eq!(v["reboot_required"], true);
    assert_eq!(v["platform_id"], "8b41");
    assert_eq!(v["model"], "EliteBook");
    assert_eq!(v["computer_name"], "PC-01");
    assert_eq!(v["bios_version"], "U23 Ver. 02.24.01");
    assert_eq!(v["os"], "win11-25H2");
    assert!(v["started"].as_str().unwrap().ends_with('Z'));
    assert!(v["finished"].as_str().unwrap().ends_with('Z'));
    let t = &v["drivers"][1];
    assert_eq!(t["inf"], r"sp1\a\a.inf");
    assert_eq!(t["package_id"], "sp1");
    assert_eq!(t["version"], "2.0.0.0");
    assert_eq!(t["result"], "failed");
    assert_eq!(t["message"], "Code 5");
    let inhalt = fs::read_to_string(&log).unwrap();
    assert!(inhalt.contains("Code 5"));
    assert!(inhalt.starts_with('\u{feff}'), "sonst zeigt Windows PowerShell falsche Umlaute");
    Report::new(true, &log, None).line("zweiter Lauf");
    let inhalt = fs::read_to_string(&log).unwrap();
    assert_eq!(inhalt.matches('\u{feff}').count(), 1, "nur am Anfang");
}

#[test]
fn nicht_beschreibbares_log_bricht_nicht_ab() {
    let dir = tempfile::tempdir().unwrap();
    let mut rep = Report::new(true, dir.path(), Some(dir.path())); // Ordner statt Datei
    rep.line("Text");
    rep.finish(None, 3);
}
