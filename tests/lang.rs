use drivercli::lang::{Lang, choose, from_langid};
use std::process::Command;

fn aufruf(args: &[&str]) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_drivercli")).args(args).output().unwrap();
    (o.status.code(), String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned())
}

#[test]
fn sprache_waehlen() {
    for deutsch in [0x0407, 0x0807, 0x0c07] {
        assert_eq!(from_langid(deutsch), Lang::De);
    }
    for andere in [0x0409, 0x040c, 0x0415, 0] {
        assert_eq!(from_langid(andere), Lang::En);
    }
    let wahl = |a: &[&str]| choose(a.iter().map(ToString::to_string));
    assert_eq!(wahl(&["--lang", "en", "scan"]), Lang::En);
    assert_eq!(wahl(&["scan", "--lang=DE"]), Lang::De);
    assert_eq!(wahl(&["scan", "--lang", "fr"]), wahl(&["scan"]), "ungültig: wie ohne Angabe");
}

const BEFEHLE: [&[&str]; 7] = [&[], &["info"], &["scan"], &["install"], &["fetch"], &["firmware"], &["update"]];

#[test]
fn hilfe_ist_vollstaendig_uebersetzt() {
    for befehl in BEFEHLE {
        let hilfe = |lang| aufruf(&[befehl, &["--help", "--lang", lang]].concat());
        let (code, en) = hilfe("en");
        assert_eq!(code, Some(0));
        let deutsch = |w: &str| {
            w.contains(['ä', 'ö', 'ü', 'ß', 'Ä', 'Ö', 'Ü'])
                || ["und", "oder", "nicht", "wird", "Ausgabe", "Ordner", "Datei", "Befehle"].contains(&w)
        };
        if let Some(w) = en.split(|c: char| !c.is_alphanumeric()).find(|w| deutsch(w)) {
            panic!("„{w}“ in der englischen Hilfe von {befehl:?}:\n{en}");
        }
        assert!(en.contains("Usage:") && en.contains("Options:"), "{en}");
        let (code, de) = hilfe("de");
        assert_eq!(code, Some(0));
        assert!(de.contains("Aufruf:") && de.contains("Optionen:"), "{de}");
        for englisch in ["Usage", "Options:", "Commands", "Print ", "[possible"] {
            assert!(!de.contains(englisch), "„{englisch}“ in der deutschen Hilfe von {befehl:?}:\n{de}");
        }
    }
}

#[test]
fn uebersicht_und_hilfebefehl() {
    let (code, en) = aufruf(&["--lang", "en"]);
    assert_eq!(code, Some(2), "ohne Befehl");
    assert!(en.contains("Author:  Rainer Trunk") && en.contains("License: MIT"), "{en}");
    let (code, en) = aufruf(&["--lang", "en", "help", "install"]);
    assert_eq!(code, Some(0));
    assert!(en.contains("--skip-class") && en.contains("Usage:"), "{en}");
    let (_, en) = aufruf(&["firmware", "--help", "--lang", "en"]);
    assert!(en.contains("WARNING: BIOS UPDATE"), "{en}");
    assert_eq!(aufruf(&["--lang", "fr", "info"]).0, Some(2));
}

#[test]
fn meldungen_folgen_der_sprache_und_codes_bleiben() {
    let (code, de) = aufruf(&["info", "--lang", "de"]);
    assert!(code == Some(0) && de.contains("Hersteller:"), "{de}");
    let (code, en) = aufruf(&["info", "--lang", "en"]);
    assert!(code == Some(0) && en.contains("Manufacturer:"), "{en}");
    let (code, en) = aufruf(&["fetch", "--platform", "..", "--os", "win11-25H2", "--out", "x", "--lang", "en"]);
    assert_eq!(code, Some(3));
    assert!(en.contains("Invalid platform ID"), "{en}");
    let (code, en) = aufruf(&["fetch", "--platform", "a", "--os", "xp", "--out", "x", "--lang", "en"]);
    assert_eq!(code, Some(2));
    assert!(en.contains("Invalid Windows version"), "{en}");
}
