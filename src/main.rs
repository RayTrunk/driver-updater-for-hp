use anyhow::anyhow;
use drivercli::bitlocker::{BitLocker, read_bitlocker, require_recovery_key};
use drivercli::cache::Cache;
use drivercli::catalog::{CatalogPackage, bios_package, driver_packages, fetch_catalog, fetch_driver_catalog, firmware_packages};
use drivercli::choose::{ask, choices, is_interactive, table};
use drivercli::cli::{self, Command, FetchArgs, FirmwareArgs, InstallArgs, ScanArgs, UpdateArgs};
use drivercli::components::{Comparison, fetch_ssd_package, read_disks, read_tpm, tpm_offer};
use drivercli::devices::{Device, list_devices};
use drivercli::firmware::{BiosState, BIOS_TOOLS, PATIENCE, bios_state, flash_result, prepare_flash, warning};
use drivercli::history;
use drivercli::install::{Host, LocalSource, OnlineSource, TOTAL_LIMIT, WindowsHost, install};
use drivercli::lang;
use drivercli::manifest::{Store, build_store};
use drivercli::outcome::{AppError, DriverResult, REBOOT_REQUIRED, UPDATES_AVAILABLE, overall_exit_code};
use drivercli::report::{Report, change_text, release_type_text, write_scan_json};
use drivercli::runner::{RunResult, process_exists, run_uninterrupted};
use drivercli::select::{Reason, select};
use drivercli::{complain, fail, say, t};
use drivercli::system::{
    BIOS_PENDING, BIOS_RUNNING, RunLock, SystemInfo, WorkDir, owned_by_admin, read_bios_version, read_system, remove_leftovers, require_admin, windows_dir,
};
use drivercli::update::{current_version, install_version, latest_version, managed_by_winget, remove_old_exe};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::Win32::System::Console::SetConsoleCtrlHandler;

const WINGET_ID: &str = "RayTrunk.drivercli";
const LEFTOVER_AGE: Duration = Duration::from_secs(24 * 60 * 60);

fn main() {
    remove_old_exe();
    lang::set(lang::choose(std::env::args().skip(1)));
    let code = match cli::parse().command {
        Command::Info => info(),
        Command::Scan(args) => scan(&args),
        Command::Fetch(args) => fetch(&args),
        Command::Install(args) => Ok(install_command(&args)),
        Command::Firmware(args) if args.flash_bios => Ok(flash_command(&args)),
        Command::Firmware(_) => firmware(),
        Command::Update(args) => update(&args),
    };
    std::process::exit(code.unwrap_or_else(|e| {
        complain!("Fehler: {e:#}", "Error: {e:#}");
        error_code(&e)
    }));
}

fn error_code(e: &anyhow::Error) -> i32 {
    e.downcast_ref::<AppError>().map_or(1, AppError::exit_code)
}

fn update(args: &UpdateArgs) -> anyhow::Result<i32> {
    let current = current_version()?;
    let latest = latest_version().map_err(|e| AppError::Source(format!("GitHub: {e:#}")))?;
    say!("Installiert: {current}\nBei GitHub:  {latest}", "Installed: {current}\nAt GitHub: {latest}");
    if latest <= current {
        say!("drivercli ist aktuell.", "drivercli is up to date.");
        return Ok(0);
    }
    if managed_by_winget() {
        say!("Neue Version verfügbar. drivercli wurde mit Winget installiert, einspielen mit: winget upgrade {WINGET_ID}", "New version available. drivercli was installed with winget, apply it with: winget upgrade {WINGET_ID}");
        // --install hat nichts eingespielt, das darf nicht wie ein Erfolg aussehen.
        return Ok(if args.install { 1 } else { UPDATES_AVAILABLE });
    }
    if !args.install {
        say!("Neue Version verfügbar. Einspielen mit: drivercli update --install", "New version available. Apply it with: drivercli update --install");
        return Ok(UPDATES_AVAILABLE);
    }
    install_version(latest)?;
    say!("Signatur und Prüfsumme stimmen, drivercli {latest} ist eingespielt.", "Signature and checksum verified, drivercli {latest} is in place.");
    Ok(0)
}

/// Im Windows-Ordner, weil dort nur Administratoren schreiben dürfen.
fn windows_file(path: &str) -> PathBuf {
    windows_dir().unwrap_or_else(|_| r"C:\Windows".into()).join(path)
}

fn cache_file() -> PathBuf {
    windows_file(r"drivercli\cache.json")
}

