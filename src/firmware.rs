//! BIOS-Update mit dem Werkzeug aus dem HP-Paket. Getrennt von der Treiberinstallation.

use crate::bitlocker::BitLocker;
use crate::catalog::{BiosDetail, CatalogPackage};
use crate::outcome::DriverResult;
use crate::package::{EXTRACT_TIMEOUT, download, extract, verify_hp_signature};
use crate::runner::RunResult;
use crate::system::require_space;
use anyhow::Context;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

pub const BIOS_TOOLS: [&str; 2] = ["HpFirmwareUpdRec.exe", "HpFirmwareUpdRec64.exe"];
pub const PATIENCE: Duration = Duration::from_secs(45 * 60);

const WARNING_DE: &str = "\
************************************************************************
*  WARNUNG: BIOS-UPDATE                                                *
*                                                                      *
*  - Gerät nicht ausschalten und nicht vom Strom trennen, auch nicht   *
*    beim folgenden Neustart. Er kann mehrere Minuten dauern, der      *
*    Bildschirm bleibt dabei zeitweise schwarz.                        *
*  - Ein Abbruch kann das Gerät unbrauchbar machen.                    *
*  - BitLocker wird bis zum Neustart ausgesetzt. Den                   *
*    Wiederherstellungsschlüssel vorher bereithalten.                  *
*  - Ein Update lässt sich je nach Modell nicht rückgängig machen.     *
************************************************************************";

const WARNING_EN: &str = "\
************************************************************************
*  WARNING: BIOS UPDATE                                                *
*                                                                      *
*  - Do not switch off or unplug the device, not even during the       *
*    following restart. It can take several minutes, and the screen    *
*    stays black for part of the time.                                 *
*  - An interruption can make the device unusable.                     *
*  - BitLocker is suspended until the restart. Have the recovery key   *
*    ready beforehand.                                                 *
*  - Depending on the model, an update cannot be undone.               *
************************************************************************";

pub fn warning() -> &'static str {
    if crate::lang::is_english() { WARNING_EN } else { WARNING_DE }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiosState {
    /// Gleich alt oder neuer als bei HP
    Current,
    Outdated,
}

pub(crate) fn version_parts(version: &str) -> anyhow::Result<Vec<u32>> {
    version
        .split('.')
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()
        .with_context(|| t!("BIOS-Version „{version}“ nicht lesbar", "BIOS version \"{version}\" not readable"))
}

/// `installed` hat bei HP die Form `U23 Ver. 02.24.01`.
pub fn bios_state(installed: &str, offered: &BiosDetail) -> anyhow::Result<BiosState> {
    let (family, version) = installed
        .split_once(" Ver. ")
        .with_context(|| t!("Installierte BIOS-Version „{installed}“ nicht lesbar", "Installed BIOS version \"{installed}\" not readable"))?;
    if !family.trim().eq_ignore_ascii_case(&offered.family) {
        fail!("BIOS-Familie passt nicht: installiert {family}, bei HP {}", "BIOS family does not match: installed {family}, at HP {}", offered.family);
    }
    let newer = version_parts(&offered.version)? > version_parts(version.trim())?;
    Ok(if newer { BiosState::Outdated } else { BiosState::Current })
}

/// Akzeptiert nur Aufrufe, die weder fragen noch neu starten noch zurückstufen.
pub fn flash_command(silent_install: &str) -> anyhow::Result<(String, Vec<String>)> {
    let mut words = silent_install.split_whitespace().map(|w| w.trim_matches('"').to_string());
    let exe = words.next().unwrap_or_default();
    let args: Vec<String> = words.collect();
    let known = BIOS_TOOLS.iter().any(|n| n.eq_ignore_ascii_case(&exe));
    let has = |a: &str| args.iter().any(|x| x == a);
    if !known || !has("-s") || !has("-r") || args.iter().any(|a| !["-s", "-b", "-r"].contains(&a.as_str())) {
        fail!("HP nennt für dieses Modell keinen unterstützten stillen Aufruf („{silent_install}“)", "HP lists no supported silent call for this model (\"{silent_install}\")");
    }
    Ok((exe, args))
}

