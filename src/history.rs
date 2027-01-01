//! Liste aller BIOS-Versionen eines Modells. Nicht signiert, deshalb nur zur Anzeige.

use crate::firmware::version_parts;
use crate::package::get_to_file;
use roxmltree::Document;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BiosRelease {
    pub version: String,
    /// JJJJ-MM-TT
    pub date: String,
    /// Kennzeichen `L`: Im Vergleich mit 37 Katalogen waren alle so markierten Versionen kritisch.
    pub critical: bool,
}

/// Neueste zuerst. Einträge mit unbekannter Schreibweise fehlen.
pub fn parse(xml: &str) -> anyhow::Result<Vec<BiosRelease>> {
    let doc = Document::parse(xml.trim_start_matches('\u{feff}'))?;
    let mut list: Vec<(Vec<u32>, BiosRelease)> = doc
        .descendants()
        .filter(|n| n.has_tag_name("Rel"))
        .filter_map(|n| {
            let version = n.attribute("Ver")?.trim();
            Some((version_parts(version).ok()?, BiosRelease {
                version: version.into(),
                date: n.attribute("Date").unwrap_or_default().trim().into(),
                critical: n.attribute("L") == Some("1"),
            }))
        })
        .collect();
    list.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(list.into_iter().map(|(_, release)| release).collect())
}

pub fn fetch(platform: &str) -> anyhow::Result<Vec<BiosRelease>> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("bios.xml");
    let id = platform.to_uppercase();
    get_to_file(&format!("https://ftp.hp.com/pub/pcbios/{id}/{id}.xml"), &file, 0, None)?;
    parse(&std::fs::read_to_string(&file)?)
}

/// Zeilen für die Anzeige. `installed` hat die Form `U23 Ver. 02.24.01`, `offered` ist die
/// Version im Katalog.
pub fn lines(list: &[BiosRelease], installed: &str, offered: Option<&str>) -> Vec<String> {
    let installed = installed.split_once(" Ver. ").map_or(installed, |(_, v)| v).trim();
    let Ok(current) = version_parts(installed) else { return Vec::new() };
    let offered = offered.and_then(|v| version_parts(v).ok());
    let parts = |r: &BiosRelease| version_parts(&r.version).unwrap_or_default();
    let mut result = Vec::new();
    if let Some(r) = list.iter().find(|r| parts(r) == current && !r.date.is_empty()) {
        result.push(t!("Installierte Version erschienen am {}", "Installed version released on {}", r.date));
    }
    let newer: Vec<_> = list.iter().filter(|r| parts(r) > current).collect();
    if !newer.is_empty() {
        let critical = newer.iter().filter(|r| r.critical).count();
        result.push(t!("Seitdem erschienen: {}, davon laut HP kritisch: {critical}", "Released since then: {}, rated critical by HP: {critical}", newer.len()));
        for r in newer {
            let rating = if r.critical { t!("  kritisch", "  critical") } else { String::new() };
            let missing = offered.as_ref().is_some_and(|o| parts(r) > *o);
            let note = if missing { t!("  (noch nicht im Katalog)", "  (not in the catalog yet)") } else { String::new() };
            result.push(format!("  {}  {}{rating}{note}", r.version, r.date));
        }
    }
    result
}
