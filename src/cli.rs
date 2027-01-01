//! Kommandozeile.

use crate::firmware::warning;
use crate::lang::{Lang, is_english};
use crate::system::OsId;
use clap::{Arg, ArgAction, Args, CommandFactory, FromArgMatches, Parser, Subcommand};
use std::path::PathBuf;

/// Die deutschen Hilfetexte sind die Dokumentation unten, hier stehen die englischen.
/// Leerer Befehl: gilt für das Programm selbst und für gleichnamige Angaben überall.
const ENGLISH: &[(&str, &str, &str)] = &[
    ("", "", "Finds, downloads and installs drivers for HP business devices"),
    ("info", "", "Show model, platform ID and Windows version"),
    ("scan", "", "Show missing and outdated drivers, install nothing"),
    ("install", "", "Install matching drivers (requires administrator rights, only asks with --select)"),
    ("fetch", "", "Prepare a driver folder for --source"),
    ("firmware", "", "Show BIOS and firmware status. CAUTION: --flash-bios writes the BIOS"),
    ("update", "", "Check for a new version of drivercli, use --install to apply it"),
    ("update", "install", "Download the new version from GitHub, verify it and replace this EXE"),
    ("help", "", "Show help for the program or a command"),
    ("", "lang", "Output language: de or en. Default: same as Windows"),
    ("", "help", "Show help"),
    ("", "version", "Show version"),
    ("", "source", "Prepared driver folder, otherwise downloads directly from HP"),
    ("", "json", "Additionally write the result as JSON"),
    ("", "log", r"Log file [default: C:\Windows\Logs\drivercli\drivercli.log]"),
    ("", "silent", "No console output"),
    ("scan", "full", "Open all matching packages instead of using the catalog, downloads 1 GB or more"),
    ("install", "skip_class", "Skip device classes, e.g. Net,Display"),
    ("install", "only", "Install only these packages, e.g. sp175179,sp174725 (see drivercli scan)"),
    ("install", "select", "Show a list in the terminal and install the selected packages"),
    ("install", "recheck", "Download and check all matching packages again, even if already done"),
    ("fetch", "platform", "Platform IDs of the models, e.g. 8b41,8c26 (see drivercli info)"),
    ("fetch", "os", "Windows version, e.g. win11-24H2"),
    ("fetch", "out", "Target folder"),
    ("firmware", "flash_bios", "Update the BIOS now without asking. Mind the warning above!"),
    ("firmware", "password_file", "File created with HpqPswd, if a BIOS password is set"),
    ("help", "subcommand", "Command"),
];

fn english(command: &str, arg: &str) -> Option<&'static str> {
    let find = |c: &str| ENGLISH.iter().find(|(command, a, _)| *command == c && *a == arg);
    find(command).or_else(|| if arg.is_empty() { None } else { find("") }).map(|(_, _, text)| *text)
}

/// Überschriften und Texte eines Befehls in der gewählten Sprache
fn localize(command: clap::Command, name: &str) -> clap::Command {
    let help = Arg::new("help").short('h').long("help").action(ArgAction::Help).help("Hilfe anzeigen");
    let mut command = command
        .disable_help_flag(true)
        .arg(help)
        .help_template(t!(
            "{{before-help}}{{about-with-newline}}\nAufruf: {{usage}}\n\n{{all-args}}{{after-help}}",
            "{{before-help}}{{about-with-newline}}\nUsage: {{usage}}\n\n{{all-args}}{{after-help}}"
        ))
        .subcommand_help_heading(if is_english() { "Commands" } else { "Befehle" })
        .mut_args(|a| a.help_heading(if is_english() { "Options" } else { "Optionen" }));
    if is_english() {
        command = command.mut_args(|a| match english(name, a.get_id().as_str()) {
            Some(text) => a.help(text),
            None => a,
        });
        if let Some(text) = english(name, "") {
            command = command.about(text);
        }
    }
    command
}

pub fn command() -> clap::Command {
    let version = Arg::new("version").short('V').long("version").action(ArgAction::Version);
    let head = t!(
        "drivercli {}\nAutor:  {}\nLizenz: {}\nInoffizielles Projekt, nicht mit HP Inc. verbunden.",
        "drivercli {}\nAuthor:  {}\nLicense: {}\nUnofficial project, not affiliated with HP Inc.",
        env!("CARGO_PKG_VERSION"), env!("CARGO_PKG_AUTHORS"), env!("CARGO_PKG_LICENSE"));
    // Eigener Eintrag, damit auch er übersetzt ist. `parse` leitet ihn auf --help um.
    let help = clap::Command::new("help")
        .about("Hilfe zum Programm oder zu einem Befehl anzeigen")
        .arg(Arg::new("subcommand").help("Befehl"));
    let command = Cli::command()
        .disable_version_flag(true)
        .disable_help_subcommand(true)
        .arg(version.help("Version anzeigen"))
        .subcommand(help)
        .before_help(head);
    let names: Vec<String> = command.get_subcommands().map(|c| c.get_name().to_string()).collect();
    let command = names.iter().fold(command, |c, name| c.mut_subcommand(name, |sub| localize(sub, name)));
    localize(command, "").mut_subcommand("firmware", |c| c.before_help(warning()))
}

