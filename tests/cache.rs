use drivercli::cache::Cache;
use drivercli::devices::{Device, InstalledDriver};
use drivercli::inf::InfInfo;
use drivercli::manifest::DriverEntry;
use std::collections::HashSet;

const SHA: &str = "ABC";

fn geraet(id: &str, version: Option<u16>) -> Device {
    Device {
        name: id.into(),
        class: "Net".into(),
        ids: vec![id.into()],
        installed: version.map(|v| InstalledDriver {
            provider: "Intel".into(),
            date: (2026, 1, 1),
            version: [v, 0, 0, 0],
            matching_id: id.into(),
        }),
    }
}

fn treiber(klasse: &str, id: &str) -> DriverEntry {
    DriverEntry {
        package_id: "sp1".into(),
        package_name: "Paket".into(),
        release_type: String::new(),
        inf: r"sp1\a.inf".into(),
        info: InfInfo {
            class: klasse.into(),
            class_guid: String::new(),
            provider: "Intel".into(),
            date: (2026, 1, 1),
            version: [2, 0, 0, 0],
            hardware_ids: vec![id.into()],
        },
    }
}

fn fertig() -> HashSet<&'static str> {
    [r"sp1\a.inf"].into()
}

fn mit(t: DriverEntry) -> Cache {
    let mut c = Cache::default();
    c.insert(SHA, vec![t]);
    c
}

#[test]
fn nur_noetige_pakete_werden_geladen() {
    let c = mit(treiber("Net", "ID1"));
    assert!(!c.needs_package(Some(SHA), &[geraet("ID1", Some(2))], &[]), "aktuell");
    assert!(!c.needs_package(Some(SHA), &[geraet("ID9", None)], &[]), "kein Gerät");
    assert!(c.needs_package(Some(SHA), &[geraet("ID1", Some(1))], &[]), "veraltet");
    assert!(c.needs_package(Some(SHA), &[geraet("ID1", None)], &[]), "fehlt");
    assert!(c.needs_package(Some("NEU"), &[geraet("ID1", Some(2))], &[]), "unbekanntes Paket");
    assert!(c.needs_package(None, &[geraet("ID1", Some(2))], &[]), "ohne Prüfsumme");
}

#[test]
fn erledigte_erweiterung_wird_erst_nach_einer_aenderung_wieder_geprueft() {
    let mut c = mit(treiber("Extension", "ID1"));
    let vorher = [geraet("ID1", Some(2))];
    assert!(c.needs_package(Some(SHA), &vorher, &[]));
    assert!(!c.is_settled(SHA, &vorher, &[]));
    c.settle(SHA, &vorher, &[], &fertig());
    assert!(c.is_settled(SHA, &vorher, &[]));
    assert!(!c.is_settled(SHA, &[geraet("ID1", Some(1))], &[]));
    assert!(!c.is_settled("NEU", &vorher, &[]));
    assert!(!c.needs_package(Some(SHA), &vorher, &[]));
    // Fremde Geräte ändern nichts, etwa ein USB-Stick.
    assert!(!c.needs_package(Some(SHA), &[geraet("USB", None), geraet("ID1", Some(2))], &[]));
    assert!(c.needs_package(Some(SHA), &[geraet("ID1", Some(1))], &[]), "Treiber zurückgesetzt");
    assert!(
        c.needs_package(Some(SHA), &[geraet("ID1", Some(2)), geraet("ID1", Some(2))], &[]),
        "zweites Gerät"
    );
}

#[test]
fn ausgelassene_klassen_gelten_nicht_als_erledigt() {
    let mut c = mit(treiber("Extension", "ID1"));
    let g = [geraet("ID1", Some(2))];
    c.settle(SHA, &g, &["net".into()], &fertig());
    assert!(!c.needs_package(Some(SHA), &g, &["Net".into()]));
    assert!(c.needs_package(Some(SHA), &g, &[]), "voller Lauf muss prüfen");
}

#[test]
fn speichern_laden_und_beschaedigte_datei() {
    let dir = tempfile::tempdir().unwrap();
    let datei = dir.path().join(r"neu\cache.json");
    let g = [geraet("ID1", Some(2))];
    let mut c = mit(treiber("Extension", "ID1"));
    c.insert("ALT", vec![]);
    c.settle(SHA, &g, &[], &fertig());
    c.retain(&[SHA]);
    c.save(&datei).unwrap();
    let c = Cache::load(&datei);
    assert!(!c.needs_package(Some(SHA), &g, &[]));
    assert!(c.drivers("ALT").is_none(), "nicht mehr im Katalog");
    std::fs::write(&datei, "{").unwrap();
    assert!(Cache::load(&datei).needs_package(Some(SHA), &g, &[]), "Neustart mit leerem Cache");
}

#[test]
fn cache_von_version_0_5_bleibt_lesbar() {
    let dir = tempfile::tempdir().unwrap();
    let datei = dir.path().join("cache.json");
    mit(treiber("Net", "ID1")).save(&datei).unwrap();
    let alt = std::fs::read_to_string(&datei).unwrap().replace(r#""release_type":"","#, "");
    assert!(!alt.contains("release_type"));
    std::fs::write(&datei, alt).unwrap();
    assert!(Cache::load(&datei).drivers(SHA).is_some());
}

#[test]
fn nicht_gepruefter_treiber_verhindert_erledigt() {
    // Ein Gerät erschien erst nach dem letzten Durchgang, seine INF lief nie.
    let mut b = treiber("Extension", "ID2");
    b.inf = r"sp1\b.inf".into();
    let mut c = Cache::default();
    c.insert(SHA, vec![treiber("Extension", "ID1"), b]);
    let geraete = [geraet("ID1", Some(2)), geraet("ID2", Some(2))];
    c.settle(SHA, &geraete, &[], &fertig());
    assert!(c.needs_package(Some(SHA), &geraete, &[]), "b.inf wurde nie geprüft");
    c.settle(SHA, &geraete[..1], &[], &fertig());
    assert!(!c.needs_package(Some(SHA), &geraete[..1], &[]));
}
