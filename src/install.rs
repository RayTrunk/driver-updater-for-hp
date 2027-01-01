//! Installationsablauf.

use crate::cache::Cache;
use crate::catalog::{CatalogPackage, driver_packages, fetch_driver_catalog};
use crate::devices::{Device, list_devices};
use crate::manifest::{DriverEntry, Store, build_store, copy_verified, load, store_dir};
use crate::outcome::{AppError, DriverResult};
use crate::package::{expired, reachable};
use crate::report::Report;
use crate::runner::{RunResult, run};
use crate::select::select;
use crate::system::{OsId, SystemInfo, system_dir};
use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, Instant};
use windows::Win32::Devices::DeviceAndDriverInstallation::CMP_WaitNoPendingInstallEvents;

/// Manche Geräte erscheinen erst nach dem Treiber eines übergeordneten Geräts.
const MAX_PASSES: usize = 3;
const PNPUTIL_TIMEOUT: Duration = Duration::from_secs(600);

/// Danach startet nichts Neues mehr, der Lauf endet mit Log und Fehlercode.
pub const TOTAL_LIMIT: Duration = Duration::from_secs(2 * 60 * 60);
/// So lange darf das Netz nach einem Netzwerktreiber wegbleiben.
const NETWORK_WAIT: Duration = Duration::from_secs(120);

fn wait_until(limit: Duration, ready: impl Fn() -> bool) {
    let end = Instant::now() + limit;
    while !ready() && Instant::now() < end {
        std::thread::sleep(Duration::from_secs(2));
    }
}

pub trait Host {
    fn devices(&self) -> anyhow::Result<Vec<Device>>;
    fn add_driver(&self, inf: &Path) -> anyhow::Result<RunResult>;
}

pub struct WindowsHost;

impl Host for WindowsHost {
    fn devices(&self) -> anyhow::Result<Vec<Device>> {
        // Laufende Geräteinstallationen abwarten, höchstens eine Minute.
        unsafe { CMP_WaitNoPendingInstallEvents(60_000) };
        list_devices()
    }

    fn add_driver(&self, inf: &Path) -> anyhow::Result<RunResult> {
        let args = ["/add-driver".into(), inf.as_os_str().to_owned(), "/install".into()];
        run(&system_dir()?.join("pnputil.exe"), &args, PNPUTIL_TIMEOUT)
    }
}

pub fn map_pnputil(r: RunResult) -> DriverResult {
    match r {
        RunResult::Exited(0) => DriverResult::Installed,
        RunResult::Exited(259) => DriverResult::NotNeeded,
        RunResult::Exited(3010) => DriverResult::InstalledRebootRequired,
        RunResult::Exited(112) => {
            DriverResult::Failed(t!("zu wenig Speicherplatz auf dem Laufwerk (Code 112)", "not enough disk space (code 112)"))
        }
        RunResult::Exited(code) => DriverResult::Failed(t!("pnputil meldet Code {code}", "pnputil reports code {code}")),
        RunResult::TimedOut => {
            DriverResult::Failed(t!("Zeitlimit von {} s überschritten", "time limit of {} s exceeded", PNPUTIL_TIMEOUT.as_secs()))
        }
    }
}

/// Vorbereiteter Treiberordner. Das Manifest wird nur einmal gelesen, weil ein neuer
/// Netzwerktreiber die Verbindung zur Freigabe trennen kann.
pub struct LocalSource<'a> {
    dir: &'a Path,
    sys: &'a SystemInfo,
    loaded: Option<Store>,
    only: Option<Vec<String>>,
}

impl<'a> LocalSource<'a> {
    pub fn new(dir: &'a Path, sys: &'a SystemInfo) -> Self {
        LocalSource { dir, sys, loaded: None, only: None }
    }

    /// Nur diese Pakete. Gilt ab dem nächsten `stock`.
    pub fn restrict(&mut self, ids: Vec<String>) {
        self.only = Some(ids);
    }

