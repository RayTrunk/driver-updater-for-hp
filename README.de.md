<img src="assets/logo.png" width="128" alt="">

# driver-updater-for-hp

[English](README.md)

> **Inoffizielles Projekt.** Nicht mit HP Inc. verbunden, nicht von HP geprüft oder
> unterstützt. HP ist eine Marke von HP Inc. und wird hier nur genannt, um zu sagen, für
> welche Geräte das Tool gedacht ist. Nutzung auf eigene Gefahr, besonders beim BIOS-Update.

Der Befehl heißt **`drivercli`**.

Findet, lädt und installiert Treiber für HP-Business-Geräte. Läuft von Hand auf
der Kommandozeile oder unbeaufsichtigt über ACMP. Treiber installiert `pnputil`,
ein HP-Setup startet nicht. BIOS-Updates gibt es nur über einen eigenen Befehl.

## Von Hand

Konsole als Administrator öffnen:

```text
drivercli info       Modell, Platform-ID und Windows-Version
drivercli scan       fehlende und veraltete Treiber anzeigen, nichts installieren
drivercli install    passende Treiber laden und installieren
```

`scan` und `install` merken sich in `C:\Windows\drivercli\cache.json`, welche Pakete schon
geprüft sind. Ist alles aktuell, laden weitere Läufe nur den HP-Katalog. Neu geladen
wird, sobald HP ein Paket ändert oder sich ein betroffenes Gerät oder dessen Treiber
ändert. `install --recheck` prüft alles neu. Treiber, über die Windows bei `install` schon
entschieden hat, zeigt `scan` nicht mehr an.

Am Ende löscht `install` die geladenen Pakete. Reste eines abgebrochenen Laufs
entfernt der nächste.

`install` stellt keine Rückfragen und startet den Rechner nicht neu.
Bildschirm und Netzwerk können dabei kurz ausfallen. Nach zwei Stunden startet
`install` keine weiteren Treiber und endet mit Code 1.

## Sprache

Die Ausgabe ist auf deutschem Windows deutsch, sonst englisch. `--lang de` oder `--lang en`
legt sie fest. Für ACMP ist das zu empfehlen, weil Windows für SYSTEM eine andere Sprache
melden kann als für den angemeldeten Benutzer. Befehle, Exitcodes und die Feldnamen im JSON
sind davon unabhängig. Fehler bei falschem Aufruf (Code 2) sind teilweise englisch.

## Über ACMP

```text
drivercli.exe install --silent --lang de
drivercli.exe install --silent --source \\server\drivercli\prod
drivercli.exe scan --json C:\Windows\Logs\drivercli\scan.json
```

`scan` installiert nichts und eignet sich zur Auswertung: Code 0 heißt aktuell,
Code 10 heißt, dass Treiber fehlen oder veraltet sind.

Ohne `--source` lädt jeder Client direkt von HP. Mit `--source` nimmt er
vorbereitete Treiber und braucht kein Internet.

Treiberordner vorbereiten, auf einem beliebigen Windows-PC:

```text
drivercli fetch --platform 8b41,8c26 --os win11-25H2 --out \\server\drivercli\test
```

- Erst mit `test` prüfen, dann nach `prod` kopieren: zuerst die Paketordner, **zuletzt**
  `manifest.json`. Sonst sehen Clients Treiber, die noch fehlen.
- Scheitert ein Paket, endet `fetch` mit Code 1 und das bisherige Manifest bleibt gültig.
- Platzbedarf: rund 6 GB je Modell und Windows-Version (EliteBook G10).
- Schreibrechte auf der Freigabe nur für Administratoren, Leserechte für die
  Computerkonten (`Domänencomputer`). Das Tool installiert als SYSTEM, was dort liegt.
- Modell und Windows-Version müssen vorbereitet sein, sonst endet `install` mit Code 3.
- **Neuinstallation:** Ohne Netzwerktreiber ist die Freigabe nicht erreichbar. Der
  Treiber muss aus der Betriebssystemverteilung kommen, oder `--source` zeigt auf
  einen lokalen Ordner.

## BIOS und Firmware

> **WARNUNG:** Ein abgebrochenes BIOS-Update kann das Gerät unbrauchbar machen.
> Gerät während des Updates und des folgenden Neustarts nicht ausschalten und nicht
> vom Strom trennen. BitLocker-Wiederherstellungsschlüssel vorher bereithalten.
> Zuerst je Modell an einem Testgerät ausprobieren.

Eigener Befehl, mit der Treiberinstallation nicht kombinierbar:

