//! Geräte und Treiber abgleichen.

use crate::devices::{Device, InstalledDriver};
use crate::manifest::{DriverEntry, Manifest};
use std::cmp::{Ordering, Reverse};
use std::collections::HashMap;

/// Aufsteigend nach Dringlichkeit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason {
    /// Datum und Version sind nicht vergleichbar, Windows entscheidet.
    Unclear,
    Newer,
    Missing,
}

#[derive(Debug, Clone)]
pub struct Candidate<'a> {
    pub driver: &'a DriverEntry,
    pub device: String,
    pub installed: Option<InstalledDriver>,
    pub reason: Reason,
}

/// `None` nur, wenn Windows den Treiber sicher nicht bevorzugt. Windows bewertet zuerst,
/// wie genau die Geräte-ID passt, danach Datum und Version.
fn reason(driver: &DriverEntry, device: &Device) -> Option<Reason> {
    let Some(installed) = &device.installed else { return Some(Reason::Missing) };
    // Extension-INFs ergänzen den Treiber, ihre Version steht nicht am Gerät.
    if driver.info.class.eq_ignore_ascii_case("Extension")
        || !installed.provider.eq_ignore_ascii_case(&driver.info.provider)
    {
        return Some(Reason::Unclear);
    }
    // Die IDs des Geräts stehen von genau nach allgemein.
    let rank = |matches: &dyn Fn(&String) -> bool| device.ids.iter().position(matches).unwrap_or(usize::MAX);
    let new_rank = rank(&|id| driver.info.hardware_ids.contains(id));
    let old_rank = rank(&|id| *id == installed.matching_id);
    let newer = (driver.info.date, driver.info.version) > (installed.date, installed.version);
    match (newer, new_rank.cmp(&old_rank)) {
        (true, Ordering::Greater) | (false, Ordering::Less) => Some(Reason::Unclear),
        (true, _) => Some(Reason::Newer),
        (false, _) => None,
    }
}

pub fn select<'a>(manifest: &'a Manifest, devices: &[Device], skip_classes: &[String]) -> Vec<Candidate<'a>> {
    select_drivers(&manifest.drivers, devices, skip_classes)
}

/// Jede INF höchstens einmal, neueste zuerst, Netzwerktreiber zuletzt.
pub fn select_drivers<'a>(
    drivers: &'a [DriverEntry],
    devices: &[Device],
    skip_classes: &[String],
) -> Vec<Candidate<'a>> {
    let skipped = |class: &str| skip_classes.iter().any(|c| c.trim().eq_ignore_ascii_case(class));
    let mut by_id: HashMap<&str, Vec<&Device>> = HashMap::new();
    // Auch Erweiterungen anderer Klassen können das Gerät neu starten.
    for device in devices.iter().filter(|d| !skipped(&d.class)) {
        for id in &device.ids {
            by_id.entry(id).or_default().push(device);
        }
    }
    let mut candidates: Vec<Candidate> = drivers
        .iter()
        .filter(|d| !skipped(&d.info.class))
        .filter_map(|driver| {
            let matching = driver.info.hardware_ids.iter().filter_map(|id| by_id.get(id.as_str())).flatten();
            let (reason, device) = matching
                .filter_map(|device| Some((reason(driver, device)?, *device)))
                .max_by_key(|(reason, _)| *reason)?;
            Some(Candidate {
                driver,
                device: device.name.clone(),
                installed: device.installed.clone(),
                reason,
            })
        })
        .collect();
    candidates.sort_by_key(|c| {
        let info = &c.driver.info;
        (info.class.eq_ignore_ascii_case("Net"), Reverse((info.date, info.version)))
    });
    candidates
}
