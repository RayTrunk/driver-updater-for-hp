//! HP-Katalog: siehe docs/hp-katalog.md.

use crate::inf::{InfInfo, parse_date, parse_version};
use crate::outcome::AppError;
use crate::package::{HttpError, get_to_file, verify_hp_signature};
use crate::service;
use crate::system::OsId;
use anyhow::Context;
use roxmltree::{Document, Node};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

const BASE_URL: &str = "https://hpia.hpcloud.hp.com/ref";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BiosDetail {
    /// z. B. `U23`, steht auch vor der installierten Version
    pub family: String,
    pub version: String,
}

#[derive(Debug, Clone, Default)]
pub struct CatalogPackage {
    pub id: String,
    pub name: String,
    pub category: String,
    pub version: String,
    /// Wichtigkeit laut HP, klein: critical, recommended, routine
    pub release_type: String,
    pub url: String,
    pub sha256: Option<String>,
    pub size: u64,
    /// Großbuchstaben. Leer heißt: Der Katalog nennt keine Geräte.
    pub hardware_ids: Vec<String>,
    /// Treiberstände laut Katalog, ohne das Paket zu öffnen. Erweiterungen und
    /// Software-Komponenten fehlen meist.
    pub drivers: Vec<InfInfo>,
    /// Stiller Aufruf laut HP
    pub silent_install: String,
    /// Nur bei BIOS-Paketen
    pub bios: Option<BiosDetail>,
}

/// Ein Treiber, wie ihn Katalog und HP-Dienst beschreiben
pub struct ListedDriver<'a> {
    pub class: &'a str,
    pub provider: &'a str,
    /// MM/TT/JJJJ
    pub date: &'a str,
    pub version: &'a str,
}

/// Fasst Geräte mit gleichem Treiberstand zusammen. Unlesbare Angaben zählen nicht.
pub fn add_listed(drivers: &mut Vec<InfInfo>, listed: &ListedDriver, ids: &[String]) {
    let version = Some(listed.version.trim()).filter(|v| !v.is_empty()).and_then(parse_version);
    let (Some(date), Some(version)) = (parse_date(listed.date), version) else { return };
    let (class, provider) = (listed.class.trim(), listed.provider.trim());
    let same = |d: &InfInfo| {
        // HP schreibt denselben Hersteller mal „Intel“, mal „INTEL“.
        d.version == version
            && d.date == date
            && d.provider.eq_ignore_ascii_case(provider)
            && d.class.eq_ignore_ascii_case(class)
    };
    let index = match drivers.iter().position(same) {
        Some(index) => index,
        None => {
            drivers.push(InfInfo {
                class: class.into(),
                class_guid: String::new(),
                provider: provider.into(),
                date,
                version,
                hardware_ids: Vec::new(),
            });
            drivers.len() - 1
        }
    };
    let entry = &mut drivers[index];
    for id in ids {
        if !entry.hardware_ids.contains(id) {
            entry.hardware_ids.push(id.clone());
        }
    }
}

fn child<'a>(node: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    node.children().find(|c| c.has_tag_name(name))
}

fn text<'a>(node: Node<'a, 'a>, name: &str) -> &'a str {
    child(node, name).and_then(|c| c.text()).unwrap_or_default().trim()
}

fn root<'a>(doc: &'a Document<'a>) -> anyhow::Result<Node<'a, 'a>> {
    let root = doc.root_element();
    if !root.has_tag_name("ImagePal") {
        fail!("unbekanntes Format: {}", "unknown format: {}", root.tag_name().name());
    }
    Ok(root)
}

