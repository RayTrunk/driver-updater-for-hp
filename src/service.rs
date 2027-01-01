//! Neuer HP-Dienst, den auch HPs PowerShell-Modul CMSL abfragt: siehe docs/hp-katalog.md.
//!
//! Nur Reserve für Treiber, falls der Katalog nicht erreichbar ist oder das Modell dort fehlt.
//! Die Antwort ist anders als der Katalog nicht signiert. Jedes Paket muss deshalb weiterhin
//! eine gültige HP-Signatur haben, und BIOS-Angaben werden hier nicht übernommen.

use crate::catalog::{Catalog, CatalogPackage, ListedDriver, add_listed};
use crate::inf::InfInfo;
use crate::package::get_to_file;
use crate::system::OsId;
use serde::Deserialize;
use std::collections::HashMap;

const URL: &str = "https://workforceexperience.hp.com/services/srs/api/1.1/recommendations/";
const PACKAGE_URL: &str = "https://ftp.hp.com/";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    os: Os,
    softpaqs: Option<Vec<Softpaq>>,
    softpaq_drivers: Option<Vec<SoftpaqDrivers>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Os {
    display_version: String,
    win_major_version: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Softpaq {
    softpaq_id: u32,
    title: String,
    version: Option<String>,
    category_name: String,
    softpaq_sha256: Option<String>,
    release_type: Option<String>,
    softpaq_binary_size: Option<String>,
    download_url: String,
    devices: Option<Vec<PackageDevice>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackageDevice {
    id: Option<String>,
    match_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SoftpaqDrivers {
    softpaq_id: u32,
    drivers: Option<Vec<Driver>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Driver {
    device_id: Option<String>,
    class: Option<String>,
    provider: Option<String>,
    driver_date: Option<String>,
    driver_version: Option<String>,
}

/// Der Dienst erwartet die Buildnummer. Werte aus HPs Modellliste.
fn build_number(os: &OsId) -> Option<u32> {
    Some(match (os.major, os.release.as_str()) {
        (10, "1809") => 17763,
        (10, "1903") => 18362,
        (10, "1909") => 18363,
        (10, "2004") => 19041,
        (10, "2009" | "20H2") => 19042,
        (10, "21H1") => 19043,
        (10, "21H2") => 19044,
        (10, "22H2") => 19045,
        (11, "21H2") => 22000,
        (11, "22H2") => 22621,
        (11, "23H2") => 22631,
        (11, "24H2") => 26100,
        (11, "25H2") => 26200,
        (11, "26H1") => 28000,
        (11, "26H2") => 26300,
        _ => return None,
    })
}

pub fn parse(json: &[u8], wanted: &OsId) -> anyhow::Result<Catalog> {
    let answer: Answer = serde_json::from_slice(json)?;
    if answer.os.win_major_version != wanted.major {
        fail!("keine Angaben für Windows {}", "no data for Windows {}", wanted.major);
    }
    let mut ids: HashMap<u32, Vec<String>> = HashMap::new();
    let mut add = |package: u32, id: Option<String>| {
        let list = ids.entry(package).or_default();
        if let Some(id) = id.map(|i| i.trim().to_uppercase()).filter(|i| !i.is_empty()) {
            list.push(id);
        }
    };
    let mut drivers: HashMap<u32, Vec<InfInfo>> = HashMap::new();
    for package in answer.softpaq_drivers.into_iter().flatten() {
        for d in package.drivers.into_iter().flatten() {
            if let Some(id) = d.device_id.as_deref().map(str::trim).filter(|i| !i.is_empty()) {
                let listed = ListedDriver {
                    class: d.class.as_deref().unwrap_or_default(),
                    provider: d.provider.as_deref().unwrap_or_default(),
                    date: d.driver_date.as_deref().unwrap_or_default(),
                    version: d.driver_version.as_deref().unwrap_or_default(),
                };
                add_listed(drivers.entry(package.softpaq_id).or_default(), &listed, &[id.to_uppercase()]);
            }
            add(package.softpaq_id, d.device_id);
        }
    }
    let mut packages = Vec::new();
    for s in answer.softpaqs.into_iter().flatten() {
        for device in s.devices.into_iter().flatten() {
            add(s.softpaq_id, device.id);
            add(s.softpaq_id, device.match_id);
        }
        if s.download_url.starts_with(PACKAGE_URL) {
            packages.push((s.softpaq_id, CatalogPackage {
                id: format!("sp{}", s.softpaq_id),
                name: s.title,
                category: s.category_name,
                version: s.version.unwrap_or_default(),
                release_type: s.release_type.unwrap_or_default().to_lowercase(),
                url: s.download_url,
                sha256: s.softpaq_sha256.filter(|h| !h.is_empty()).map(|h| h.to_uppercase()),
                size: s.softpaq_binary_size.and_then(|n| n.parse().ok()).unwrap_or(0),
                ..Default::default()
            }));
        }
    }
    if packages.is_empty() {
        fail!("keine Pakete für dieses Modell", "no packages for this model");
    }
    let packages = packages
        .into_iter()
        .map(|(number, package)| {
            let mut hardware_ids = ids.remove(&number).unwrap_or_default();
            hardware_ids.sort();
            hardware_ids.dedup();
            CatalogPackage { hardware_ids, drivers: drivers.remove(&number).unwrap_or_default(), ..package }
        })
        .collect();
    let os = OsId { major: answer.os.win_major_version, release: answer.os.display_version.to_uppercase() };
    Ok(Catalog { packages, os, from_service: true })
}

/// `platform` muss schon geprüft sein.
pub fn fetch(platform: &str, os: &OsId) -> anyhow::Result<Catalog> {
    let Some(build) = build_number(os) else { fail!("Buildnummer von {os} unbekannt", "build number of {os} unknown") };
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("antwort.json");
    let url = format!("{URL}?system-id={}&os-build-number={build}&is-ltsc=false&os-arch=AMD64", platform.to_lowercase());
    get_to_file(&url, &file, 0, None)?;
    parse(&std::fs::read(&file)?, os)
}
