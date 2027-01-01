use drivercli::history::{fetch, lines, parse};

const XML: &str = r#"<?xml version="1.0"?><BIOS><SysId>XXXX</SysId>
<Rel Ver="02.05.00" Date="2026-01-10" Bin="a.bin" RB="1" L="1"/>
<Rel Ver="02.10.00" Date="2026-05-20" Bin="c.bin" RB="1" L="0"/>
<Rel Ver="02.09.01" Date="2026-03-15" Bin="b.bin" RB="1" L="1"/>
<Rel Ver="kaputt" Date="2026-03-15" Bin="b.bin"/></BIOS>"#;

#[test]
fn verlauf_sortiert_und_gekennzeichnet() {
    let l = parse(XML).unwrap();
    assert_eq!(l.iter().map(|r| r.version.as_str()).collect::<Vec<_>>(), ["02.10.00", "02.09.01", "02.05.00"]);
    let text = lines(&l, "U23 Ver. 02.05.00", Some("02.09.01"));
    assert_eq!(text, [
        "Installierte Version erschienen am 2026-01-10",
        "Seitdem erschienen: 2, davon laut HP kritisch: 1",
        "  02.10.00  2026-05-20  (noch nicht im Katalog)",
        "  02.09.01  2026-03-15  kritisch",
    ]);
    assert_eq!(lines(&l, "U23 Ver. 02.10.00", None).len(), 1, "aktuell: nur das Datum");
    assert!(lines(&l, "unlesbar", None).is_empty());
    assert!(parse("Not found").is_err());
}

#[test]
#[ignore = "braucht Internet"]
fn echte_liste() {
    let l = fetch("8ac9").unwrap();
    assert!(l.len() > 15 && l.iter().any(|r| r.critical) && l.iter().any(|r| !r.critical));
    assert!(lines(&l, "U23 Ver. 02.22.01", Some("02.24.01")).len() >= 4);
    assert!(fetch("zzzz").is_err());
}
