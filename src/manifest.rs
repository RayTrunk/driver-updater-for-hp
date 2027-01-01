//! Treiberordner und Manifest.
//!
//! Aufbau: `<Ordner>\<Platform-ID>\<OS>\manifest.json` und `...\<SoftPaq>\`

use crate::catalog::CatalogPackage;
use crate::inf::{InfInfo, parse_inf};
use crate::outcome::AppError;
use crate::package::{EXTRACT_TIMEOUT, download, expired, extract, sha256_file, verify_hp_signature};
use crate::report::timestamp;
use crate::system::{OsId, require_space};
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

const SCHEMA: u32 = 1;
/// Bleibt für Windows frei.
const SPACE_RESERVE: u64 = 500_000_000;
const FILE_NAME: &str = "manifest.json";

/// Alle Pfade sind relativ zum Ordner des Manifests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    pub platform_id: String,
    pub os: String,
    pub created: String,
    pub drivers: Vec<DriverEntry>,
    pub files: Vec<FileHash>,
    /// Beim Vorbereiten gescheiterte Pakete: ID und Grund
    pub failures: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverEntry {
    pub package_id: String,
    pub package_name: String,
    /// Wichtigkeit laut HP. Fehlt in Ordnern, die Version 0.5 vorbereitet hat.
    #[serde(default)]
    pub release_type: String,
    pub inf: String,
    pub info: InfInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileHash {
    pub path: String,
    pub sha256: String,
}

impl Manifest {
    pub fn new(platform: &str, os: &OsId) -> Manifest {
        Manifest {
            schema: SCHEMA,
            platform_id: platform.to_lowercase(),
            os: os.to_string(),
            created: timestamp(),
            drivers: Vec::new(),
            files: Vec::new(),
            failures: Vec::new(),
        }
    }
}

pub fn store_dir(root: &Path, platform: &str, os: &OsId) -> PathBuf {
    root.join(platform.to_lowercase()).join(os.to_string())
}

fn is_inf(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("inf"))
}

/// Alle Dateien unterhalb von `dir`, sortiert.
fn walk(dir: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let (mut files, mut stack) = (Vec::new(), vec![dir.to_path_buf()]);
    while let Some(d) = stack.pop() {
        for entry in fs::read_dir(&d).with_context(|| t!("{} nicht lesbar", "{} not readable", d.display()))? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                stack.push(entry.path());
            } else {
                files.push(entry.path());
            }
        }
    }
    files.sort();
    Ok(files)
}

