//! Auswahl im Terminal für `install --select`.

use crate::report::{release_type_text, version_text};
use crate::select::{Candidate, Reason};
use std::cmp::Reverse;
use std::io::{IsTerminal, Write};
use std::sync::mpsc;
use std::time::Duration;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;

/// Danach endet der Lauf von selbst und gibt die Sperre frei.
const INPUT_LIMIT: Duration = Duration::from_secs(10 * 60);

/// Ein Paket mit dem dringendsten seiner Treiber
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub package_id: String,
    pub package_name: String,
    pub release_type: String,
    pub reason: Reason,
    pub installed: Option<[u16; 4]>,
    pub available: [u16; 4],
}

/// Ein Eintrag je Paket, dringende zuerst.
pub fn choices(candidates: &[Candidate]) -> Vec<Choice> {
    let mut list: Vec<Choice> = Vec::new();
    let mut sorted: Vec<&Candidate> = candidates.iter().collect();
    sorted.sort_by_key(|c| Reverse(c.reason));
    for c in sorted {
        if list.iter().all(|k| k.package_id != c.driver.package_id) {
            list.push(Choice {
                package_id: c.driver.package_id.clone(),
                package_name: c.driver.package_name.clone(),
                release_type: c.driver.release_type.clone(),
                reason: c.reason,
                installed: c.installed.as_ref().map(|i| i.version),
                available: c.driver.info.version,
            });
        }
    }
    list
}

/// Längere Namen werden gekürzt, damit die Tabelle in ein normales Terminalfenster passt.
const MAX_NAME: usize = 42;

fn shorten(text: &str) -> String {
    if text.chars().count() <= MAX_NAME {
        return text.into();
    }
    text.chars().take(MAX_NAME - 1).chain(['…']).collect()
}

/// Kopfzeile, Trennlinie und eine Zeile je Paket, nummeriert ab 1
pub fn table(list: &[Choice]) -> Vec<String> {
    let mut rows = vec![[
        t!("Nr", "No"),
        t!("Stand", "Status"),
        t!("Treiber", "Driver"),
        t!("Installiert", "Installed"),
        t!("Verfügbar", "Available"),
        t!("Wichtigkeit", "Importance"),
        t!("Paket", "Package"),
    ]];
    rows.extend(list.iter().enumerate().map(|(i, c)| {
        let state = match c.reason {
            Reason::Missing => t!("fehlt", "missing"),
            Reason::Newer => t!("veraltet", "outdated"),
            Reason::Unclear => t!("prüft Windows", "Windows checks"),
        };
        [
            (i + 1).to_string(),
            state,
            shorten(&c.package_name),
            c.installed.map_or("-".into(), version_text),
            version_text(c.available),
            release_type_text(&c.release_type),
            c.package_id.clone(),
        ]
    }));
    let widths: [usize; 7] =
        std::array::from_fn(|n| rows.iter().map(|r| r[n].chars().count()).max().unwrap_or(0));
    let line = |r: &[String; 7]| {
        let cells: Vec<String> = r
            .iter()
            .zip(widths)
            .enumerate()
            .map(|(n, (cell, width))| if n == 0 { format!("{cell:>width$}") } else { format!("{cell:<width$}") })
            .collect();
        cells.join("  ").trim_end().to_string()
    };
    let mut lines: Vec<String> = rows.iter().map(line).collect();
    lines.insert(1, widths.map(|w| "-".repeat(w)).join("  "));
    lines
}

/// `1,3-5` oder `alle`/`all`. Liefert Positionen ab 0, leer heißt abbrechen.
pub fn parse_choice(text: &str, count: usize) -> Result<Vec<usize>, String> {
    let text = text.trim().to_lowercase();
    if text == "alle" || text == "all" {
        return Ok((0..count).collect());
    }
    let mut picked = Vec::new();
    for part in text.split([',', ' ']).filter(|p| !p.is_empty()) {
        let invalid = || t!("„{part}“ ist keine Nummer von 1 bis {count}", "\"{part}\" is not a number from 1 to {count}");
        let (from, to) = part.split_once('-').unwrap_or((part, part));
        let number = |s: &str| s.parse::<usize>().ok().filter(|n| (1..=count).contains(n)).ok_or_else(invalid);
        let (from, to) = (number(from)?, number(to)?);
        if from > to {
            return Err(invalid());
        }
        picked.extend(from - 1..to);
    }
    picked.sort_unstable();
    picked.dedup();
    Ok(picked)
}

/// Kann hier jemand antworten? Dienste und Aufgaben als SYSTEM laufen in Sitzung 0 und haben
/// oft trotzdem eine Konsole, nur sieht sie niemand.
pub fn is_interactive() -> bool {
    let mut session = 0;
    let known = unsafe { ProcessIdToSessionId(std::process::id(), &mut session) }.is_ok();
    known && session != 0 && std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

/// Fragt, bis die Eingabe gültig ist. Eine unsichtbare Konsole blockiert höchstens `INPUT_LIMIT`.
pub fn ask(count: usize) -> anyhow::Result<Vec<usize>> {
    loop {
        print!("{}", t!(
            "\nWelche installieren? (z. B. 1,3 oder alle, Eingabetaste = abbrechen): ",
            "\nInstall which ones? (e.g. 1,3 or all, Enter = cancel): "
        ));
        std::io::stdout().flush().ok();
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            send.send(std::io::stdin().read_line(&mut line).map(|_| line)).ok();
        });
        let Ok(line) = receive.recv_timeout(INPUT_LIMIT) else {
            fail!("Keine Eingabe innerhalb von 10 Minuten, nichts installiert", "No input within 10 minutes, nothing installed");
        };
        match parse_choice(&line?, count) {
            Ok(picked) => return Ok(picked),
            Err(e) => println!("{e}"),
        }
    }
}
