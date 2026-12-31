//! INF-Dateien auswerten.

use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const FIRMWARE_GUID: &str = "{F2E7DD72-6468-4E36-B6F1-6488F42C1B52}";

/// (Jahr, Monat, Tag), dadurch direkt vergleichbar.
pub type Date = (u16, u8, u8);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfInfo {
    pub class: String,
    pub class_guid: String,
    pub provider: String,
    pub date: Date,
    pub version: [u16; 4],
    /// Großbuchstaben, ohne Duplikate
    pub hardware_ids: Vec<String>,
}

impl InfInfo {
    pub fn is_firmware(&self) -> bool {
        self.class.eq_ignore_ascii_case("Firmware") || self.class_guid == FIRMWARE_GUID
    }
}

fn decode(bytes: &[u8]) -> String {
    // Ein BOM hat Vorrang vor der angegebenen Kodierung.
    let fallback = if std::str::from_utf8(bytes).is_ok() {
        encoding_rs::UTF_8
    } else {
        encoding_rs::WINDOWS_1252
    };
    fallback.decode(bytes).0.into_owned()
}

/// Position des ersten Zeichens `c` außerhalb von Anführungszeichen.
fn find_unquoted(s: &str, c: char) -> Option<usize> {
    let mut quoted = false;
    s.char_indices().find_map(|(i, x)| {
        if x == '"' {
            quoted = !quoted;
        }
        (!quoted && x == c).then_some(i)
    })
}

fn split_unquoted(mut s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    while let Some(i) = find_unquoted(s, ',') {
        parts.push(&s[..i]);
        s = &s[i + 1..];
    }
    parts.push(s);
    parts
}

struct Inf {
    /// Abschnittsname in Kleinbuchstaben → Zeilen als (Schlüssel, Wert)
    sections: HashMap<String, Vec<(String, String)>>,
    strings: HashMap<String, String>,
}

impl Inf {
    fn parse(text: &str) -> Inf {
        let mut sections: HashMap<String, Vec<(String, String)>> = HashMap::new();
        let mut current: Option<String> = None;
        let mut pending = String::new();
        for raw in text.lines() {
            let line = match find_unquoted(raw, ';') {
                Some(i) => &raw[..i],
                None => raw,
            }
            .trim();
            if let Some(start) = line.strip_suffix('\\') {
                pending.push_str(start);
                continue;
            }
            pending.push_str(line);
            let line = std::mem::take(&mut pending);
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.split(']').next()) {
                current = Some(name.trim().to_lowercase());
            } else if let Some(section) = &current {
                let (k, v) = match find_unquoted(line, '=') {
                    Some(i) => (line[..i].trim(), line[i + 1..].trim()),
                    None => ("", line),
                };
                sections.entry(section.clone()).or_default().push((k.into(), v.into()));
            }
        }
        let strings = sections
            .get("strings")
            .into_iter()
            .flatten()
            .map(|(k, v)| (k.to_lowercase(), unquote(v)))
            .collect();
        Inf { sections, strings }
    }

    fn section(&self, name: &str) -> &[(String, String)] {
        self.sections.get(&name.to_lowercase()).map_or(&[], Vec::as_slice)
    }

    fn expand(&self, value: &str) -> String {
        let mut out = String::new();
        let mut rest = value;
        while let Some(start) = rest.find('%') {
            let after = &rest[start + 1..];
            let Some(end) = after.find('%') else { break };
            out.push_str(&rest[..start]);
            match self.strings.get(&after[..end].to_lowercase()) {
                Some(text) => out.push_str(text),
                None => out.push_str(&rest[start..start + end + 2]),
            }
            rest = &after[end + 1..];
        }
        out.push_str(rest);
        unquote(&out)
    }

    fn version_value(&self, key: &str) -> Option<String> {
        let entry = self.section("version").iter().find(|(k, _)| k.eq_ignore_ascii_case(key))?;
        Some(self.expand(&entry.1))
    }

    fn hardware_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        for (_, value) in self.section("manufacturer") {
            let parts: Vec<String> =
                split_unquoted(value).iter().map(|p| self.expand(p.trim())).collect();
            let base = &parts[0];
            let decorated = parts[1..]
                .iter()
                .filter(|d| d.to_lowercase().starts_with("ntamd64"))
                .map(|d| format!("{base}.{d}"));
            for section in std::iter::once(base.clone()).chain(decorated) {
                for (_, model) in self.section(&section) {
                    for id in split_unquoted(model).into_iter().skip(1) {
                        let id = self.expand(id.trim()).to_uppercase();
                        if !id.is_empty() && !ids.contains(&id) {
                            ids.push(id);
                        }
                    }
                }
            }
        }
        ids
    }
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    s.strip_prefix('"').and_then(|x| x.strip_suffix('"')).unwrap_or(s).to_string()
}

/// `MM/TT/JJJJ` bzw. `MM-TT-JJJJ`
pub fn parse_date(s: &str) -> Option<Date> {
    let mut p = s.trim().split(['/', '-']);
    let (m, d, y) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?);
    p.next().is_none().then_some((y, m, d))
}

pub fn parse_version(s: &str) -> Option<[u16; 4]> {
    let mut version = [0; 4];
    for (i, part) in s.trim().split('.').enumerate() {
        *version.get_mut(i)? = part.trim().parse().ok()?;
    }
    Some(version)
}

pub fn parse_inf(bytes: &[u8]) -> anyhow::Result<InfInfo> {
    let inf = Inf::parse(&decode(bytes));
    let driver_ver = inf.version_value("DriverVer").with_context(|| t!("DriverVer fehlt", "DriverVer missing"))?;
    let (date, version) = driver_ver.split_once(',').unwrap_or((&driver_ver, "0"));
    let ungueltig = || error!("DriverVer ungültig: {driver_ver}", "DriverVer invalid: {driver_ver}");
    Ok(InfInfo {
        class: inf.version_value("Class").unwrap_or_default(),
        class_guid: inf.version_value("ClassGuid").unwrap_or_default().to_uppercase(),
        provider: inf.version_value("Provider").unwrap_or_default(),
        date: parse_date(date).ok_or_else(ungueltig)?,
        version: parse_version(version).ok_or_else(ungueltig)?,
        hardware_ids: inf.hardware_ids(),
    })
}