fn info() -> anyhow::Result<i32> {
    let s = read_system()?;
    say!("Hersteller:  {}", "Manufacturer: {}", s.manufacturer);
    say!("Modell:      {}", "Model:        {}", s.model);
    say!("Platform-ID: {}", "Platform ID:  {}", s.platform_id);
    say!("Windows:     {}", "Windows:      {}", s.os);
    Ok(0)
}

fn scan(args: &ScanArgs) -> anyhow::Result<i32> {
    let sys = read_system()?;
    sys.require_hp()?;
    let devices = list_devices()?;
    let work;
    let mut settled = HashSet::new();
    let mut catalog_os = None;
    let (mut complete, mut notes) = (true, Vec::new());
    let store = match &args.source {
        Some(source) => LocalSource::new(source, &sys).stock()?,
        None => {
            work = WorkDir::create()?;
            let mut online = OnlineSource::new(&sys, work.path(), None, Cache::load(&cache_file()));
            let store = if args.full {
                say!("Zum Vergleichen werden neue Pakete von HP geladen, installiert wird nichts.", "New packages are downloaded from HP for comparison, nothing is installed.");
                let store = online.overview(&devices, &mut |t| println!("{t}"))?;
                // Ohne Adminrechte nicht möglich, der nächste Lauf lädt dann erneut.
                online.cache.save(&cache_file()).ok();
                store
            } else {
                let quick = online.quick_overview(&devices, &mut |t| println!("{t}"))?;
                (complete, notes) = (quick.is_complete(), quick.notes());
                Store { base: PathBuf::new(), manifest: quick.manifest, failures: Vec::new() }
            };
            settled = online.settled_packages(&devices);
            catalog_os = online.catalog_os.take();
            store
        }
    };
    let mut candidates = select(&store.manifest, &devices, &[]);
    // Darüber hat Windows bei install schon entschieden.
    candidates.retain(|c| c.reason != Reason::Unclear || !settled.contains(&c.driver.package_id));
    let code = if !store.failures.is_empty() {
        1
    } else if candidates.iter().any(|c| c.reason != Reason::Unclear) {
        UPDATES_AVAILABLE
    } else {
        0
    };
    if let Some(json) = &args.json {
        write_scan_json(json, &sys, catalog_os.as_ref(), &candidates, &store.failures, complete, code)?;
    }
    let (unclear, open): (Vec<_>, Vec<_>) =
        candidates.into_iter().partition(|c| c.reason == Reason::Unclear);
    println!();
    for c in &open {
        let (installed, available) = change_text(c);
        let label = if c.reason == Reason::Missing { t!("FEHLT  ", "MISSING") } else { t!("VERALTET", "OUTDATED") };
        println!("{label:<9} {}", c.device);
        let rating = release_type_text(&c.driver.release_type);
        let rating = if rating.is_empty() { rating } else { format!(", {rating}") };
        println!("          {installed} -> {available} ({}, {}{rating})", c.driver.package_name, c.driver.package_id);
    }
    if open.is_empty() {
        say!("Keine fehlenden oder veralteten Treiber gefunden.", "No missing or outdated drivers found.");
    }
    if !unclear.is_empty() {
        say!("\nBei {} weiteren Treibern entscheidet Windows während der Installation:", "\nFor {} more drivers Windows decides during installation:", unclear.len());
        for c in &unclear {
            println!("          {} ({}, {})", c.device, c.driver.package_name, c.driver.package_id);
        }
    }
    if !notes.is_empty() {
        println!();
        notes.iter().for_each(|n| println!("{n}"));
        say!("Genauer, aber mit großem Download: drivercli scan --full", "More precise, but with a large download: drivercli scan --full");
    }
    Ok(code)
}