    pub fn stock(&mut self) -> Result<Store, AppError> {
        let mut store = match self.loaded.take() {
            Some(store) => store,
            None => {
                let (base, manifest) = load(self.dir, &self.sys.platform_id, &self.sys.os)?;
                Store { base, failures: manifest.failures.clone(), manifest }
            }
        };
        if let Some(only) = self.only.take() {
            store.manifest.drivers.retain(|d| only.contains(&d.package_id));
            store.failures.retain(|(id, _)| only.contains(id));
            let missing: Vec<_> = only
                .into_iter()
                .filter(|id| !store.manifest.drivers.iter().any(|d| d.package_id == *id))
                .filter(|id| !store.failures.iter().any(|(failed, _)| failed == id))
                .map(|id| (id, t!("kein Treiber mit dieser ID im Treiberordner", "no driver with this ID in the driver folder")))
                .collect();
            store.failures.extend(missing);
        }
        // Fehler nur im ersten Durchgang melden.
        self.loaded = Some(Store { failures: Vec::new(), ..store.clone() });
        Ok(store)
    }
}

/// Lädt je Durchgang nur Pakete, die laut Katalog zu vorhandenen Geräten passen und
/// laut Cache noch etwas zu tun haben.
pub struct OnlineSource<'a> {
    sys: &'a SystemInfo,
    work: &'a Path,
    pub deadline: Option<Instant>,
    packages: Option<Vec<CatalogPackage>>,
    pub cache: Cache,
    /// Windows-Version des benutzten Katalogs, sobald er geladen ist
    pub catalog_os: Option<OsId>,
    loaded: bool,
    only: Option<Vec<String>>,
    /// `stock` lief schon, seitdem kann ein neuer Netzwerktreiber installiert sein.
    stocked: bool,
    /// Auch Pakete prüfen, die laut Cache erledigt sind.
    pub force: bool,
}

impl<'a> OnlineSource<'a> {
    pub fn new(sys: &'a SystemInfo, work: &'a Path, deadline: Option<Instant>, cache: Cache) -> Self {
        OnlineSource { sys, work, deadline, packages: None, cache, catalog_os: None, loaded: false, only: None, stocked: false, force: false }
    }

    /// Nur diese Pakete. Gilt ab dem nächsten `stock`.
    pub fn restrict(&mut self, ids: Vec<String>) {
        self.only = Some(ids);
    }

    /// Wendet `restrict` an und liefert die Pakete, die HP für dieses Modell nicht anbietet.
    fn apply_restriction(&mut self) -> Vec<(String, String)> {
        let (Some(only), Some(packages)) = (self.only.take(), &mut self.packages) else { return Vec::new() };
        packages.retain(|p| only.contains(&p.id));
        only.into_iter()
            .filter(|id| packages.iter().all(|p| p.id != *id))
            .map(|id| (id, t!("kein aktueller Treiber mit dieser ID im HP-Katalog des Modells", "no current driver with this ID in the HP catalog of this model")))
            .collect()
    }

    fn load_catalog(&mut self, log: &mut dyn FnMut(&str)) -> Result<(), AppError> {
        log(&t!("Lade HP-Katalog", "Loading HP catalog"));
        let catalog = fetch_driver_catalog(&self.sys.platform_id, &self.sys.os)?;
        catalog.notes(&self.sys.os).iter().for_each(|n| log(n));
        self.catalog_os = Some(catalog.os);
        let packages = driver_packages(catalog.packages);
        let current: Vec<&str> = packages.iter().filter_map(|p| p.sha256.as_deref()).collect();
        self.cache.retain(&current);
        self.packages = Some(packages);
        Ok(())
    }

    fn matching(&self, devices: &[Device]) -> Vec<CatalogPackage> {
        let present: HashSet<&str> = devices.iter().flat_map(|d| &d.ids).map(String::as_str).collect();
        let fits = |p: &&CatalogPackage| {
            p.hardware_ids.is_empty() || p.hardware_ids.iter().any(|id| present.contains(id.as_str()))
        };
        self.packages.iter().flatten().filter(fits).cloned().collect()
    }

