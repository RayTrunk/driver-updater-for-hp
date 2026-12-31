//! Merkt sich je Paket die enthaltenen Treiber und ob es für die vorhandenen Geräte
//! erledigt ist. Unveränderte Pakete müssen dadurch nicht erneut geladen werden.
//! Installiert wird nie aus diesen Angaben, sondern nur aus frisch geprüften Paketen.

use crate::devices::Device;
use crate::manifest::DriverEntry;
use crate::package::sha256_text;
use crate::select::select_drivers;
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::Path;

/// Erhöhen, sobald sich Format oder INF-Auswertung ändern.
const SCHEMA: u32 = 1;

/// Schlüssel ist die SHA-256-Summe des Pakets aus dem HP-Katalog.
#[derive(Debug, Serialize, Deserialize)]
pub struct Cache {
    schema: u32,
    packages: HashMap<String, Vec<DriverEntry>>,
    settled: HashMap<String, String>,
}

impl Default for Cache {
    fn default() -> Self {
        Cache { schema: SCHEMA, packages: HashMap::new(), settled: HashMap::new() }
    }
}

fn settled_key(sha: &str, skip: &[String]) -> String {
    let mut skip: Vec<String> = skip.iter().map(|s| s.trim().to_lowercase()).collect();
    skip.sort();
    skip.dedup();
    format!("{sha}|{}", skip.join(","))
}

/// Zustand der Geräte, zu denen eine INF des Pakets passt.
fn fingerprint(drivers: &[DriverEntry], devices: &[Device]) -> String {
    let fits = |device: &&Device| {
        drivers.iter().any(|d| d.info.hardware_ids.iter().any(|id| device.ids.contains(id)))
    };
    let mut states: Vec<String> =
        devices.iter().filter(fits).map(|d| format!("{:?}{:?}", d.ids, d.installed)).collect();
    states.sort();
    sha256_text(&states.join("\n"))
}

impl Cache {
    /// Eine fehlende oder unlesbare Datei ergibt einen leeren Cache.
    pub fn load(file: &Path) -> Cache {
        fs::read(file)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Cache>(&bytes).ok())
            .filter(|c| c.schema == SCHEMA)
            .unwrap_or_default()
    }

    pub fn save(&self, file: &Path) -> anyhow::Result<()> {
        let dir = file.parent().with_context(|| t!("Cache ohne Ordner", "cache without folder"))?;
        fs::create_dir_all(dir)?;
        let mut part = tempfile::NamedTempFile::new_in(dir)?;
        part.write_all(&serde_json::to_vec(self)?)?;
        part.persist(file)?;
        Ok(())
    }

    pub fn drivers(&self, sha: &str) -> Option<&[DriverEntry]> {
        self.packages.get(sha).map(Vec::as_slice)
    }

    pub fn insert(&mut self, sha: &str, drivers: Vec<DriverEntry>) {
        self.packages.insert(sha.into(), drivers);
    }

    /// Entfernt Pakete, die nicht mehr im Katalog stehen.
    pub fn retain(&mut self, shas: &[&str]) {
        self.packages.retain(|sha, _| shas.contains(&sha.as_str()));
        self.settled.retain(|key, _| key.split_once('|').is_some_and(|(sha, _)| shas.contains(&sha)));
    }

    pub fn needs_package(&self, sha: Option<&str>, devices: &[Device], skip: &[String]) -> bool {
        let Some((sha, drivers)) = sha.and_then(|s| Some((s, self.drivers(s)?))) else { return true };
        !select_drivers(drivers, devices, skip).is_empty() && !self.is_settled(sha, devices, skip)
    }

    /// `install` hat das Paket geprüft, und die betroffenen Geräte sind seitdem unverändert.
    pub fn is_settled(&self, sha: &str, devices: &[Device], skip: &[String]) -> bool {
        self.drivers(sha).is_some_and(|drivers| {
            self.settled.get(&settled_key(sha, skip)) == Some(&fingerprint(drivers, devices))
        })
    }

    /// Merkt das Paket als erledigt, aber nur, wenn jede jetzt passende INF in `done`
    /// steht. Ein Gerät kann erst nach dem letzten Durchgang erschienen sein.
    pub fn settle(&mut self, sha: &str, devices: &[Device], skip: &[String], done: &HashSet<&str>) {
        if let Some(drivers) = self.packages.get(sha)
            && select_drivers(drivers, devices, skip).iter().all(|c| done.contains(c.driver.inf.as_str()))
        {
            self.settled.insert(settled_key(sha, skip), fingerprint(drivers, devices));
        }
    }
}