```text
drivercli firmware                 BIOS-Stand anzeigen, nichts ändern (Code 10: Update verfügbar)
drivercli firmware --flash-bios    BIOS aktualisieren, ohne Rückfrage
```

- Verwendet das signierte HP-Werkzeug aus dem BIOS-Paket. Es gibt keinen automatischen
  Neustart: Code 3010 heißt, dass das Update beim nächsten Neustart fertig wird. Bis
  dahin schreibt ein weiterer Aufruf nichts.
- Das Update startet nur am Netzteil und nur bei passender BIOS-Familie. Zurückgestuft
  wird nie.
- **BitLocker-Prüfung:** `drivercli firmware` zeigt den Zustand des Windows-Laufwerks. Ist
  der Schutz aktiv, startet das Update nur, wenn ein Wiederherstellungsschlüssel
  eingerichtet ist. Angezeigt wird nur dessen Kennung. Ob er in AD, Entra ID oder
  anderswo gesichert ist, kann das Tool nicht prüfen.
- Lässt sich der Zustand nicht lesen, startet das Update nicht.
- BitLocker wird bis zum Neustart ausgesetzt. Bis dahin ist das Laufwerk nicht
  geschützt, also bald neu starten.
- BIOS-Passwort: mit `HpqPswd.exe` von HP eine Datei erzeugen und mit
  `--password-file <Datei>` angeben. Leserechte nur für Administratoren und SYSTEM.
- Dauert das Schreiben länger als 45 Minuten, meldet `drivercli` einen Fehler, bricht das
  HP-Werkzeug aber nicht ab.
- `--log`, `--json` und `--silent` wirken wie bei `install`, aber nur mit `--flash-bios`.
- TPM, Laufwerke und Docks zeigt `drivercli firmware` nur an und vergleicht sie mit HP. SSDs
  ordnet es über die genaue Modellnummer zu, die HP im Paket nennt. „Abweichend“ heißt:
  Die Versionen unterscheiden sich, welche neuer ist, lässt sich nicht erkennen.
- Installiert wird diese Firmware nicht. HP bietet dafür entweder keinen stillen Lauf
  oder nur einen über `HPUP.exe`. Code 10 bezieht sich nur auf das BIOS.

## Optionen von `install`

| Option | Wirkung |
|---|---|
| `--source <Ordner>` | vorbereitete Treiber statt Download |
| `--skip-class Net,Display` | Geräteklassen auslassen, z. B. während der Arbeitszeit |
| `--recheck` | auch schon erledigte Pakete erneut laden und prüfen |
| `--log <Datei>` | Standard: `C:\Windows\Logs\drivercli\drivercli.log` |
| `--json <Datei>` | Ergebnis zusätzlich als JSON |
| `--silent` | keine Ausgabe in der Konsole |

Ein Proxy lässt sich über die Umgebungsvariable `HTTPS_PROXY` angeben.

## Exitcodes

| Code | Bedeutung |
|---|---|
| 0 | fertig oder alles aktuell |
| 3010 | fertig, Neustart nötig |
| 10 | nur `scan` und `firmware`: Updates verfügbar, nichts geändert |
| 1 | mindestens ein Treiber oder das BIOS-Update fehlgeschlagen, Details im Log |
| 2 | falscher Aufruf |
| 3 | kein HP-Gerät, oder Modell bzw. Windows-Version nicht verfügbar |
| 4 | HP-Server oder Treiberordner nicht erreichbar oder beschädigt |
| 5 | drivercli läuft bereits |
| 6 | keine Adminrechte |

In ACMP sollten 0 und 3010 als Erfolg gelten.

## Getestet mit

HP Pro Mini 400 G9 (Platform-ID `8AC9`) unter Windows 11 25H2: Treiber und BIOS-Update.
Andere Modelle sollten genauso funktionieren, sind aber nicht getestet. Ebenfalls noch nicht
getestet: BIOS-Update mit aktivem BitLocker und der Lauf als SYSTEM.

## Grenzen

- `install` ändert weder BIOS noch Firmware und installiert keine HP-Zusatzprogramme
- Pakete ohne INF-Treiber werden ausgelassen
- nur Windows 10 und 11 auf x64
- Der HP-Katalog ist keine zugesicherte Schnittstelle, HP kann ihn ändern.
  Aufbau und geprüftes Verhalten: [docs/hp-katalog.md](docs/hp-katalog.md)

## Bauen

```text
cargo test
cargo build --release
```

`release.ps1` (PowerShell 7) baut die Datei zum Weitergeben nach `dist`, ohne lokale Pfade in der EXE.

## Lizenz

MIT, Copyright (c) 2026 Rainer Trunk. Siehe [LICENSE](LICENSE).