fn firmware() -> anyhow::Result<i32> {
    let sys = read_system()?;
    sys.require_hp()?;
    let catalog = fetch_catalog(&sys.platform_id, &sys.os)?;
    catalog.notes(&sys.os).iter().for_each(|n| println!("{n}"));
    let all = catalog.packages;
    let devices = list_devices()?;
    let installed = read_bios_version()?;
    say!("BIOS installiert: {installed}", "BIOS installed:   {installed}");
    match read_bitlocker() {
        Ok(state) => println!("BitLocker:        {state}"),
        Err(_) if require_admin().is_err() => say!("BitLocker:        nur mit Adminrechten lesbar", "BitLocker:        requires administrator rights"),
        Err(e) => println!("BitLocker:        {e:#}"),
    }
    let mut code = 0;
    let offered = bios_package(&all).and_then(|p| Some(p.bios.as_ref()?.version.as_str()));
    let releases = history::fetch(&sys.platform_id);
    match bios_package(&all).and_then(|p| Some((p, p.bios.as_ref()?))) {
        Some((package, bios)) => {
            say!("BIOS bei HP:      {} Ver. {} ({})", "BIOS at HP:       {} Ver. {} ({})", bios.family, bios.version, package.id);
            match bios_state(&installed, bios)? {
                BiosState::Current => {
                    say!("Das BIOS ist aktuell.", "The BIOS is up to date.");
                    print_history(&releases, &installed, offered);
                }
                BiosState::Outdated => {
                    code = UPDATES_AVAILABLE;
                    print_history(&releases, &installed, offered);
                    say!(
                        "\nUpdate verfügbar. Starten mit: drivercli firmware --flash-bios\n\n{}",
                        "\nUpdate available. Start with: drivercli firmware --flash-bios\n\n{}",
                        warning()
                    );
                }
            }
        }
        None => say!("HP nennt für dieses Modell kein BIOS-Paket.", "HP lists no BIOS package for this model."),
    }
    print_components(&firmware_packages(&all), &devices);
    Ok(code)
}

fn print_history(releases: &anyhow::Result<Vec<history::BiosRelease>>, installed: &str, offered: Option<&str>) {
    match releases {
        Ok(list) => history::lines(list, installed, offered).iter().for_each(|l| println!("{l}")),
        Err(e) => say!("Hinweis: Liste der BIOS-Versionen nicht verfügbar ({e:#})", "Note: list of BIOS versions not available ({e:#})"),
    }
}

/// Zeigt nur Firmware, die zu eingebauten oder angeschlossenen Geräten gehört.
fn print_components(packages: &[&CatalogPackage], devices: &[Device]) {
    let mut links: Vec<&CatalogPackage> = Vec::new();
    println!();
    match read_tpm() {
        Ok(None) => say!("TPM:  keines gefunden", "TPM:  none found"),
        Ok(Some(tpm)) => {
            let offer = tpm_offer(&tpm, packages);
            println!("TPM:  {} {}, {}", tpm.vendor, tpm.version, comparison_text(offer.as_ref().map(|(_, c)| c)));
            links.extend(offer.filter(|(_, c)| *c != Comparison::Current).map(|(p, _)| p));
        }
        Err(_) if require_admin().is_err() => say!("TPM:  nur mit Adminrechten lesbar", "TPM:  requires administrator rights"),
        Err(e) => say!("TPM:  nicht lesbar ({e:#})", "TPM:  not readable ({e:#})"),
    }

    // Dock-Firmware nennt Geräte-IDs, SSD-Pakete nur eine Modellliste in der CVA-Datei.
    let mut ssd = Vec::new();
    let candidates = packages.iter().filter(|p| p.category == "Firmware" && !p.name.contains("TPM"));
    for package in candidates {
        match fetch_ssd_package(package) {
            Ok(details) => ssd.push((*package, details)),
            Err(e) => say!("Hinweis: {} nicht prüfbar ({e:#})", "Note: {} cannot be checked ({e:#})", package.name),
        }
    }
    match read_disks() {
        Ok(disks) => {
            for disk in disks {
                let offer = ssd.iter().find_map(|(p, details)| Some((*p, details.offer(&disk)?)));
                let text = comparison_text(offer.as_ref().map(|(_, c)| c));
                println!("Disk: {}, Firmware {}, {text}", disk.model, disk.firmware);
                links.extend(offer.filter(|(_, c)| *c != Comparison::Current).map(|(p, _)| p));
            }
        }
        Err(e) => say!("Disk: nicht lesbar ({e:#})", "Disk: not readable ({e:#})"),
    }

    for dock in packages.iter().filter(|p| p.hardware_ids.iter().any(|id| devices.iter().any(|d| d.ids.contains(id)))) {
        say!("Dock: {}, bei HP: {}", "Dock: {}, at HP: {}", dock.name, dock.version);
        links.push(dock);
    }

    if !links.is_empty() {
        say!("\nDiese Firmware installiert drivercli nicht. Nur bei Bedarf von Hand, vorher Daten sichern:", "\ndrivercli does not install this firmware. Only by hand if needed, back up your data first:");
        let mut shown = HashSet::new();
        for p in links.iter().filter(|p| shown.insert(&p.id)) {
            println!("  {}\n    {}", p.name, p.url);
        }
    }
}