    fn load_packages(&mut self, needed: &[CatalogPackage], log: &mut dyn FnMut(&str)) -> Result<Store, AppError> {
        let out = self.work.join("hp");
        self.loaded |= !needed.is_empty();
        let store =
            build_store(&self.sys.platform_id, &self.sys.os, needed, &out, self.work, self.deadline, log)
                .map_err(|e| AppError::Source(format!("{e:#}")))?;
        let failed = |p: &CatalogPackage| store.failures.iter().any(|(id, _)| *id == p.id);
        for p in needed.iter().filter(|p| !failed(p)) {
            if let Some(sha) = &p.sha256 {
                let drivers = store.manifest.drivers.iter().filter(|d| d.package_id == p.id);
                self.cache.insert(sha, drivers.cloned().collect());
            }
        }
        // Fehlgeschlagene Pakete in weiteren Durchgängen nicht erneut versuchen.
        self.packages.iter_mut().for_each(|all| all.retain(|p| !failed(p)));
        Ok(store)
    }

    /// Für `install`: nur Pakete, bei denen etwas zu tun ist.
    pub fn stock(
        &mut self,
        devices: &[Device],
        skip: &[String],
        log: &mut dyn FnMut(&str),
    ) -> Result<Store, AppError> {
        let first = self.packages.is_none();
        if first {
            self.load_catalog(log)?;
        }
        let not_offered = self.apply_restriction();
        let (needed, done): (Vec<_>, Vec<_>) = self
            .matching(devices)
            .into_iter()
            .partition(|p| self.force || self.cache.needs_package(p.sha256.as_deref(), devices, skip));
        if first && !done.is_empty() {
            log(&t!("{} Pakete schon geprüft, kein Download nötig", "{} packages already checked, no download needed", done.len()));
        }
        let base = store_dir(&self.work.join("hp"), &self.sys.platform_id, &self.sys.os);
        let later = std::mem::replace(&mut self.stocked, true);
        if later && needed.iter().any(|p| !base.join(&p.id).exists()) {
            log(&t!("Prüfe Netzwerkverbindung", "Checking network connection"));
            wait_until(NETWORK_WAIT, || reachable("https://ftp.hp.com/"));
        }
        let mut store = self.load_packages(&needed, log)?;
        store.failures.extend(not_offered);
        Ok(store)
    }

    /// Für `scan`: Angaben zu allen passenden Paketen, geladen werden nur unbekannte.
    pub fn overview(&mut self, devices: &[Device], log: &mut dyn FnMut(&str)) -> Result<Store, AppError> {
        self.load_catalog(log)?;
        let matching = self.matching(devices);
        let known = |c: &Cache, p: &CatalogPackage| p.sha256.as_deref().is_some_and(|s| c.drivers(s).is_some());
        let unknown: Vec<_> = matching.iter().filter(|p| !known(&self.cache, p)).cloned().collect();
        let mut store = self.load_packages(&unknown, log)?;
        store.manifest.drivers = matching
            .iter()
            .filter_map(|p| Some((p, self.cache.drivers(p.sha256.as_deref()?)?)))
            // Der Cache kann die Wichtigkeit noch nicht kennen, HP kann sie auch ändern.
            .flat_map(|(p, drivers)| {
                drivers.iter().cloned().map(|d| DriverEntry { release_type: p.release_type.clone(), ..d })
            })
            .collect();
        Ok(store)
    }

    /// Mindestens ein Paket wurde geladen oder sollte geladen werden.
    pub fn loaded(&self) -> bool {
        self.loaded
    }

    /// IDs der Pakete, die `install` für den jetzigen Stand schon geprüft hat.
    pub fn settled_packages(&self, devices: &[Device]) -> HashSet<String> {
        let settled = |p: &CatalogPackage| {
            p.sha256.as_deref().is_some_and(|sha| self.cache.is_settled(sha, devices, &[]))
        };
        self.matching(devices).into_iter().filter(settled).map(|p| p.id).collect()
    }

