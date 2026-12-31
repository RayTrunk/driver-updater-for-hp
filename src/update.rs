//! Aktualisiert das Programm selbst aus den GitHub-Releases, nur auf ausdrücklichen Befehl.

use crate::package::{final_url, get_to_file, sha256_file};
use crate::runner::{RunResult, run_with_output};
use crate::system::WorkDir;
use anyhow::Context;
use minisign_verify::{PublicKey, Signature};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const EXE: &str = "drivercli.exe";
/// Öffentliche minisign-Schlüssel des Herausgebers. Der geheime liegt nicht auf GitHub, ein
/// übernommenes Konto kann deshalb keine Updates verteilen.
pub const PUBLIC_KEYS: &[&str] = &["RWT/69CdxVzbphkZhPYLOYd9m8Gag+A6sEcK6GyoVoL1NF+3U9Bwf/Us"];
/// Nur für das Zeitlimit des Downloads
const EXPECTED_SIZE: u64 = 10_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl FromStr for Version {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> anyhow::Result<Version> {
        let parts: Option<Vec<u32>> = s
            .split('.')
            .map(|p| p.parse().ok().filter(|_| p.bytes().all(|b| b.is_ascii_digit())))
            .collect();
        parts
            .and_then(|p| p.try_into().ok())
            .map(Version)
            .with_context(|| t!("Versionsnummer „{s}“ nicht lesbar", "version number \"{s}\" not readable"))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

pub fn current_version() -> anyhow::Result<Version> {
    env!("CARGO_PKG_VERSION").parse()
}

/// Ziel der Weiterleitung von `releases/latest`, z. B. `…/releases/tag/v0.5.0`
pub fn version_from_url(url: &str) -> anyhow::Result<Version> {
    url.strip_prefix(REPOSITORY)
        .and_then(|rest| rest.strip_prefix("/releases/tag/v"))
        .with_context(|| t!("Kein Release gefunden ({url})", "no release found ({url})"))?
        .parse()
}

/// Nutzt die Webseite, weil GitHubs API je Internetanschluss nur 60 Abfragen in der Stunde
/// erlaubt. Hinter einem Firmenanschluss wäre das schnell aufgebraucht.
pub fn latest_version() -> anyhow::Result<Version> {
    version_from_url(&final_url(&format!("{REPOSITORY}/releases/latest"))?)
}

/// Erste Angabe der Datei, Format wie bei `sha256sum`
pub fn parse_checksum(text: &str) -> anyhow::Result<String> {
    text.split_whitespace()
        .next()
        .filter(|sum| sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_uppercase)
        .with_context(|| t!("Prüfsumme nicht lesbar", "checksum not readable"))
}

/// Gültig ist die Unterschrift mit einem der Schlüssel, so lässt sich einer ablösen.
pub fn verify_signature(file: &[u8], signature: &str, keys: &[&str]) -> anyhow::Result<()> {
    if keys.is_empty() {
        fail!("Diese Ausgabe enthält keinen Schlüssel für Updates", "this build contains no key for updates");
    }
    let signature = Signature::decode(signature)
        .map_err(|e| error!("Signatur nicht lesbar ({e})", "signature not readable ({e})"))?;
    let valid = |key: &&str| PublicKey::from_base64(key).is_ok_and(|k| k.verify(file, &signature, false).is_ok());
    if !keys.iter().any(valid) {
        fail!("Signatur ungültig, die Datei stammt nicht vom Herausgeber", "invalid signature, the file does not come from the publisher");
    }
    Ok(())
}

/// Lädt die EXE nach `dir`, prüft Signatur und Prüfsumme und erst danach die Versionsangabe,
/// denn dafür muss die Datei starten. Die Version verhindert, dass eine alte, gültig
/// signierte Datei als neue ausgegeben wird.
pub fn download_version(version: Version, dir: &Path, keys: &[&str]) -> anyhow::Result<(PathBuf, String)> {
    let base = format!("{REPOSITORY}/releases/download/v{version}/{EXE}");
    let sum_file = dir.join("sha256.txt");
    get_to_file(&format!("{base}.sha256"), &sum_file, 0, None)?;
    let expected = parse_checksum(&String::from_utf8_lossy(&fs::read(&sum_file)?))?;
    let exe = dir.join(EXE);
    if get_to_file(&base, &exe, EXPECTED_SIZE, None)? != expected {
        fail!("Prüfsumme stimmt nicht", "checksum mismatch");
    }
    let signature_file = dir.join("signature.txt");
    get_to_file(&format!("{base}.minisig"), &signature_file, 0, None)
        .with_context(|| t!("Signatur nicht ladbar", "signature cannot be downloaded"))?;
    verify_signature(&fs::read(&exe)?, &String::from_utf8_lossy(&fs::read(&signature_file)?), keys)?;
    let (result, output) = run_with_output(&exe, &["--version".into()], Duration::from_secs(30))?;
    if result != RunResult::Exited(0) || output.trim() != format!("drivercli {version}") {
        fail!("Die geladene Datei meldet sich nicht als Version {version}", "the downloaded file does not identify as version {version}");
    }
    Ok((exe, expected))
}

fn with_suffix(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// Eine laufende EXE lässt sich unter Windows umbenennen, aber nicht löschen. Die alte Datei
/// bleibt deshalb als `.old` liegen, bis das Programm das nächste Mal startet.
pub fn replace_exe(new: &Path, checksum: &str, exe: &Path) -> anyhow::Result<()> {
    let (staged, old) = (with_suffix(exe, ".new"), with_suffix(exe, ".old"));
    let staging = fs::copy(new, &staged)
        .with_context(|| t!("{} nicht beschreibbar", "{} not writable", staged.display()))
        .and_then(|_| {
            if sha256_file(&staged)? != checksum {
                fail!("Prüfsumme stimmt nicht", "checksum mismatch");
            }
            if old.exists() {
                fs::remove_file(&old)
                    .with_context(|| t!("{} nicht löschbar", "{} cannot be deleted", old.display()))?;
            }
            fs::rename(exe, &old)
                .with_context(|| t!("{} nicht ersetzbar", "{} cannot be replaced", exe.display()))
        });
    if let Err(e) = staging {
        fs::remove_file(&staged).ok();
        return Err(e);
    }
    fs::rename(&staged, exe).or_else(|e| {
        // Ohne die alte Datei stünde der Rechner ganz ohne Programm da.
        fs::rename(&old, exe).ok();
        fs::remove_file(&staged).ok();
        Err(e).with_context(|| t!("{} nicht ersetzbar", "{} cannot be replaced", exe.display()))
    })
}

/// Winget legt portable Programme unter `WinGet\Packages` ab und startet sie über eine
/// Verknüpfung in `WinGet\Links`. Ersetzen würden wir womöglich nur die Verknüpfung.
pub fn in_winget_folder(exe: &Path) -> bool {
    let parts: Vec<String> = exe.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
    parts.windows(2).any(|w| w[0] == "winget" && (w[1] == "packages" || w[1] == "links"))
}

pub fn managed_by_winget() -> bool {
    std::env::current_exe().is_ok_and(|exe| {
        in_winget_folder(&exe) || fs::canonicalize(&exe).is_ok_and(|target| in_winget_folder(&target))
    })
}

/// Entfernt die Vorgängerversion eines früheren Updates.
pub fn remove_old_exe() {
    if let Ok(exe) = std::env::current_exe() {
        fs::remove_file(with_suffix(&exe, ".old")).ok();
    }
}

pub fn install_version(version: Version) -> anyhow::Result<()> {
    let exe = std::env::current_exe()?;
    let work = WorkDir::create()?;
    let (new, checksum) = download_version(version, work.path(), PUBLIC_KEYS)?;
    replace_exe(&new, &checksum, &exe)
}
