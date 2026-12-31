use drivercli::inf::parse_inf;

const NETZ: &str = r#"
; Kommentar mit [Manufacturer]
[Version]
Signature   = "$WINDOWS NT$"
Class       = Net
ClassGuid   = {4d36e972-e325-11ce-bfc1-08002be10318}
Provider    = %Anbieter%   ; Kommentar
DriverVer   = 03/15/2026,31.0.101.5590

[Manufacturer]
%Anbieter% = Intel, NTamd64.10.0...18362, NTarm64, \
             NTx86

[Intel.NTamd64.10.0...18362]
"Adapter; Typ = A" = Inst, PCI\VEN_8086&DEV_15FB, pci\ven_8086&dev_15fc
%Geraet%           = Inst, PCI\VEN_8086&DEV_15FB

[Intel.NTarm64]
%Geraet% = Inst, PCI\VEN_8086&DEV_AAAA

[Intel.NTx86]
%Geraet% = Inst, PCI\VEN_8086&DEV_BBBB

[Strings]
Anbieter = "Intel; Corp"
Geraet = "Netzwerkkarte"
"#;

fn pruefe(bytes: &[u8]) {
    let inf = parse_inf(bytes).unwrap();
    assert_eq!(inf.class, "Net");
    assert_eq!(inf.provider, "Intel; Corp");
    assert_eq!(inf.date, (2026, 3, 15));
    assert_eq!(inf.version, [31, 0, 101, 5590]);
    assert_eq!(inf.hardware_ids, [r"PCI\VEN_8086&DEV_15FB", r"PCI\VEN_8086&DEV_15FC"]);
    assert!(!inf.is_firmware());
}

#[test]
fn utf8_und_utf16() {
    pruefe(NETZ.as_bytes());
    pruefe(NETZ.replace('\n', "\r\n").as_bytes());
    let mut le = vec![0xFF, 0xFE];
    le.extend(NETZ.encode_utf16().flat_map(u16::to_le_bytes));
    pruefe(&le);
}

#[test]
fn abschnitt_ohne_architektur() {
    let t = "[version]\nclass=HIDClass\nprovider=x\ndriverver=1/2/2024, 1.2\n\
             [manufacturer]\nx=Modelle\n[modelle]\na=b,ACPI\\INT33D5\n";
    let inf = parse_inf(t.as_bytes()).unwrap();
    assert_eq!(inf.date, (2024, 1, 2));
    assert_eq!(inf.version, [1, 2, 0, 0]);
    assert_eq!(inf.hardware_ids, [r"ACPI\INT33D5"]);
}

#[test]
fn platzhalter_in_klasse_und_firmware() {
    let t = |klasse: &str, guid: &str| {
        format!(
            "[Version]\nClass={klasse}\nClassGuid={guid}\nProvider=x\nDriverVer=01/01/2026,1.0.0.0\n\
             [Strings]\nK=\"Firmware\"\n"
        )
    };
    assert!(parse_inf(t("%K%", "").as_bytes()).unwrap().is_firmware());
    assert!(parse_inf(t("firmware", "").as_bytes()).unwrap().is_firmware());
    let guid = "{F2E7DD72-6468-4E36-B6F1-6488F42C1B52}";
    assert!(parse_inf(t("Anders", guid).as_bytes()).unwrap().is_firmware());
}

#[test]
fn ohne_driverver_ist_fehler() {
    assert!(parse_inf(b"[Version]\nClass=Net\nProvider=x\n").is_err());
    assert!(parse_inf(b"").is_err());
}
