use drivercli::catalog::{bios_package, driver_packages};
use drivercli::service::parse;
use drivercli::system::OsId;

/// Erfundene Daten im Aufbau der Antwort
fn antwort(major: u8, url: &str) -> Vec<u8> {
    format!(
        r#"{{"os":{{"displayVersion":"24h2","winMajorVersion":{major},"isFallback":true}},"biosCapsules":[],
        "softpaqs":[
          {{"softpaqId":900001,"title":"Example WLAN Driver","version":"1.2","categoryName":"Driver - Network",
            "softpaqSha256":"ab12","releaseType":"Routine","softpaqBinarySize":"100","downloadUrl":"{url}",
            "devices":[{{"id":"pci\\ven_1&dev_2","matchId":"pci\\ven_1&dev_2"}}]}},
          {{"softpaqId":900002,"title":"Example BIOS","version":null,"categoryName":"BIOS - System Firmware",
            "softpaqSha256":null,"releaseType":null,"softpaqBinarySize":null,
            "downloadUrl":"https://ftp.hp.com/pub/b.exe","devices":null}}],
        "softpaqDrivers":[{{"softpaqId":900001,"drivers":[{{"deviceId":"pci\\ven_1&dev_3","class":"Net","provider":"Intel","driverDate":"03/15/2026","driverVersion":"1.2.3.4"}},{{"deviceId":null}}]}},
          {{"softpaqId":900002,"drivers":null}}]}}"#
    )
    .into_bytes()
}

const GUT: &str = "https://ftp.hp.com/pub/a.exe";

#[test]
fn antwort_lesen() {
    let os: OsId = "win11-25H2".parse().unwrap();
    let k = parse(&antwort(11, GUT), &os).unwrap();
    assert!(k.from_service);
    assert_eq!(k.os.to_string(), "win11-24H2");
    assert_eq!(k.notes(&os).len(), 2);
    assert!(bios_package(&k.packages).is_none(), "BIOS nie aus dieser Quelle");
    let t = driver_packages(k.packages);
    assert_eq!(t.len(), 1);
    assert_eq!((t[0].id.as_str(), t[0].size, t[0].release_type.as_str()), ("sp900001", 100, "routine"));
    assert_eq!(t[0].sha256.as_deref(), Some("AB12"));
    assert_eq!((t[0].drivers.len(), t[0].drivers[0].version), (1, [1, 2, 3, 4]));
    assert_eq!(t[0].drivers[0].hardware_ids, [r"PCI\VEN_1&DEV_3"]);
    assert_eq!(t[0].hardware_ids, [r"PCI\VEN_1&DEV_2", r"PCI\VEN_1&DEV_3"]);
}

#[test]
fn unpassendes_wird_abgelehnt() {
    let os: OsId = "win11-25H2".parse().unwrap();
    assert!(parse(&antwort(10, GUT), &os).is_err(), "anderes Windows");
    assert!(parse(b"{}", &os).is_err());
    assert!(parse(br#""os-arch must be AMD64 or ARM64""#, &os).is_err());
    for fremd in ["https://example.com/a.exe", "http://ftp.hp.com/a.exe", "https://ftp.hp.com.example.com/a.exe"] {
        let k = parse(&antwort(11, fremd), &os).unwrap();
        assert!(driver_packages(k.packages).is_empty(), "{fremd}");
    }
}