/// Übernimmt nur Ordner mit installierbaren INF-Dateien, also kein HP-Setup und keine
/// Firmware. Liefert `false`, wenn das Paket keine solchen Dateien enthält.
///
/// `link` spart den Platz für eine zweite Kopie. Nur innerhalb des Arbeitsordners erlaubt,
/// denn verknüpfte Dateien behalten dessen eingeschränkte Zugriffsrechte.
pub fn store_package(extracted: &Path, base: &Path, id: &str, link: bool) -> anyhow::Result<bool> {
    let files = walk(extracted)?;
    let mut dirs: Vec<&Path> = Vec::new();
    for inf in files.iter().filter(|f| is_inf(f)) {
        let firmware = parse_inf(&fs::read(inf)?).is_ok_and(|i| i.is_firmware());
        let dir = inf.parent().with_context(|| t!("INF ohne Ordner", "INF without folder"))?;
        if !firmware && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    if dirs.is_empty() {
        return Ok(false);
    }
    // Eigener Name je Lauf, damit sich gleichzeitige Läufe nicht stören.
    let part = tempfile::Builder::new().prefix(".teil-").tempdir_in(base)?;
    for file in files.iter().filter(|f| dirs.iter().any(|d| f.starts_with(d))) {
        let target = part.path().join(file.strip_prefix(extracted)?);
        fs::create_dir_all(target.parent().with_context(|| t!("Ziel ohne Ordner", "target without folder"))?)?;
        if !link || fs::hard_link(file, &target).is_err() {
            fs::copy(file, &target).with_context(|| t!("{} nicht kopierbar", "{} cannot be copied", target.display()))?;
        }
    }
    let target = base.join(id);
    match fs::rename(part.path(), &target) {
        Err(e) if !target.exists() => Err(e.into()),
        // Schon vorhanden heißt: Ein anderer Lauf war schneller.
        _ => Ok(true),
    }
}

pub fn index_package(
    base: &Path,
    id: &str,
    name: &str,
    release_type: &str,
    log: &mut dyn FnMut(&str),
) -> anyhow::Result<(Vec<DriverEntry>, Vec<FileHash>)> {
    let (mut drivers, mut hashes) = (Vec::new(), Vec::new());
    for file in walk(&base.join(id))? {
        let path = file.strip_prefix(base)?.to_str().with_context(|| t!("Dateiname nicht lesbar", "file name not readable"))?.to_string();
        if is_inf(&file) {
            match parse_inf(&fs::read(&file)?) {
                Ok(info) if info.is_firmware() => log(&t!("  {path}: Firmware, ausgelassen", "  {path}: firmware, skipped")),
                Ok(info) => drivers.push(DriverEntry {
                    package_id: id.into(),
                    package_name: name.into(),
                    release_type: release_type.into(),
                    inf: path.clone(),
                    info,
                }),
                Err(e) => log(&t!("  {path}: ausgelassen ({e:#})", "  {path}: skipped ({e:#})")),
            }
        }
        hashes.push(FileHash { path, sha256: sha256_file(&file)? });
    }
    Ok((drivers, hashes))
}

#[derive(Debug, Clone)]
pub struct Store {
    pub base: PathBuf,
    pub manifest: Manifest,
    /// Paket-ID und Grund
    pub failures: Vec<(String, String)>,
}

fn add_package(
    p: &CatalogPackage,
    base: &Path,
    work: &Path,
    deadline: Option<Instant>,
    log: &mut dyn FnMut(&str),
) -> anyhow::Result<(Vec<DriverEntry>, Vec<FileHash>)> {
    let stored = base.join(&p.id);
    if !stored.exists() {
        if expired(deadline) {
            fail!("Gesamtzeit überschritten", "total time exceeded");
        }
        log(&t!("Lade {} {} {} ({} MB)", "Loading {} {} {} ({} MB)", p.id, p.name, p.version, p.size.div_ceil(1_000_000)));
        // Paket und entpackte Dateien. Größter bekannter Fall: Intel-Grafik mit Faktor 3,7.
        require_space(work, p.size * 4 + SPACE_RESERVE)?;
        let temp = tempfile::Builder::new().prefix("p").tempdir_in(work)?;
        let exe = download(p, temp.path(), deadline)?;
        verify_hp_signature(&exe)?;
        let extracted = temp.path().join("x");
        extract(&exe, &extracted, EXTRACT_TIMEOUT)?;
        fs::remove_file(&exe).ok();
        if !store_package(&extracted, base, &p.id, base.starts_with(work))? {
            log(&t!("  {} enthält keinen INF-Treiber, ausgelassen", "  {} contains no INF driver, skipped", p.id));
            // Leerer Ordner merkt sich das Ergebnis für den nächsten Lauf.
            fs::create_dir_all(&stored)?;
        }
    }
    index_package(base, &p.id, &p.name, &p.release_type, log)
}

/// Lädt die Pakete und schreibt das Manifest zuletzt. Vorhandene Paketordner werden
/// wiederverwendet, sie entstehen erst durch Umbenennen und sind daher vollständig.
/// Scheitert ein Paket, bleibt ein vorhandenes Manifest unverändert.
#[allow(clippy::too_many_arguments)]
pub fn build_store(
    platform: &str,
    os: &OsId,
    packages: &[CatalogPackage],
    out: &Path,
    work: &Path,
    deadline: Option<Instant>,
    log: &mut dyn FnMut(&str),
) -> anyhow::Result<Store> {
    let base = store_dir(out, platform, os);
    fs::create_dir_all(&base).with_context(|| t!("{} nicht beschreibbar", "{} not writable", base.display()))?;
    let mut manifest = Manifest::new(platform, os);
    let mut failures = Vec::new();
    for p in packages {
        match add_package(p, &base, work, deadline, log) {
            Ok((drivers, files)) => {
                manifest.drivers.extend(drivers);
                manifest.files.extend(files);
            }
            Err(e) => {
                log(&t!("  FEHLER {} {}: {e:#}", "  ERROR {} {}: {e:#}", p.id, p.name));
                failures.push((p.id.clone(), format!("{e:#}")));
            }
        }
    }
    manifest.failures.clone_from(&failures);
    if failures.is_empty() || !base.join(FILE_NAME).exists() {
        save(&base, &manifest)?;
    } else {
        log(&t!("Vorhandenes Manifest bleibt wegen der Fehler unverändert", "Existing manifest left unchanged because of the errors"));
    }
    Ok(Store { base, manifest, failures })
}

pub fn save(base: &Path, manifest: &Manifest) -> anyhow::Result<()> {
    let mut part = tempfile::NamedTempFile::new_in(base)?;
    part.write_all(&serde_json::to_vec(manifest)?)?;
    fs::rename(part.into_temp_path().keep()?, base.join(FILE_NAME))?;
    Ok(())
}

/// Nur Pfade unterhalb des Manifests. Installiert wird als SYSTEM.
fn is_safe(path: &str) -> bool {
    !path.is_empty() && Path::new(path).components().all(|c| matches!(c, Component::Normal(_)))
}

pub fn load(source: &Path, platform: &str, os: &OsId) -> Result<(PathBuf, Manifest), AppError> {
    let damaged = |e: String| AppError::Source(t!("Treiberordner {}: {e}", "Driver folder {}: {e}", source.display()));
    fs::read_dir(source).map_err(|e| damaged(t!("nicht erreichbar ({e})", "not reachable ({e})")))?;
    let base = store_dir(source, platform, os);
    if !base.join(FILE_NAME).is_file() {
        let model = source.join(platform.to_lowercase());
        let mut available: Vec<String> = fs::read_dir(&model)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().join(FILE_NAME).is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        available.sort();
        return Err(AppError::UnknownPlatform(if available.is_empty() {
            t!("Modell {platform} fehlt in {}", "Model {platform} missing in {}", source.display())
        } else {
            t!(
                "{os} fehlt für Modell {platform} in {}. Vorhanden: {}", "{os} missing for model {platform} in {}. Available: {}",
                source.display(),
                available.join(", ")
            )
        }));
    }
    let bytes = fs::read(base.join(FILE_NAME)).map_err(|e| damaged(e.to_string()))?;
    let manifest: Manifest =
        serde_json::from_slice(&bytes).map_err(|e| damaged(t!("Manifest beschädigt ({e})", "manifest damaged ({e})")))?;
    if manifest.schema != SCHEMA {
        return Err(damaged(t!("Manifest-Version {} unbekannt", "manifest version {} unknown", manifest.schema)));
    }
    if manifest.drivers.is_empty() && manifest.failures.is_empty() {
        return Err(damaged(t!("Manifest enthält keine Treiber", "manifest contains no drivers")));
    }
    let paths = manifest.drivers.iter().map(|d| &d.inf).chain(manifest.files.iter().map(|f| &f.path));
    if let Some(p) = paths.into_iter().find(|p| !is_safe(p)) {
        return Err(damaged(t!("unzulässiger Pfad „{p}“", "invalid path \"{p}\"")));
    }
    Ok((base, manifest))
}

/// Kopiert den Ordner der INF nach `dest`, prüft jede Datei und liefert die lokale INF.
pub fn copy_verified(
    base: &Path,
    manifest: &Manifest,
    entry: &DriverEntry,
    dest: &Path,
) -> anyhow::Result<PathBuf> {
    let dir = Path::new(&entry.inf).parent().with_context(|| t!("INF ohne Ordner", "INF without folder"))?;
    for file in manifest.files.iter().filter(|f| Path::new(&f.path).starts_with(dir)) {
        let target = dest.join(&file.path);
        if target.exists() {
            continue; // liegt schon geprüft dort, mehrere INF teilen sich einen Ordner
        }
        fs::create_dir_all(target.parent().with_context(|| t!("Ziel ohne Ordner", "target without folder"))?)?;
        let part = target.with_added_extension("part");
        fs::copy(base.join(&file.path), &part).with_context(|| t!("{} nicht kopierbar", "{} cannot be copied", file.path))?;
        if sha256_file(&part)? != file.sha256 {
            fs::remove_file(&part).ok();
            fail!("{}: Prüfsumme stimmt nicht", "{}: checksum mismatch", file.path);
        }
        fs::rename(&part, &target)?;
    }
    let inf = dest.join(&entry.inf);
    if !inf.is_file() {
        fail!("{} fehlt in der Dateiliste", "{} missing in the file list", entry.inf);
    }
    Ok(inf)
}