    /// Nach der Installation: Pakete ohne Fehler, deren passende INF alle geprüft wurden,
    /// gelten für den jetzigen Stand als erledigt.
    pub fn settle(&mut self, devices: &[Device], skip: &[String], results: &[(String, DriverResult)]) {
        let failed: HashSet<&str> = results
            .iter()
            .filter(|(_, r)| matches!(r, DriverResult::Failed(_)))
            .filter_map(|(name, _)| name.split('\\').next())
            .collect();
        let done: HashSet<&str> = results
            .iter()
            .filter(|(_, r)| !matches!(r, DriverResult::Failed(_)))
            .map(|(inf, _)| inf.as_str())
            .collect();
        for p in self.matching(devices).iter().filter(|p| !failed.contains(p.id.as_str())) {
            if let Some(sha) = &p.sha256 {
                self.cache.settle(sha, devices, skip, &done);
            }
        }
    }
}

pub type Source<'a> = dyn FnMut(&[Device], &mut Report) -> Result<Store, AppError> + 'a;

pub fn install(
    host: &dyn Host,
    source: &mut Source,
    skip: &[String],
    work: &Path,
    deadline: Instant,
    rep: &mut Report,
) -> anyhow::Result<Vec<(String, DriverResult)>> {
    let mut results: Vec<(String, DriverResult)> = Vec::new();
    let mut tried: HashSet<String> = HashSet::new();
    for pass in 1..=MAX_PASSES {
        let devices = host.devices()?;
        let stock = match source(&devices, rep) {
            Ok(stock) => stock,
            Err(e) if pass == 1 => return Err(e.into()),
            // Bisherige Ergebnisse behalten, den Lauf aber als fehlerhaft melden.
            Err(e) => {
                rep.package_failed(&t!("Quelle", "Source"), &e.to_string());
                results.push((t!("Quelle", "Source"), DriverResult::Failed(e.to_string())));
                break;
            }
        };
        for (id, message) in &stock.failures {
            rep.package_failed(id, message);
            results.push((id.clone(), DriverResult::Failed(message.clone())));
        }
        let mut candidates = select(&stock.manifest, &devices, skip);
        candidates.retain(|c| !tried.contains(&c.driver.inf));
        if candidates.is_empty() {
            break;
        }
        rep.line(&t!("Durchgang {pass}: {} Treiber zu prüfen", "Pass {pass}: {} drivers to check", candidates.len()));

        // Erst alles lokal bereitlegen: Der Netzwerktreiber kann die Verbindung trennen.
        let local = stock.base.starts_with(work);
        if pass > 1 && !local {
            wait_until(NETWORK_WAIT, || stock.base.is_dir());
        }
        let too_late = || error!("Gesamtzeit überschritten", "total time exceeded");
        let mut ready = Vec::new();
        for c in &candidates {
            tried.insert(c.driver.inf.clone());
            let inf = if expired(Some(deadline)) {
                Err(too_late())
            } else if local {
                Ok(stock.base.join(&c.driver.inf))
            } else {
                copy_verified(&stock.base, &stock.manifest, c.driver, work)
            };
            match inf {
                Ok(inf) => ready.push((c, inf)),
                Err(e) => {
                    let r = DriverResult::Failed(format!("{e:#}"));
                    rep.driver(c.driver, &r);
                    results.push((c.driver.inf.clone(), r));
                }
            }
        }

        let mut changed = false;
        for (c, inf) in ready {
            let result = if expired(Some(deadline)) { Err(too_late()) } else { host.add_driver(&inf) };
            let r = match result {
                Ok(r) => map_pnputil(r),
                Err(e) => DriverResult::Failed(format!("{e:#}")),
            };
            changed |= matches!(r, DriverResult::Installed | DriverResult::InstalledRebootRequired);
            rep.driver(c.driver, &r);
            results.push((c.driver.inf.clone(), r));
        }
        if !changed {
            break;
        }
    }
    Ok(results)
}
