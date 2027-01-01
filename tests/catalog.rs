use drivercli::catalog::{
    CatalogPackage,    available_versions, catalog_url, driver_packages, fetch_catalog, fetch_catalog_from, fetch_driver_catalog,
    fetch_driver_catalog_from, older_version, parse_catalog,
};
use drivercli::system::OsId;
use drivercli::outcome::AppError;
use std::io::{Read, Write};
use std::net::TcpListener;

const FIXTURE: &str = include_str!("fixtures/catalog.xml");

#[test]
fn katalog_lesen() {
    let alle = parse_catalog(FIXTURE).unwrap();
    assert_eq!(alle.len(), 9, "ersetzte Pakete zählen nicht");
    let hid = alle.iter().find(|p| p.id == "sp900007").unwrap();
    assert_eq!(hid.name, "Example Event Filter Driver");
    assert_eq!(hid.category, "Driver - Chipset");
    assert_eq!(hid.version, "2.2.0.10");
    assert_eq!(hid.release_type, "recommended");
    let wlan = alle.iter().find(|p| p.id == "sp900006").unwrap();
    assert_eq!(wlan.release_type, "", "fehlende Angabe ist kein Fehler");
    assert_eq!(hid.drivers.len(), 1, "zwei Geräte, ein Treiberstand");
    assert_eq!((hid.drivers[0].date, hid.drivers[0].version), ((2026, 3, 15), [2, 2, 0, 10]));
    assert_eq!((hid.drivers[0].class.as_str(), hid.drivers[0].provider.as_str()), ("System", "Example"));
    assert_eq!(hid.drivers[0].hardware_ids, hid.hardware_ids);
    assert!(wlan.drivers.is_empty() && !wlan.hardware_ids.is_empty(), "leere Version zählt nicht");
    assert!(hid.url.starts_with("https://ftp.hp.com/pub/softpaq/"));
    assert!(hid.url.ends_with("/sp900007.exe"));
    assert_eq!(hid.sha256.as_ref().unwrap().len(), 64);
    assert!(hid.size > 0);
    assert_eq!(hid.hardware_ids, [r"ACPI\TEST0002", r"ACPI\TEST0003"]);
}

#[test]
fn nur_treiber_in_neuester_version() {
    let mut ids: Vec<_> =
        driver_packages(parse_catalog(FIXTURE).unwrap()).into_iter().map(|p| p.id).collect();
    ids.sort();
    assert_eq!(ids, ["sp900006", "sp900007", "sp900008"]);
}

#[test]
fn kaputtes_xml() {
    assert!(parse_catalog("<ImagePal><Solutions>").is_err());
    assert!(parse_catalog("<html></html>").is_err());
}

#[test]
fn adresse_ist_klein_geschrieben() {
    assert_eq!(
        catalog_url("https://x/ref", "8B41", &"win11-25H2".parse().unwrap()),
        "https://x/ref/8b41/8b41_64_11.0.25h2.cab"
    );
    assert!(catalog_url("b", "8b41", &"win10-22H2".parse().unwrap()).ends_with("_64_10.0.22h2.cab"));
}

#[test]
fn verfuegbare_versionen() {
    let xml = "<ImagePal><Platform><SystemID>8B41</SystemID>\
        <OS><OSReleaseIdFilename>22H2</OSReleaseIdFilename><IsWindows11>false</IsWindows11></OS>\
        <OS><OSReleaseIdFilename>25H2</OSReleaseIdFilename><IsWindows11>true</IsWindows11></OS>\
        </Platform></ImagePal>";
    let v: Vec<_> =
        available_versions(xml, "8b41").unwrap().iter().map(ToString::to_string).collect();
    assert_eq!(v, ["win10-22H2", "win11-25H2"]);
    assert!(available_versions(xml, "ffff").unwrap().is_empty());
}

fn server(antwort: &'static str) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let adresse = format!("http://{}", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let _ = s.read(&mut [0; 4096]);
            let _ = s.write_all(antwort.as_bytes());
        }
    });
    adresse
}