/// Beendet das Programm bei Hilfe, Version und falschem Aufruf, wie `Cli::parse`.
pub fn parse() -> Cli {
    let matches = command().try_get_matches().unwrap_or_else(|e| {
        // Nur `--lang` ohne Befehl: Übersicht wie beim Aufruf ganz ohne Angaben
        if e.kind() == clap::error::ErrorKind::MissingSubcommand {
            eprint!("{}", command().render_help());
            std::process::exit(2);
        }
        e.exit()
    });
    if let Some(("help", help)) = matches.subcommand() {
        let wanted = help.get_one::<String>("subcommand").cloned();
        let args = ["drivercli".into()].into_iter().chain(wanted).chain(["--help".into()]);
        command().get_matches_from(args);
    }
    Cli::from_arg_matches(&matches).unwrap_or_else(|e| e.exit())
}

/// Findet, lädt und installiert Treiber für HP-Business-Geräte.
#[derive(Debug, Parser)]
#[command(name = "drivercli", version, arg_required_else_help = true)]
pub struct Cli {
    /// Ausgabesprache: de oder en. Ohne Angabe wie Windows
    #[arg(long, global = true, hide_possible_values = true)]
    pub lang: Option<Lang>,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Modell, Platform-ID und Windows-Version anzeigen
    Info,
    /// Fehlende und veraltete Treiber anzeigen, nichts installieren
    Scan(ScanArgs),
    /// Passende Treiber installieren (Adminrechte nötig, Rückfrage nur mit --select)
    Install(InstallArgs),
    /// Treiberordner für --source vorbereiten
    Fetch(FetchArgs),
    /// BIOS- und Firmware-Stand anzeigen. ACHTUNG: --flash-bios schreibt das BIOS
    Firmware(FirmwareArgs),
    /// Nach einer neuen Version von drivercli suchen, mit --install einspielen
    Update(UpdateArgs),
}

#[derive(Debug, Args)]
pub struct UpdateArgs {
    /// Neue Version von GitHub laden, prüfen und diese EXE ersetzen
    #[arg(long)]
    pub install: bool,
}

#[derive(Debug, Args)]
pub struct ScanArgs {
    /// Vorbereiteter Treiberordner, ohne Angabe wird direkt von HP geladen
    #[arg(long)]
    pub source: Option<PathBuf>,
    /// Alle passenden Pakete öffnen statt den Katalog zu nutzen, lädt 1 GB oder mehr
    #[arg(long, conflicts_with = "source")]
    pub full: bool,
    /// Ergebnis zusätzlich als JSON schreiben
    #[arg(long)]
    pub json: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct FirmwareArgs {
    /// BIOS jetzt aktualisieren, ohne Rückfrage. Warnung oben beachten!
    #[arg(long)]
    pub flash_bios: bool,
    /// Mit HpqPswd erzeugte Datei, falls ein BIOS-Passwort gesetzt ist
    #[arg(long, requires = "flash_bios")]
    pub password_file: Option<PathBuf>,
    /// Logdatei [Standard: C:\Windows\Logs\drivercli\drivercli.log]
    #[arg(long, requires = "flash_bios")]
    pub log: Option<PathBuf>,
    /// Ergebnis zusätzlich als JSON schreiben
    #[arg(long, requires = "flash_bios")]
    pub json: Option<PathBuf>,
    /// Keine Ausgabe in der Konsole
    #[arg(long, requires = "flash_bios")]
    pub silent: bool,
}

fn softpaq_id(text: &str) -> Result<String, String> {
    let id = text.trim().to_lowercase();
    let valid = id.strip_prefix("sp").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    if valid { Ok(id) } else { Err(t!("erwartet z. B. sp175179", "expected e.g. sp175179")) }
}

#[derive(Debug, Args)]
pub struct InstallArgs {
    /// Vorbereiteter Treiberordner, ohne Angabe wird direkt von HP geladen
    #[arg(long)]
    pub source: Option<PathBuf>,
    /// Geräteklassen auslassen, z. B. Net,Display
    #[arg(long, value_delimiter = ',')]
    pub skip_class: Vec<String>,
    /// Nur diese Pakete installieren, z. B. sp175179,sp174725 (siehe drivercli scan)
    #[arg(long, value_delimiter = ',', value_parser = softpaq_id)]
    pub only: Vec<String>,
    /// Liste im Terminal anzeigen und ausgewählte Pakete installieren
    #[arg(long, conflicts_with_all = ["only", "json", "silent"])]
    pub select: bool,
    /// Alle passenden Pakete erneut laden und prüfen, auch schon erledigte
    #[arg(long, conflicts_with = "source")]
    pub recheck: bool,
    /// Logdatei [Standard: C:\Windows\Logs\drivercli\drivercli.log]
    #[arg(long)]
    pub log: Option<PathBuf>,
    /// Ergebnis zusätzlich als JSON schreiben
    #[arg(long)]
    pub json: Option<PathBuf>,
    /// Keine Ausgabe in der Konsole
    #[arg(long)]
    pub silent: bool,
}

#[derive(Debug, Args)]
pub struct FetchArgs {
    /// Platform-IDs der Modelle, z. B. 8b41,8c26 (siehe drivercli info)
    #[arg(long, value_delimiter = ',', required = true)]
    pub platform: Vec<String>,
    /// Windows-Version, z. B. win11-24H2
    #[arg(long)]
    pub os: OsId,
    /// Zielordner
    #[arg(long)]
    pub out: PathBuf,
}