pub fn parse_catalog(xml: &str) -> anyhow::Result<Vec<CatalogPackage>> {
    let doc = Document::parse(xml.trim_start_matches('\u{feff}'))?;
    let root = root(&doc)?;

    let mut ids: HashMap<&str, Vec<String>> = HashMap::new();
    let mut drivers: HashMap<&str, Vec<InfInfo>> = HashMap::new();
    let devices = child(root, "Devices").into_iter().flat_map(|d| d.children());
    for device in devices.filter(|d| d.has_tag_name("Device")) {
        let Some(solutions) = child(device, "Solutions") else { continue };
        for package in solutions.children().filter_map(|u| u.attribute("IdRef")) {
            let list = ids.entry(package).or_default();
            let own: Vec<String> = [text(device, "DeviceId"), text(device, "HardwareId")]
                .iter()
                .map(|id| id.to_uppercase())
                .filter(|id| !id.is_empty())
                .collect();
            let listed = ListedDriver {
                class: text(device, "ClassName"),
                provider: text(device, "DriverProvider"),
                date: text(device, "DriverDate"),
                version: text(device, "DriverVersion"),
            };
            add_listed(drivers.entry(package).or_default(), &listed, &own);
            for id in own {
                if !list.contains(&id) {
                    list.push(id);
                }
            }
        }
    }

    let solutions = child(root, "Solutions").with_context(|| t!("Abschnitt Solutions fehlt", "section Solutions missing"))?;
    Ok(solutions
        .children()
        .filter(|u| u.has_tag_name("UpdateInfo"))
        .map(|u| {
            let id = text(u, "Id");
            let url = text(u, "Url");
            let sha256 = text(u, "SHA256");
            CatalogPackage {
                id: id.into(),
                name: text(u, "Name").into(),
                category: text(u, "Category").into(),
                version: text(u, "Version").into(),
                release_type: text(u, "ReleaseType").to_lowercase(),
                url: format!("https://{}", url.split_once("://").map_or(url, |(_, rest)| rest)),
                sha256: (!sha256.is_empty()).then(|| sha256.to_uppercase()),
                size: text(u, "Size").parse().unwrap_or(0),
                hardware_ids: ids.remove(id).unwrap_or_default(),
                drivers: drivers.remove(id).unwrap_or_default(),
                silent_install: text(u, "SilentInstall").into(),
                bios: child(u, "DetailFileInformation").and_then(|d| child(d, "BiosDetail")).map(|b| BiosDetail {
                    family: text(b, "BiosFamily").into(),
                    version: text(b, "BiosVersion").into(),
                }),
            }
        })
        .collect())
}

fn version_key(version: &str) -> Vec<u64> {
    version.split(|c: char| !c.is_ascii_digit()).filter_map(|p| p.parse().ok()).collect()
}

const BIOS_CATEGORY: &str = "BIOS - System Firmware";

pub fn bios_package(all: &[CatalogPackage]) -> Option<&CatalogPackage> {
    all.iter().filter(|p| p.category == BIOS_CATEGORY && p.bios.is_some()).max_by_key(|p| version_key(&p.version))
}

/// Übrige Firmware, etwa für TPM, SSD und Docks. Wird nur angezeigt.
pub fn firmware_packages(all: &[CatalogPackage]) -> Vec<&CatalogPackage> {
    all.iter()
        .filter(|p| p.category != BIOS_CATEGORY && !p.category.starts_with("Driver - "))
        .filter(|p| p.category == "Firmware" || p.name.to_lowercase().contains("firmware"))
        .collect()
}

/// Nur Treiber ohne Firmware, bei gleichem Namen die höchste Version.
pub fn driver_packages(all: Vec<CatalogPackage>) -> Vec<CatalogPackage> {
    let mut result: Vec<CatalogPackage> = Vec::new();
    for p in all {
        // Die ID landet in Pfaden, deshalb nur harmlose Zeichen.
        if !p.category.starts_with("Driver - ")
            || p.name.to_lowercase().contains("firmware")
            || p.id.is_empty()
            || !p.id.chars().all(|c| c.is_ascii_alphanumeric())
        {
            continue;
        }
        match result.iter_mut().find(|r| r.name == p.name) {
            Some(r) if version_key(&p.version) > version_key(&r.version) => *r = p,
            Some(_) => {}
            None => result.push(p),
        }
    }
    result
}

pub fn catalog_url(base: &str, platform: &str, os: &OsId) -> String {
    let platform = platform.to_lowercase();
    format!("{base}/{platform}/{platform}_64_{}.0.{}.cab", os.major, os.release.to_lowercase())
}

/// Windows-Versionen, für die HP einen Katalog des Modells anbietet.
pub fn available_versions(platform_list: &str, platform: &str) -> anyhow::Result<Vec<OsId>> {
    let doc = Document::parse(platform_list.trim_start_matches('\u{feff}'))?;
    let mut versions = Vec::new();
    for p in root(&doc)?.children().filter(|p| p.has_tag_name("Platform")) {
        if !text(p, "SystemID").eq_ignore_ascii_case(platform) {
            continue;
        }
        for os in p.children().filter(|o| o.has_tag_name("OS")) {
            let major = if text(os, "IsWindows11").eq_ignore_ascii_case("true") { 11 } else { 10 };
            let id = OsId { major, release: text(os, "OSReleaseIdFilename").to_uppercase() };
            if !versions.contains(&id) {
                versions.push(id);
            }
        }
    }
    Ok(versions)
}

/// Lädt ein CAB, prüft die HP-Signatur und liefert die enthaltene XML-Datei.
fn fetch_xml(url: &str) -> Result<String, HttpError> {
    let dir = tempfile::tempdir().map_err(anyhow::Error::from)?;
    let file = dir.path().join("katalog.cab");
    get_to_file(url, &file, 0, None)?;
    verify_hp_signature(&file)?;
    Ok(read_cab(&file)?)
}

