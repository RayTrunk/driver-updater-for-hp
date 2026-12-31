//! Eingebautes TPM und SSDs mit den Firmware-Paketen von HP vergleichen. Nur Anzeige.

use crate::catalog::CatalogPackage;
use crate::package::get_to_file;
use crate::wmi;
use anyhow::Context;

/// Hersteller und Firmware-Version
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tpm {
    pub vendor: String,
    pub version: String,
}

/// Seriennummern werden bewusst nicht gelesen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    pub model: String,
    pub firmware: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Comparison {
    Current,
    Newer(String),
    /// Unterschiedlich, die Reihenfolge ist aber nicht erkennbar.
    Different(String),
}

fn vendor_name(id: &str) -> &str {
    match id {
        "NTC" => "Nuvoton",
        "IFX" => "Infineon",
        "INTC" => "Intel",
        "STM" => "STMicroelectronics",
        other => other,
    }
}

/// Braucht Adminrechte. `None` ohne TPM.
pub fn read_tpm() -> anyhow::Result<Option<Tpm>> {
    wmi::limited(query_tpm)
}

fn query_tpm() -> anyhow::Result<Option<Tpm>> {
    let Some(services) = wmi::connect(r"ROOT\CIMV2\Security\MicrosoftTpm")? else { return Ok(None) };
    let rows = wmi::query(&services, "SELECT * FROM Win32_Tpm")?;
    let Some(tpm) = rows.first() else { return Ok(None) };
    let id = wmi::text(tpm, "ManufacturerIdTxt")?;
    let version = wmi::text(tpm, "ManufacturerVersionFull20").or_else(|_| wmi::text(tpm, "ManufacturerVersion"))?;
    let clean = |s: &str| s.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string();
    Ok(Some(Tpm { vendor: vendor_name(&clean(&id)).into(), version: clean(&version) }))
}

pub fn read_disks() -> anyhow::Result<Vec<Disk>> {
    wmi::limited(query_disks)
}

fn query_disks() -> anyhow::Result<Vec<Disk>> {
    let services = wmi::connect(r"ROOT\CIMV2")?.with_context(|| t!("WMI nicht verfügbar", "WMI not available"))?;
    let rows = wmi::query(&services, "SELECT Model, FirmwareRevision FROM Win32_DiskDrive WHERE InterfaceType <> 'USB'")?;
    // Kartenleser ohne Karte haben keine Angaben.
    Ok(rows
        .iter()
        .filter_map(|r| {
            let (model, firmware) = (wmi::text(r, "Model").ok()?, wmi::text(r, "FirmwareRevision").ok()?);
            Some(Disk { model: model.trim().into(), firmware: firmware.trim().into() })
        })
        .collect())
}

fn numbers(version: &str) -> Option<Vec<u32>> {
    version.split('.').map(|p| p.parse().ok()).collect()
}

/// Verglichen wird nur bei gleicher Hauptversion, andere Chips zählen anders.
pub fn tpm_offer<'a>(tpm: &Tpm, packages: &[&'a CatalogPackage]) -> Option<(&'a CatalogPackage, Comparison)> {
    let package = packages.iter().find(|p| p.name.contains(&tpm.vendor) && p.name.contains("TPM"))?;
    let comparison = match (numbers(&tpm.version), numbers(&package.version)) {
        (Some(have), Some(offered)) if have[0] == offered[0] => {
            if offered > have { Comparison::Newer(package.version.clone()) } else { Comparison::Current }
        }
        _ => Comparison::Different(package.version.clone()),
    };
    Some((package, comparison))
}

/// Angaben aus der CVA-Datei, der Beschreibung eines HP-Pakets
#[derive(Debug, Default)]
pub struct SsdPackage {
    version: String,
    /// Beschreibungen mit der genauen Modellnummer
    devices: Vec<String>,
}

pub fn parse_cva(cva: &str) -> SsdPackage {
    let mut package = SsdPackage::default();
    let mut section = "";
    for line in cva.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
        } else if let Some((key, value)) = line.split_once('=') {
            match section {
                "[General]" if key.trim() == "Version" => package.version = value.trim().into(),
                "[Devices]" => package.devices.push(value.trim().trim_matches('"').into()),
                _ => {}
            }
        }
    }
    package
}

impl SsdPackage {
    /// `None`, wenn das Paket dieses Modell nicht nennt.
    pub fn offer(&self, disk: &Disk) -> Option<Comparison> {
        // Nur die Modellnummer zählt, etwa „MZVL4512HBJD-00BH1“, nicht der Hersteller.
        let is_number = |w: &&str| w.len() >= 8 && w.chars().any(|c| c.is_ascii_digit());
        let listed = disk.model.split_whitespace().filter(is_number).any(|number| {
            self.devices.iter().flat_map(|d| d.split_whitespace()).any(|w| w.eq_ignore_ascii_case(number))
        });
        if !listed {
            return None;
        }
        // Manche Pakete nennen mehrere Stände, etwa „HPS3/HPS3T“.
        let current = self.version.split('/').any(|v| v.trim().eq_ignore_ascii_case(&disk.firmware));
        Some(if current { Comparison::Current } else { Comparison::Different(self.version.clone()) })
    }
}

/// Die CVA-Datei dient nur der Anzeige, sie ist nicht signiert.
pub fn fetch_ssd_package(package: &CatalogPackage) -> anyhow::Result<SsdPackage> {
    let url = package.url.strip_suffix(".exe").with_context(|| t!("unerwartete Adresse", "unexpected address"))?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("paket.cva");
    get_to_file(&format!("{url}.cva"), &file, 0, None)?;
    Ok(parse_cva(&String::from_utf8_lossy(&std::fs::read(file)?)))
}
