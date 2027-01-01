use drivercli::catalog::{driver_packages, fetch_catalog};
use drivercli::inf::parse_inf;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

fn infs(dir: &Path, liste: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap().flatten().map(|e| e.path()) {
        if e.is_dir() {
            infs(&e, liste);
        } else if e.extension().is_some_and(|x| x.eq_ignore_ascii_case("inf")) {
            liste.push(e);
        }
    }
}

/// Vergleicht die Angaben im Katalog mit den echten INF-Dateien.
/// HPDRV_TEST_EXTRACT=<Ordner mit entpackten SoftPaqs für 8B41>
#[test]
#[ignore = "braucht Internet und HPDRV_TEST_EXTRACT"]
fn katalog_stimmt_mit_inf_dateien_ueberein() {
    let wurzel = PathBuf::from(std::env::var("HPDRV_TEST_EXTRACT").unwrap());
    let katalog = fetch_catalog("8B41", &"win11-25H2".parse().unwrap()).unwrap();
    let (mut pakete, mut gut, mut schlecht) = (0, 0, Vec::new());
    let (mut andere_klasse, mut erweiterung_verkannt) = (0, Vec::new());
    for p in driver_packages(katalog.packages) {
        let ordner = wurzel.join(&p.id);
        if !ordner.is_dir() {
            continue;
        }
        pakete += 1;
        let mut dateien = Vec::new();
        infs(&ordner, &mut dateien);
        let mut nach_id: HashMap<String, Vec<_>> = HashMap::new();
        for info in dateien.iter().filter_map(|f| parse_inf(&fs::read(f).unwrap()).ok()) {
            for id in &info.hardware_ids {
                let stand = (info.class.to_lowercase(), info.provider.to_lowercase(), info.date, info.version);
                nach_id.entry(id.clone()).or_default().push(stand);
            }
        }
        for d in &p.drivers {
            let stand = (d.provider.to_lowercase(), d.date, d.version);
            let klasse = d.class.to_lowercase();
            for id in &d.hardware_ids {
                let passend: Vec<_> =
                    nach_id.get(id).into_iter().flatten().filter(|i| (&i.1, i.2, i.3) == (&stand.0, stand.1, stand.2)).collect();
                if !passend.is_empty() {
                    gut += 1;
                    andere_klasse += i32::from(passend.iter().all(|i| i.0 != klasse));
                    // Eine Erweiterung mit falscher Klasse erschiene dauerhaft als veraltet.
                    if klasse != "extension" && passend.iter().all(|i| i.0 == "extension") {
                        erweiterung_verkannt.push(format!("{} {id} {klasse}", p.id));
                    }
                } else {
                    schlecht.push(format!("{} {id} {stand:?} {:?}", p.id, nach_id.get(id)));
                }
            }
        }
    }
    println!("{pakete} Pakete, {gut} gleich, {} anders, {andere_klasse} mit anderer Klasse", schlecht.len());
    println!("verkannte Erweiterungen: {erweiterung_verkannt:?}");
    schlecht.iter().take(15).for_each(|s| println!("{s}"));
    assert!(pakete > 15 && gut > 1000);
    assert!(erweiterung_verkannt.is_empty());
    assert!(schlecht.len() * 100 < gut, "mehr als 1 % anders");
}
