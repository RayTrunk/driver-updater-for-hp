use drivercli::choose::{choices, parse_choice, table};
use drivercli::inf::InfInfo;
use drivercli::manifest::DriverEntry;
use drivercli::select::{Candidate, Reason};
use std::process::{Command, Stdio};

#[test]
fn eingabe_lesen() {
    assert_eq!(parse_choice("1,3\r\n", 3), Ok(vec![0, 2]));
    assert_eq!(parse_choice(" 2-4 1, 2 ", 5), Ok(vec![0, 1, 2, 3]), "ohne doppelte");
    assert_eq!(parse_choice("ALLE", 2), Ok(vec![0, 1]));
    assert_eq!(parse_choice("all", 2), Ok(vec![0, 1]));
    for leer in ["", "\r\n", "  "] {
        assert_eq!(parse_choice(leer, 3), Ok(vec![]), "abbrechen");
    }
    for falsch in ["0", "4", "x", "1,x", "3-1", "1-4", "-", "-1", "1-2-3", "99999999999999999999999"] {
        assert!(parse_choice(falsch, 3).is_err(), "{falsch}");
    }
}

fn treiber(paket: &str) -> DriverEntry {
    DriverEntry {
        package_id: paket.into(),
        package_name: format!("Paket {paket}"),
        release_type: "routine".into(),
        inf: String::new(),
        info: InfInfo {
            class: String::new(),
            class_guid: String::new(),
            provider: String::new(),
            date: (2026, 1, 1),
            version: [2, 0, 0, 0],
            hardware_ids: vec![],
        },
    }
}

#[test]
fn ein_eintrag_je_paket_mit_dem_dringendsten_treiber() {
    let (a, b) = (treiber("sp1"), treiber("sp2"));
    let k = |driver, device: &str, reason| Candidate { driver, device: device.into(), installed: None, reason };
    let liste = choices(&[
        k(&a, "unklar", Reason::Unclear),
        k(&b, "neuer", Reason::Newer),
        k(&a, "fehlt", Reason::Missing),
    ]);
    let kurz: Vec<_> = liste.iter().map(|c| (c.package_id.as_str(), c.reason)).collect();
    assert_eq!(kurz, [("sp1", Reason::Missing), ("sp2", Reason::Newer)]);
}

#[test]
fn tabelle_hat_gerade_spalten() {
    let (mut a, b) = (treiber("sp1"), treiber("sp175179"));
    a.package_name = "Ein sehr langer Name mit Umläuten wie Ä, Ö und Ü und noch viel mehr Text".into();
    let k = |driver, reason| Candidate { driver, device: String::new(), installed: None, reason };
    let t = table(&choices(&[k(&a, Reason::Missing), k(&b, Reason::Unclear)]));
    println!("{}", t.join("\n"));
    assert_eq!(t.len(), 4, "Kopf, Linie, zwei Zeilen");
    assert_eq!(
        t[0].split_whitespace().collect::<Vec<_>>(),
        ["Nr", "Stand", "Treiber", "Installiert", "Verfügbar", "Wichtigkeit", "Paket"]
    );
    let spalte = |zeile: &str, text: &str| zeile[..zeile.rfind(text).unwrap()].chars().count();
    assert_eq!(spalte(&t[0], "Paket"), spalte(&t[2], "sp1"));
    assert_eq!(spalte(&t[0], "Paket"), spalte(&t[3], "sp175179"));
    assert!(t[2].starts_with(" 1  fehlt") && t[2].contains('…'), "{}", t[2]);
    assert!(t[3].starts_with(" 2  prüft Windows"), "{}", t[3]);
    assert!(t.iter().all(|z| z.chars().count() <= 118), "{t:#?}");
}

fn aufruf(args: &[&str]) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_drivercli"))
        .args(args)
        .args(["--lang", "de"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    (o.status.code(), String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned())
}

#[test]
fn auswahl_ohne_terminal_bricht_sofort_ab() {
    let (code, text) = aufruf(&["install", "--select"]);
    assert_eq!(code, Some(2));
    assert!(text.contains("--only"), "{text}");
}

#[test]
fn falsche_kombinationen_und_ids() {
    for args in [
        &["install", "--select", "--silent"][..],
        &["install", "--select", "--json", "x"],
        &["install", "--select", "--only", "sp1"],
        &["install", "--only", "1"],
        &["install", "--only", "sp1,"],
        &["install", "--only", r"sp1\.."],
        &["install", "--only", ""],
    ] {
        assert_eq!(aufruf(args).0, Some(2), "{args:?}");
    }
}
