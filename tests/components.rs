use drivercli::catalog::{CatalogPackage, fetch_catalog, firmware_packages};
use drivercli::components::{Comparison::*, Disk, Tpm, fetch_ssd_package, parse_cva, read_disks, read_tpm, tpm_offer};

fn paket(name: &str, version: &str) -> CatalogPackage {
    CatalogPackage { name: name.into(), version: version.into(), ..Default::default() }
}

fn tpm(vendor: &str, version: &str) -> Tpm {
    Tpm { vendor: vendor.into(), version: version.into() }
}

fn ssd(model: &str, firmware: &str) -> Disk {
    Disk { model: model.into(), firmware: firmware.into() }
}

#[test]
fn tpm_nach_hersteller_und_version() {
    let n = paket("Nuvoton Trusted Platform Module (TPM) Firmware", "7.2.5.1");
    let i = paket("Infineon Trusted Platform Module (TPM) Firmware", "15.24.18954.0");
    let alle = [&n, &i];
    let stand = |v, ver| tpm_offer(&tpm(v, ver), &alle).map(|(_, c)| c);
    assert_eq!(stand("Nuvoton", "7.2.3.1"), Some(Newer("7.2.5.1".into())));
    assert_eq!(stand("Nuvoton", "7.2.5.1"), Some(Current));
    assert_eq!(stand("Nuvoton", "7.2.10.0"), Some(Current));
    assert_eq!(stand("Infineon", "15.23.17664.0"), Some(Newer("15.24.18954.0".into())));
    // Älterer Chip mit eigener Zählung
    assert_eq!(stand("Infineon", "7.85.4555.0"), Some(Different("15.24.18954.0".into())));
    assert_eq!(stand("Nuvoton", "unbekannt"), Some(Different("7.2.5.1".into())));
    assert_eq!(stand("Intel", "600.18.38.2676"), None);
}

// Auszüge aus sp149650.cva und sp149431.cva
const SAMSUNG: &str = "[General]\r\nVersion=HPS4NHAV\r\nVendorVersion=HPS4NHAV\r\n\r\n[Devices]\r\n\
    PCI\\VEN_144D&DEV_A80B&SUBSYS_A80B144D=\"Samsung PM9B1 512GB M.2 2280 SSD - MZVL4512HBJD-00BH1\"\r\n\
    [System Information]\r\nSysId01=0x8AC9\r\n";
const WD: &str = "[General]\nVersion=HPS3/HPS3T\n[Devices]\n\
    PCI\\VEN_15B7&DEV_5011&SUBSYS_501115B7=\"WD SN810 512GB PCIe 2280 SDCPNRY-512G-1006 M.2 SSD Firmware\"\n";

#[test]
fn ssd_nach_genauer_modellnummer() {
    let s = parse_cva(SAMSUNG);
    assert_eq!(s.offer(&ssd("SAMSUNG MZVL4512HBJD-00BH1", "HPS4NHAV")), Some(Current));
    assert_eq!(s.offer(&ssd("SAMSUNG MZVL4512HBJD-00BH1", "HPS4NFAV")), Some(Different("HPS4NHAV".into())));
    assert_eq!(s.offer(&ssd("SAMSUNG MZVL2512HCJQ-00BH1", "HPS0NFXV")), None, "gleicher Hersteller, anderes Modell");
    assert_eq!(s.offer(&ssd("Samsung SSD 990 PRO 1TB", "4B2QJXD7")), None);
    let w = parse_cva(WD);
    assert_eq!(w.offer(&ssd("WD PC SN810 SDCPNRY-512G-1006", "HPS3T")), Some(Current));
    assert_eq!(w.offer(&ssd("WDC WDS100T2B0C-00PXH0", "211070WD")), None);
    assert_eq!(parse_cva("").offer(&ssd("SAMSUNG MZVL4512HBJD-00BH1", "")), None);
}

#[test]
fn bauteile_dieses_rechners() {
    let platten = read_disks().unwrap();
    assert!(!platten.is_empty());
    assert!(platten.iter().all(|d| !d.model.is_empty()));
    println!("{platten:?}");
    if drivercli::system::require_admin().is_ok() {
        println!("{:?}", read_tpm().unwrap());
    }
}

/// Lädt Katalog und kleine Beschreibungsdateien von HP.
#[test]
#[ignore = "braucht Internet"]
fn echte_ssd_pakete_nennen_modellnummern() {
    let alle = fetch_catalog("8AC9", &"win11-25H2".parse().unwrap()).unwrap().packages;
    let samsung = firmware_packages(&alle).into_iter().find(|p| p.name.contains("Samsung")).unwrap();
    let cva = fetch_ssd_package(samsung).unwrap();
    assert!(cva.offer(&ssd("SAMSUNG MZVL4512HBJD-00BH1", "ALT")).is_some());
}