#[test]
fn server_nicht_erreichbar_oder_defekt() {
    let os = "win11-25H2".parse().unwrap();
    let e = fetch_catalog_from("http://127.0.0.1:1", "8b41", &os).unwrap_err();
    assert!(matches!(e, AppError::Source(_)), "{e}");
    let kaputt = server("HTTP/1.1 500 Fehler\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    let e = fetch_catalog_from(&kaputt, "8b41", &os).unwrap_err();
    assert!(matches!(e, AppError::Source(_)), "{e}");
}

#[test]
fn unsignierter_katalog_wird_abgelehnt() {
    let s = server("HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nMSCF");
    let e = fetch_catalog_from(&s, "8b41", &"win11-25H2".parse().unwrap()).unwrap_err();
    assert!(matches!(e, AppError::Source(_)), "{e}");
}

#[test]
fn ungueltige_platform_id() {
    let os = "win11-25H2".parse().unwrap();
    let e = fetch_catalog_from("http://127.0.0.1:1", r"..\x", &os).unwrap_err();
    assert_eq!(e.exit_code(), 3);
}

fn versionen(v: &[&str]) -> Vec<OsId> {
    v.iter().map(|s| s.parse().unwrap()).collect()
}

#[test]
fn naechstaeltere_windows_version() {
    let aelter = |v: &[&str], os: &str| older_version(&versionen(v), &os.parse().unwrap()).map(ToString::to_string);
    let da = ["win10-22H2", "win11-22H2", "win11-24H2", "win11-23H2", "win11-26H2"];
    assert_eq!(aelter(&da, "win11-25H2").as_deref(), Some("win11-24H2"), "nie eine neuere");
    assert_eq!(aelter(&da, "win11-21H2"), None);
    assert_eq!(aelter(&["win10-22H2"], "win11-25H2"), None, "nie ein anderes Windows");
    assert_eq!(aelter(&["win10-1909", "win10-2004"], "win10-21H1").as_deref(), Some("win10-2004"));
}

/// 876D hat am 01.01.2027 Kataloge bis 24H2.
#[test]
#[ignore = "braucht Internet"]
fn rueckfall_auf_aeltere_version() {
    let os: OsId = "win11-25H2".parse().unwrap();
    let k = fetch_catalog("876D", &os).unwrap();
    assert!(k.os.release < os.release && !k.from_service);
    assert!(!driver_packages(k.packages.clone()).is_empty());
    assert_eq!(k.notes(&os).len(), 1);
    assert!(k.notes(&k.os).is_empty());
    assert!(fetch_catalog("8AC9", &os).unwrap().notes(&os).is_empty());
}

/// Katalogserver nicht erreichbar: Der neue Dienst muss dieselben Treiber mit denselben
/// Prüfsummen nennen.
#[test]
#[ignore = "braucht Internet"]
fn reserve_nennt_dieselben_treiber() {
    let os: OsId = "win11-25H2".parse().unwrap();
    let reserve = fetch_driver_catalog_from("http://127.0.0.1:1", "8AC9", &os).unwrap();
    assert!(reserve.from_service && reserve.os == os);
    let katalog = fetch_driver_catalog("8AC9", &os).unwrap();
    assert!(!katalog.from_service, "der signierte Katalog hat Vorrang");
    let (a, b) = (driver_packages(katalog.packages), driver_packages(reserve.packages));
    let gleich = a.iter().filter(|p| b.iter().any(|q| q.id == p.id && q.sha256 == p.sha256 && q.url == p.url));
    let gleich = gleich.count();
    // HP pflegt beide Quellen nicht auf die Minute gleich.
    assert!(gleich * 10 >= a.len() * 8, "{gleich} von {}", a.len());
    let wlan = |l: &[CatalogPackage]| {
        let p = l.iter().find(|p| p.name.starts_with("Intel WLAN")).unwrap();
        let d = p.drivers.iter().find(|d| d.class.eq_ignore_ascii_case("Net")).unwrap();
        (d.provider.clone(), d.date, d.version)
    };
    assert_eq!(wlan(&a), wlan(&b));
    assert!(b.iter().filter(|p| !p.hardware_ids.is_empty()).count() * 10 >= b.len() * 8);
}

#[test]
fn reserve_nicht_fuer_ungueltige_id() {
    let e = fetch_driver_catalog_from("http://127.0.0.1:1", r"a&b", &"win11-25H2".parse().unwrap()).unwrap_err();
    assert_eq!(e.exit_code(), 3);
}
