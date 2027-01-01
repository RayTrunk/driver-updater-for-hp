//! Konsole, Log und JSON.

use crate::manifest::DriverEntry;
use crate::outcome::{DriverResult, REBOOT_REQUIRED};
use crate::select::{Candidate, Reason};
use crate::system::{OsId, SystemInfo};
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Aktuelle Zeit in UTC nach RFC 3339, auf Sekunden genau.
pub fn timestamp() -> String {
    let now = OffsetDateTime::now_utc();
    now.replace_nanosecond(0).unwrap_or(now).format(&Rfc3339).unwrap_or_default()
}

pub fn version_text(v: [u16; 4]) -> String {
    v.map(|n| n.to_string()).join(".")
}

fn date_text((year, month, day): (u16, u8, u8)) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

/// Installierter und angebotener Stand für die Anzeige. Windows vergleicht zuerst das Datum.
/// Es steht dabei, wenn die Version allein nicht zeigt, warum der Treiber neuer ist.
pub fn change_text(c: &Candidate) -> (String, String) {
    let info = &c.driver.info;
    let available = version_text(info.version);
    match &c.installed {
        // Der vorhandene Treiber ist hier oft ein ganz anderer, seine Version sagt nichts aus.
        _ if c.reason == Reason::Unclear => ("-".into(), available),
        None => ("-".into(), available),
        Some(i) if info.version <= i.version => (
            format!("{} ({})", version_text(i.version), date_text(i.date)),
            format!("{available} ({})", date_text(info.date)),
        ),
        Some(i) => (version_text(i.version), available),
    }
}

/// Wichtigkeit laut HP für die Anzeige, unbekannte Angaben unverändert
pub fn release_type_text(release_type: &str) -> String {
    match release_type {
        "critical" => t!("kritisch", "critical"),
        "recommended" => t!("empfohlen", "recommended"),
        "routine" => t!("Routine", "routine"),
        other => other.into(),
    }
}

#[derive(Serialize)]
struct DriverLine {
    inf: String,
    package_id: String,
    version: String,
    result: &'static str,
    message: String,
}

#[derive(Serialize)]
struct Summary<'a> {
    exit_code: i32,
    reboot_required: bool,
    computer_name: Option<&'a str>,
    bios_version: Option<&'a str>,
    platform_id: Option<&'a str>,
    model: Option<&'a str>,
    os: Option<String>,
    started: &'a str,
    finished: String,
    drivers: &'a [DriverLine],
}

#[derive(Serialize)]
struct ScanLine<'a> {
    device: &'a str,
    status: &'static str,
    installed: Option<String>,
    installed_date: Option<String>,
    available: String,
    available_date: String,
    package_id: &'a str,
    package_name: &'a str,
    release_type: Option<&'a str>,
}

/// Ergebnis von `scan` als JSON
pub fn write_scan_json(
    path: &Path,
    sys: &SystemInfo,
    catalog_os: Option<&OsId>,
    candidates: &[Candidate],
    failures: &[(String, String)],
    complete: bool,
    exit_code: i32,
) -> anyhow::Result<()> {
    let drivers: Vec<ScanLine> = candidates
        .iter()
        .map(|c| ScanLine {
            device: &c.device,
            status: match c.reason {
                Reason::Missing => "missing",
                Reason::Newer => "outdated",
                Reason::Unclear => "windows_decides",
            },
            installed: c.installed.as_ref().map(|i| version_text(i.version)),
            installed_date: c.installed.as_ref().map(|i| date_text(i.date)),
            available: version_text(c.driver.info.version),
            available_date: date_text(c.driver.info.date),
            package_id: &c.driver.package_id,
            package_name: &c.driver.package_name,
            release_type: Some(c.driver.release_type.as_str()).filter(|r| !r.is_empty()),
        })
        .collect();
    let failures: Vec<_> =
        failures.iter().map(|(id, m)| serde_json::json!({ "package_id": id, "message": m })).collect();
    let summary = serde_json::json!({
        "exit_code": exit_code,
        "complete": complete,
        "updates_available": candidates.iter().any(|c| c.reason != Reason::Unclear),
        "computer_name": sys.computer_name,
        "bios_version": sys.bios_version,
        "platform_id": sys.platform_id,
        "model": sys.model,
        "os": sys.os.to_string(),
        "catalog_os": catalog_os.map(ToString::to_string),
        "created": timestamp(),
        "drivers": drivers,
        "failures": failures,
    });
    create_parent(path);
    fs::write(path, serde_json::to_vec_pretty(&summary)?)?;
    Ok(())
}

pub struct Report {
    silent: bool,
    log: Option<File>,
    json: Option<PathBuf>,
    started: String,
    drivers: Vec<DriverLine>,
    reboot: bool,
}

fn create_parent(path: &Path) {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).ok();
    }
}