/// Bedeutung laut `[ReturnCode]` in der CVA-Datei des Pakets.
pub fn flash_result(r: RunResult) -> DriverResult {
    let text = match r {
        RunResult::Exited(3010) => return DriverResult::InstalledRebootRequired,
        RunResult::Exited(282 | 273) => return DriverResult::NotNeeded,
        RunResult::Exited(128) => {
            t!("BIOS-Passwort fehlt oder ist falsch, siehe --password-file (Code 128)", "BIOS password missing or wrong, see --password-file (code 128)")
        }
        RunResult::Exited(290) => t!("BitLocker ließ sich nicht aussetzen (Code 290)", "BitLocker could not be suspended (code 290)"),
        RunResult::Exited(1602) => {
            t!("Voraussetzung nicht erfüllt, vermutlich ist zuerst eine Zwischenversion nötig (Code 1602)", "Requirement not met, probably an intermediate version is needed first (code 1602)")
        }
        RunResult::Exited(3011) => t!("vorbereitetes Update zurückgenommen, Neustart nötig (Code 3011)", "prepared update rolled back, restart required (code 3011)"),
        RunResult::Exited(code) => t!("HP-BIOS-Werkzeug meldet Code {code}", "HP BIOS tool reports code {code}"),
        RunResult::TimedOut => t!(
            "nach {} Minuten nicht fertig. Das Werkzeug läuft weiter, Gerät nicht ausschalten", "not finished after {} minutes. The tool keeps running, do not switch off the device",
            PATIENCE.as_secs() / 60
        ),
    };
    DriverResult::Failed(text)
}

fn require_mains() -> anyhow::Result<()> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status) }.with_context(|| t!("Stromversorgung nicht lesbar", "power status not readable"))?;
    // 0 heißt Akku. PCs ohne Akku melden 1 oder unbekannt (255).
    if status.ACLineStatus == 0 {
        fail!("Netzteil nicht angeschlossen, BIOS-Update nicht gestartet", "Power adapter not connected, BIOS update not started");
    }
    Ok(())
}

/// Lädt und prüft das Paket. Liefert Programm und Argumente, startet aber nichts.
pub fn prepare_bios(package: &CatalogPackage, work: &Path) -> anyhow::Result<(PathBuf, Vec<OsString>)> {
    let (exe, args) = flash_command(&package.silent_install)?;
    require_space(work, package.size * 4 + 500_000_000)?;
    let softpaq = download(package, work, None)?;
    verify_hp_signature(&softpaq)?;
    let dir = work.join("bios");
    extract(&softpaq, &dir, EXTRACT_TIMEOUT)?;
    let exe = dir.join(exe);
    verify_hp_signature(&exe)?;
    Ok((exe, args.into_iter().map(Into::into).collect()))
}

/// Alle Prüfungen vor dem Schreiben. Liefert Programm und Argumente, startet aber nichts.
pub fn prepare_flash(
    package: &CatalogPackage,
    password_file: Option<&Path>,
    bitlocker: &BitLocker,
    work: &Path,
    log: &mut dyn FnMut(&str),
) -> anyhow::Result<(PathBuf, Vec<OsString>)> {
    let mut extra: Vec<OsString> = Vec::new();
    if let Some(file) = password_file {
        let file = std::path::absolute(file)?;
        if !file.is_file() {
            fail!("Passwortdatei {} nicht gefunden", "password file {} not found", file.display());
        }
        let mut arg = OsString::from("-p");
        arg.push(file);
        extra.push(arg);
    }
    require_mains()?;
    log(&t!("Lade {} {} {}", "Loading {} {} {}", package.id, package.name, package.version));
    let (exe, mut args) = prepare_bios(package, work)?;
    // Nennt HP den Schalter zum Aussetzen von BitLocker nicht, ergänzen wir ihn.
    if matches!(bitlocker, BitLocker::On { .. }) && !args.iter().any(|a| a == "-b") {
        args.push("-b".into());
    }
    args.extend(extra);
    // Der Download kann dauern, inzwischen könnte das Netzteil fehlen.
    require_mains()?;
    Ok((exe, args))
}