fn comparison_text(comparison: Option<&Comparison>) -> String {
    match comparison {
        None => t!("bei HP nichts Passendes", "nothing matching at HP"),
        Some(Comparison::Current) => t!("aktuell", "up to date"),
        Some(Comparison::Newer(version)) => t!("neuer bei HP: {version}", "newer at HP: {version}"),
        Some(Comparison::Different(version)) => t!("abweichend, bei HP: {version}", "different, at HP: {version}"),
    }
}

fn flash_command(args: &FirmwareArgs) -> i32 {
    with_report(args.log.as_deref(), args.json.as_deref(), args.silent, |sys, rep| run_flash(args, sys, rep))
}

fn run_flash(args: &FirmwareArgs, sys: &SystemInfo, rep: &mut Report) -> anyhow::Result<i32> {
    let catalog = fetch_catalog(&sys.platform_id, &sys.os)?;
    catalog.notes(&sys.os).iter().for_each(|n| rep.line(n));
    let all = catalog.packages;
    let Some((package, bios)) = bios_package(&all).and_then(|p| Some((p, p.bios.as_ref()?))) else {
        return Err(AppError::UnknownPlatform(t!("HP nennt für dieses Modell kein BIOS-Paket", "HP lists no BIOS package for this model")).into());
    };
    let installed = read_bios_version()?;
    rep.line(&t!("BIOS installiert: {installed}, bei HP: {} Ver. {}", "BIOS installed: {installed}, at HP: {} Ver. {}", bios.family, bios.version));
    if bios_state(&installed, bios)? == BiosState::Current {
        rep.line(&t!("Das BIOS ist aktuell.", "The BIOS is up to date."));
        return Ok(0);
    }
    // Windows meldet bis zum Neustart die alte Version.
    if BIOS_PENDING.is_set() {
        rep.line(&t!("Ein BIOS-Update wartet schon auf den Neustart.", "A BIOS update is already waiting for the restart."));
        return Ok(REBOOT_REQUIRED);
    }
    if BIOS_RUNNING.is_set() {
        fail!(
            "Ein früheres BIOS-Update endete ohne bekanntes Ergebnis. Bitte neu starten und den Stand mit „drivercli firmware“ prüfen",
            "An earlier BIOS update ended without a known result. Please restart and check with \"drivercli firmware\""
        );
    }
    let bitlocker = read_bitlocker()?;
    rep.line(&format!("BitLocker: {bitlocker}"));
    require_recovery_key(&bitlocker)?;
    warning().lines().for_each(|l| rep.line(l));
    let mut work = WorkDir::create()?;
    let (exe, tool_args) =
        prepare_flash(package, args.password_file.as_deref(), &bitlocker, work.path(), &mut |t| rep.line(t))?;
    // Ab hier kann das HP-Werkzeug dieses Programm überleben. Der Merker verhindert einen
    // zweiten Start und eine Aufforderung zum Neustart, solange es schreibt.
    BIOS_RUNNING.set()?;
    work.outlive_process();
    // Strg+C soll nicht mitten im Schreiben den Überblick kosten.
    unsafe { SetConsoleCtrlHandler(None, true) }.ok();
    rep.line(&t!("BIOS-Update läuft. Gerät NICHT ausschalten.", "BIOS update in progress. DO NOT switch off the device."));
    let run = run_uninterrupted(&exe, &tool_args, PATIENCE);
    if !matches!(run, Ok(RunResult::TimedOut)) && let Err(e) = BIOS_RUNNING.clear() {
        rep.line(&t!("Hinweis: {e:#}", "Note: {e:#}"));
    }
    let run = run?;
    let result = flash_result(run);
    if result == DriverResult::InstalledRebootRequired && let Err(e) = BIOS_PENDING.set() {
        rep.line(&t!("Hinweis: Merker für den Neustart nicht gesetzt ({e:#})", "Note: restart marker not set ({e:#})"));
    }
    rep.package(&package.id, &package.name, &package.version, &result);
    if result == DriverResult::InstalledRebootRequired {
        match read_bitlocker() {
            Ok(BitLocker::On { .. }) => rep.line(
                &t!("ACHTUNG: BitLocker ist noch aktiv. Windows kann beim Neustart nach dem Wiederherstellungsschlüssel fragen.", "CAUTION: BitLocker is still active. Windows may ask for the recovery key on restart."),
            ),
            Ok(state) => rep.line(&format!("BitLocker: {state}")),
            Err(e) => rep.line(&t!("Hinweis: {e:#}", "Note: {e:#}")),
        }
    }
    if run == RunResult::TimedOut {
        work.keep();
    } else {
        remove_work_dir(work, true, rep);
    }
    Ok(overall_exit_code(&[result]))
}