impl Report {
    /// Ein nicht beschreibbares Log verhindert die Installation nicht.
    pub fn new(silent: bool, log: &Path, json: Option<&Path>) -> Report {
        create_parent(log);
        let file = OpenOptions::new().create(true).append(true).open(log);
        let mut report = Report {
            silent,
            log: None,
            json: json.map(Path::to_path_buf),
            started: timestamp(),
            drivers: Vec::new(),
            reboot: false,
        };
        match file {
            Ok(mut f) => {
                // Mit BOM erkennt auch Windows PowerShell 5.1 die Umlaute.
                if f.metadata().is_ok_and(|m| m.len() == 0) {
                    f.write_all("\u{feff}".as_bytes()).ok();
                }
                report.log = Some(f);
            }
            Err(e) => report.line(&t!("Hinweis: Log {} nicht beschreibbar ({e})", "Note: log {} not writable ({e})", log.display())),
        }
        report
    }

    pub fn line(&mut self, text: &str) {
        if !self.silent {
            // Eine geschlossene Konsole darf den Lauf nicht abbrechen.
            writeln!(std::io::stdout(), "{text}").ok();
        }
        if let Some(log) = &mut self.log {
            writeln!(log, "{} {text}", timestamp()).ok();
        }
    }

    pub fn driver(&mut self, d: &DriverEntry, r: &DriverResult) {
        let version = version_text(d.info.version);
        let label = format!("{} {version} ({})", d.inf, d.package_name);
        self.record(d.inf.clone(), d.package_id.clone(), version, &label, r);
    }

    /// Ergebnis für ein ganzes Paket, etwa das BIOS
    pub fn package(&mut self, id: &str, name: &str, version: &str, r: &DriverResult) {
        self.record(String::new(), id.into(), version.into(), &format!("{id} {name} {version}"), r);
    }

    /// Paket, das sich nicht laden oder entpacken ließ
    pub fn package_failed(&mut self, id: &str, message: &str) {
        let result = DriverResult::Failed(message.into());
        self.record(String::new(), id.into(), String::new(), id, &result);
    }

    fn record(&mut self, inf: String, package_id: String, version: String, label: &str, r: &DriverResult) {
        let (result, text, message) = match r {
            DriverResult::Installed => ("installed", t!("installiert", "installed"), String::new()),
            DriverResult::InstalledRebootRequired => {
                self.reboot = true;
                ("installed_reboot_required", t!("installiert, Neustart nötig", "installed, restart required"), String::new())
            }
            DriverResult::NotNeeded => ("not_needed", t!("nicht nötig", "not needed"), String::new()),
            DriverResult::Skipped(m) => ("skipped", t!("ausgelassen", "skipped"), m.clone()),
            DriverResult::Failed(m) => ("failed", t!("FEHLER", "ERROR"), m.clone()),
        };
        let separator = if message.is_empty() { "" } else { ": " };
        self.line(&format!("  {label}: {text}{separator}{message}"));
        self.drivers.push(DriverLine { inf, package_id, version, result, message });
    }

    pub fn finish(&mut self, sys: Option<&SystemInfo>, exit_code: i32) {
        let count = |r: &str| self.drivers.iter().filter(|d| d.result.starts_with(r)).count();
        let skipped = match count("skipped") {
            0 => String::new(),
            n => t!("{n} ausgelassen, ", "{n} skipped, "),
        };
        let text = t!(
            "Fertig: {} installiert, {} nicht nötig, {skipped}{} Fehler{}. Exitcode {exit_code}", "Done: {} installed, {} not needed, {skipped}{} errors{}. Exit code {exit_code}",
            count("installed"),
            count("not_needed"),
            count("failed"),
            if self.reboot { t!(", Neustart nötig", ", restart required") } else { String::new() },
        );
        self.line(&text);
        let Some(path) = self.json.take() else { return };
        let summary = Summary {
            exit_code,
            reboot_required: self.reboot || exit_code == REBOOT_REQUIRED,
            computer_name: sys.and_then(|s| s.computer_name.as_deref()),
            bios_version: sys.and_then(|s| s.bios_version.as_deref()),
            platform_id: sys.map(|s| s.platform_id.as_str()),
            model: sys.map(|s| s.model.as_str()),
            os: sys.map(|s| s.os.to_string()),
            started: &self.started,
            finished: timestamp(),
            drivers: &self.drivers,
        };
        create_parent(&path);
        let written = serde_json::to_vec_pretty(&summary)
            .map_err(anyhow::Error::from)
            .and_then(|v| Ok(fs::write(&path, v)?));
        if let Err(e) = written {
            self.line(&t!("Hinweis: JSON {} nicht beschreibbar ({e})", "Note: JSON {} not writable ({e})", path.display()));
        }
    }
}