fn read_cab(file: &Path) -> anyhow::Result<String> {
    let mut cab = cab::Cabinet::new(std::fs::File::open(file)?)?;
    let name = cab
        .folder_entries()
        .flat_map(|f| f.file_entries())
        .next()
        .with_context(|| t!("CAB ist leer", "CAB is empty"))?
        .name()
        .to_string();
    let mut xml = String::new();
    cab.read_file(&name)?.read_to_string(&mut xml)?;
    Ok(xml)
}

#[derive(Debug, Clone)]
pub struct Catalog {
    pub packages: Vec<CatalogPackage>,
    /// Kann älter sein als die gesuchte Windows-Version.
    pub os: OsId,
    /// Aus dem neuen HP-Dienst statt aus dem signierten Katalog
    pub from_service: bool,
}

impl Catalog {
    /// Hinweise, falls nicht der genau passende Katalog benutzt wird
    pub fn notes(&self, wanted: &OsId) -> Vec<String> {
        let mut notes = Vec::new();
        if self.from_service {
            notes.push(t!("Hinweis: HP-Katalog nicht verfügbar, Angaben kommen vom neuen HP-Dienst", "Note: HP catalog not available, using data from the new HP service"));
        }
        if self.os != *wanted {
            notes.push(t!("Hinweis: HP hat für dieses Modell nichts für {wanted}, benutzt wird {}", "Note: HP has nothing for {wanted} on this model, using {}", self.os));
        }
        notes
    }
}

/// Neueste ältere Version desselben Windows, so wie es auch HPs eigener Dienst macht.
pub fn older_version<'a>(available: &'a [OsId], wanted: &OsId) -> Option<&'a OsId> {
    available
        .iter()
        .filter(|v| v.major == wanted.major && v.release < wanted.release)
        .max_by(|a, b| a.release.cmp(&b.release))
}

/// Signierter Katalog, notfalls für eine ältere Windows-Version
pub fn fetch_catalog(platform: &str, os: &OsId) -> Result<Catalog, AppError> {
    fetch_catalog_from(BASE_URL, platform, os)
}

/// Wie `fetch_catalog`, mit dem neuen HP-Dienst als Reserve. Nur für Treiber, denn dessen
/// Antwort ist nicht signiert.
pub fn fetch_driver_catalog(platform: &str, os: &OsId) -> Result<Catalog, AppError> {
    fetch_driver_catalog_from(BASE_URL, platform, os)
}

pub fn fetch_driver_catalog_from(base: &str, platform: &str, os: &OsId) -> Result<Catalog, AppError> {
    fetch_catalog_from(base, platform, os).or_else(|e| {
        let valid = platform.len() == 4 && platform.chars().all(|c| c.is_ascii_alphanumeric());
        // Scheitert auch die Reserve, zählt der ursprüngliche Fehler.
        if valid { service::fetch(platform, os).map_err(|_| e) } else { Err(e) }
    })
}

pub fn fetch_catalog_from(
    base: &str,
    platform: &str,
    os: &OsId,
) -> Result<Catalog, AppError> {
    if platform.is_empty() || !platform.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(AppError::UnknownPlatform(t!("Ungültige Platform-ID „{platform}“", "Invalid platform ID \"{platform}\"")));
    }
    let source = |e: &dyn std::fmt::Display| AppError::Source(t!("HP-Katalog: {e}", "HP catalog: {e}"));
    let load = |os: &OsId| {
        let xml = fetch_xml(&catalog_url(base, platform, os))?;
        Ok(Catalog { packages: parse_catalog(&xml)?, os: os.clone(), from_service: false })
    };
    match load(os) {
        Ok(catalog) => Ok(catalog),
        Err(HttpError::NotFound) => {
            let list = fetch_xml(&format!("{base}/platformList.cab")).map_err(|e| source(&e))?;
            let versions = available_versions(&list, platform).map_err(|e| source(&e))?;
            if let Some(older) = older_version(&versions, os) {
                return load(older).map_err(|e: HttpError| source(&e));
            }
            Err(AppError::UnknownPlatform(if versions.is_empty() {
                t!("HP führt die Platform-ID {platform} nicht im Katalog für Business-Geräte", "HP does not list platform ID {platform} in the catalog for business devices")
            } else {
                let v: Vec<_> = versions.iter().map(ToString::to_string).collect();
                t!("HP bietet für {platform} keinen Katalog für {os}. Verfügbar: {}", "HP offers no catalog for {platform} on {os}. Available: {}", v.join(", "))
            }))
        }
        Err(e) => Err(source(&e)),
    }
}