fn remove_work_dir(work: WorkDir, loaded: bool, rep: &mut Report) {
    let path = work.path().to_path_buf();
    match work.remove() {
        Ok(()) if loaded => rep.line(&t!("Aufgeräumt: geladene Pakete gelöscht", "Cleaned up: downloaded packages deleted")),
        Ok(()) => {}
        Err(e) => rep.line(&t!("Hinweis: {} nicht vollständig gelöscht ({e})", "Note: {} not completely deleted ({e})", path.display())),
    }
}

fn fetch(args: &FetchArgs) -> anyhow::Result<i32> {
    let work = WorkDir::create()?;
    let mut code = 0;
    for platform in args.platform.iter().map(|p| p.trim()) {
        say!("Modell {platform}, {}", "Model {platform}, {}", args.os);
        let result = fetch_driver_catalog(platform, &args.os).map_err(anyhow::Error::from).and_then(|catalog| {
            catalog.notes(&args.os).iter().for_each(|n| println!("{n}"));
            build_store(platform, &args.os, &driver_packages(catalog.packages), &args.out, work.path(), None, &mut |t| {
                println!("{t}");
            })
        });
        // Ein fehlerhaftes Modell hält die übrigen nicht auf.
        let model_code = match result {
            Ok(store) => {
                say!("{} INF-Treiber in {}", "{} INF drivers in {}", store.manifest.drivers.len(), store.base.display());
                if !store.failures.is_empty() {
                    say!("{} Pakete fehlgeschlagen", "{} packages failed", store.failures.len());
                }
                i32::from(!store.failures.is_empty())
            }
            Err(e) => {
                complain!("Fehler bei {platform}: {e:#}", "Error for {platform}: {e:#}");
                error_code(&e)
            }
        };
        if code == 0 {
            code = model_code;
        }
    }
    Ok(code)
}

/// Rahmen für alles, was den Rechner verändert: Log, Rechte, Sperre, Aufräumen.
fn with_report(
    log: Option<&Path>,
    json: Option<&Path>,
    silent: bool,
    action: impl FnOnce(&SystemInfo, &mut Report) -> anyhow::Result<i32>,
) -> i32 {
    let log = log.map_or_else(|| windows_file(r"Logs\drivercli\drivercli.log"), Path::to_path_buf);
    let mut rep = Report::new(silent, &log, json);
    let sys = read_system();
    let code = match run_locked(&sys, &mut rep, action) {
        Ok(code) => code,
        Err(e) => {
            rep.line(&t!("Fehler: {e:#}", "Error: {e:#}"));
            error_code(&e)
        }
    };
    rep.finish(sys.as_ref().ok(), code);
    code
}

fn run_locked(
    sys: &anyhow::Result<SystemInfo>,
    rep: &mut Report,
    action: impl FnOnce(&SystemInfo, &mut Report) -> anyhow::Result<i32>,
) -> anyhow::Result<i32> {
    require_admin()?;
    let sys = sys.as_ref().map_err(|e| anyhow!("{e:#}"))?;
    sys.require_hp()?;
    let _lock = RunLock::acquire()?;
    if BIOS_RUNNING.is_set() && process_exists(&BIOS_TOOLS)? {
        fail!(
            "Ein BIOS-Update läuft noch. Gerät NICHT ausschalten und nicht neu starten",
            "A BIOS update is still running. DO NOT switch off or restart the device"
        );
    }
    rep.line(&format!(
        "drivercli {}: {} ({}), {}",
        env!("CARGO_PKG_VERSION"),
        sys.model,
        sys.platform_id,
        sys.os
    ));
    let leftovers = remove_leftovers(&windows_file("Temp"), LEFTOVER_AGE, owned_by_admin);
    if leftovers > 0 {
        rep.line(&t!("Aufgeräumt: {leftovers} Arbeitsordner abgebrochener Läufe gelöscht", "Cleaned up: {leftovers} work folders of aborted runs deleted"));
    }
    action(sys, rep)
}

fn install_command(args: &InstallArgs) -> i32 {
    if args.select && !is_interactive() {
        complain!(
            "Fehler: --select braucht ein Terminal mit angemeldetem Benutzer. Ohne Rückfrage geht es mit --only",
            "Error: --select needs a terminal with a logged-on user. Use --only to install without a prompt"
        );
        return 2;
    }
    with_report(args.log.as_deref(), args.json.as_deref(), args.silent, |sys, rep| run_install(args, sys, rep))
}

enum Selection {
    Packages(Vec<String>),
    /// Nichts zu installieren, mit Exitcode
    Done(i32),
}

fn select_packages(
    args: &InstallArgs,
    online: &mut OnlineSource,
    local: &mut Option<LocalSource>,
    rep: &mut Report,
) -> anyhow::Result<Selection> {
    let devices = WindowsHost.devices()?;
    let mut settled = HashSet::new();
    let store = match local {
        Some(local) => local.stock()?,
        None => {
            let quick = online.quick_overview(&devices, &mut |t| rep.line(t))?;
            quick.notes().iter().for_each(|n| rep.line(n));
            settled = online.settled_packages(&devices);
            Store { base: PathBuf::new(), manifest: quick.manifest, failures: Vec::new() }
        }
    };
    let mut candidates = select(&store.manifest, &devices, &args.skip_class);
    candidates.retain(|c| c.reason != Reason::Unclear || !settled.contains(&c.driver.package_id));
    let list = choices(&candidates);
    if list.is_empty() {
        for (id, message) in &store.failures {
            rep.package_failed(id, message);
        }
        rep.line(&t!("Keine fehlenden oder veralteten Treiber gefunden.", "No missing or outdated drivers found."));
        return Ok(Selection::Done(i32::from(!store.failures.is_empty())));
    }
    // Kein Fehler des Laufs, installiert wird nur die Auswahl.
    for (id, message) in &store.failures {
        rep.line(&t!("Hinweis: {id} fehlt in der Liste ({message})", "Note: {id} is missing from the list ({message})"));
    }
    rep.line("");
    table(&list).iter().for_each(|l| rep.line(l));
    let picked = ask(list.len())?;
    if picked.is_empty() {
        rep.line(&t!("Abgebrochen, nichts installiert.", "Cancelled, nothing installed."));
        return Ok(Selection::Done(0));
    }
    Ok(Selection::Packages(picked.into_iter().map(|i| list[i].package_id.clone()).collect()))
}

fn run_install(args: &InstallArgs, sys: &SystemInfo, rep: &mut Report) -> anyhow::Result<i32> {
    let work = WorkDir::create()?;
    let mut deadline = Instant::now() + TOTAL_LIMIT;
    let cache = if args.recheck { Cache::default() } else { Cache::load(&cache_file()) };
    let mut online = OnlineSource::new(sys, work.path(), Some(deadline), cache);
    let mut local = args.source.as_ref().map(|dir| LocalSource::new(dir, sys));
    let mut only = args.only.clone();
    if args.select {
        match select_packages(args, &mut online, &mut local, rep)? {
            Selection::Packages(ids) => only = ids,
            Selection::Done(code) => {
                let loaded = online.loaded();
                drop(online);
                remove_work_dir(work, loaded, rep);
                return Ok(code);
            }
        }
        // Die Zeit bis zur Eingabe zählt nicht.
        deadline = Instant::now() + TOTAL_LIMIT;
        online.deadline = Some(deadline);
        online.force = true;
    }
    if !only.is_empty() {
        rep.line(&t!("Nur diese Pakete: {}", "Only these packages: {}", only.join(", ")));
        match &mut local {
            Some(local) => local.restrict(only),
            None => online.restrict(only),
        }
    }
    let mut source = |devices: &[Device], rep: &mut Report| match &mut local {
        Some(local) => local.stock(),
        None => online.stock(devices, &args.skip_class, &mut |t| rep.line(t)),
    };
    let results = install(&WindowsHost, &mut source, &args.skip_class, work.path(), deadline, rep)?;
    if args.source.is_none() {
        // Ohne Cache lädt der nächste Lauf nur mehr, das Ergebnis bleibt gültig.
        let saved = WindowsHost.devices().and_then(|devices| {
            online.settle(&devices, &args.skip_class, &results);
            online.cache.save(&cache_file())
        });
        if let Err(e) = saved {
            rep.line(&t!("Hinweis: {} nicht beschreibbar ({e:#})", "Note: {} not writable ({e:#})", cache_file().display()));
        }
    }
    let loaded = if args.source.is_some() { !results.is_empty() } else { online.loaded() };
    drop(online);
    remove_work_dir(work, loaded, rep);
    let results: Vec<_> = results.into_iter().map(|(_, r)| r).collect();
    Ok(overall_exit_code(&results))
}
