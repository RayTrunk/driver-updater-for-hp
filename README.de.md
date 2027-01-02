<img src="assets/logo.png" width="128" alt="">

# driver-updater-for-hp

[English](README.md)

`drivercli` ist ein Kommandozeilenprogramm, das Treiber für HP-Business-PCs findet, lädt und
installiert. Es läuft von Hand oder unbeaufsichtigt über eine Softwareverteilung wie ACMP. Die
Treiber kommen aus dem Katalog von HP und werden mit dem Windows-Werkzeug `pnputil` installiert.
HP Image Assistant (HPIA) oder ein HP-Setup braucht es dafür nicht. Für BIOS-Updates gibt es
einen eigenen Befehl.

> **Inoffizielles Projekt.** Es ist nicht mit HP Inc. verbunden, und HP hat es weder geprüft
> noch leistet es dafür Support. HP ist eine Marke von HP Inc. und wird hier nur genannt, um zu
> sagen, für welche Geräte das Tool gedacht ist. Nutzung auf eigene Gefahr, besonders beim
> BIOS-Update.

## Installation

Mit dem Windows-Paketmanager, in einer Konsole als Administrator:

```powershell
winget install RayTrunk.drivercli --scope machine
```

Öffne danach eine neue Konsole, damit Windows `drivercli` findet. Updates kommen mit
`winget upgrade RayTrunk.drivercli`. Eine neue Version kann dort ein paar Tage später erscheinen.

Oder lade `drivercli.exe` aus dem
[neuesten Release](https://github.com/RayTrunk/driver-updater-for-hp/releases/latest). Es ist eine
einzelne Datei ohne Setup.

## Von Hand

Konsole als Administrator öffnen:

```text
drivercli info       Modell, Platform-ID und Windows-Version
drivercli scan       fehlende und veraltete Treiber anzeigen, nichts installieren
drivercli install    passende Treiber laden und installieren

drivercli install --select    Treiber in einer Tabelle auswählen
```

Mit `--select` gibst du die Nummern der Treiber ein, die du haben willst:

```text
Nr  Stand     Treiber                        Installiert  Verfügbar   Wichtigkeit  Paket
--  --------  -----------------------------  -----------  ----------  -----------  --------
 1  veraltet  Intel Bluetooth Driver         24.30.1.1    24.80.0.2   Routine      sp175217
 2  veraltet  Intel HID Event Filter Driver  2.2.2.10     2.2.2.17    Routine      sp172138

Welche installieren? (z. B. 1,3 oder alle, Eingabetaste = abbrechen): 1,2
```

`scan` vergleicht die Treiber mit den Angaben im HP-Katalog und lädt dafür keine Pakete. Die Tabelle
von `--select` entsteht genauso, geladen wird nur deine Auswahl. Zusatzteile wie
Audio-Erweiterungen stehen nicht immer im Katalog. Nennt er zu einem Paket gar keine Geräte, sagt
`scan` das dazu.

`scan --full` öffnet stattdessen alle passenden Pakete. Das ist genauer, lädt beim ersten Mal aber
viel (auf einem Pro Mini 400 G9 rund 1,2 GB) und braucht Adminrechte. `install` arbeitet immer so
genau.

`scan --full` und `install` merken sich in `C:\Windows\drivercli\cache.json`, welche Pakete schon
geprüft sind. Ist alles aktuell, laden weitere Läufe nur den HP-Katalog. Neu geladen
wird, sobald HP ein Paket ändert oder sich ein betroffenes Gerät oder dessen Treiber
ändert. `install --recheck` prüft alles neu. Treiber, über die Windows bei `install` schon
entschieden hat, zeigt `scan` nicht mehr an.

Für den ersten Lauf sollten auf dem Systemlaufwerk etwa 8 GB frei sein. Reicht der Platz für ein
Paket nicht, lässt `drivercli` es mit einer klaren Meldung aus, endet mit Code 1 und versucht es
beim nächsten Lauf erneut.

Am Ende löscht `install` die geladenen Pakete. Reste eines abgebrochenen Laufs
entfernt der nächste.

`install` stellt keine Rückfragen (außer mit `--select`) und startet den Rechner nicht neu.
Bildschirm und Netzwerk können dabei kurz ausfallen. Nach zwei Stunden startet
`install` keine weiteren Treiber und endet mit Code 1.

## Sprache

Die Ausgabe ist auf deutschem Windows deutsch, sonst englisch. `--lang de` oder `--lang en`
legt sie fest. Für ACMP ist das zu empfehlen, weil Windows für SYSTEM eine andere Sprache
melden kann als für den angemeldeten Benutzer. Befehle, Exitcodes und die Feldnamen im JSON
sind davon unabhängig. Fehler bei falschem Aufruf (Code 2) sind teilweise englisch.

## drivercli aktualisieren und die Datei prüfen

```text
drivercli update              bei GitHub nachsehen, nichts ändern (Code 10: neue Version)
drivercli update --install    herunterladen, prüfen und diese EXE ersetzen
```

Von allein aktualisiert sich `drivercli` nie. Die neue Datei wird nur eingespielt, wenn sie gültig
vom Herausgeber signiert ist, die SHA-256-Prüfsumme passt und sie sich mit der erwarteten Version
meldet. Sonst bleibt die alte Datei. Die Vorgängerversion liegt bis zum nächsten Start als
`drivercli.exe.old` daneben. Wurde `drivercli` mit Winget installiert, verweist es nur auf
`winget upgrade`.

Jedes Release enthält `drivercli.exe.sha256`. Von Hand vergleichst du die Datei so:

```powershell
Get-FileHash .\drivercli.exe
```

Die Prüfsumme erkennt nur beschädigte Downloads. Seit Version 0.5.3 ist jedes Release zusätzlich mit
[minisign](https://jedisct1.github.io/minisign/) signiert. Der geheime Schlüssel liegt nicht auf
GitHub. Wer das Konto übernimmt, kann also kein Update veröffentlichen, das `drivercli` annimmt. So
prüfst du die Signatur von Hand:

```text
minisign -Vm drivercli.exe -P RWT/69CdxVzbphkZhPYLOYd9m8Gag+A6sEcK6GyoVoL1NF+3U9Bwf/Us
```

## Über ACMP

```text
drivercli.exe install --silent --lang de
drivercli.exe install --silent --source \\server\drivercli\prod
drivercli.exe scan --json C:\Windows\Logs\drivercli\scan.json
```

`scan` installiert nichts und eignet sich zur Auswertung: Code 0 heißt aktuell,
Code 10 heißt, dass Treiber fehlen oder veraltet sind. Im JSON stehen auch PC-Name und BIOS-Version.
`complete` ist dort `false`, wenn nur nach dem Katalog verglichen wurde.

Ohne `--source` lädt jeder Client direkt von HP. Mit `--source` nimmt er
vorbereitete Treiber und braucht kein Internet.

Für Microsoft Intune gibt es eine [englische Anleitung mit Beispielskripten](docs/intune.md).

Treiberordner vorbereiten, auf einem beliebigen Windows-PC:

```text
drivercli fetch --platform 8b41,8c26 --os win11-25H2 --out \\server\drivercli\test
```

Probiere die Treiber aus `test` aus, bevor du sie nach `prod` kopierst. Dabei kommen zuerst die
Paketordner und ganz zuletzt `manifest.json`, sonst sehen Clients Treiber, die noch fehlen.
Scheitert ein Paket, endet `fetch` mit Code 1 und das bisherige Manifest bleibt gültig. Für das
EliteBook G10 waren es je Windows-Version rund 6 GB.

Schreibrechte auf der Freigabe sollten nur Administratoren haben, denn das Tool installiert als
SYSTEM, was dort liegt. Die Computerkonten (`Domänencomputer`) brauchen Leserechte. Fehlt das
Modell oder die Windows-Version in der Freigabe, endet `install` mit Code 3.

Auf einem frisch installierten PC ohne Netzwerktreiber ist die Freigabe nicht erreichbar. Dann
muss der Treiber aus der Betriebssystemverteilung kommen, oder `--source` zeigt auf einen lokalen
Ordner.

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

Das Update übernimmt das signierte HP-Werkzeug aus dem BIOS-Paket. Neu starten musst du selbst:
Code 3010 heißt, dass das Update beim nächsten Neustart fertig wird. Bis dahin schreibt ein
weiterer Aufruf nichts. Es beginnt nur am Netzteil und bei passender BIOS-Familie, zurückgestuft
wird nie. Dauert das Schreiben länger als 45 Minuten, meldet `drivercli` einen Fehler, lässt das
HP-Werkzeug aber weiterlaufen, weil ein Abbruch mittendrin schlimmer wäre. Solange es läuft,
starten weder `install` noch ein weiteres BIOS-Update (Code 1), damit nichts zum Neustart auffordert.

Außerdem zeigt `drivercli firmware` den BitLocker-Zustand des Windows-Laufwerks. Ist der Schutz
aktiv, startet das Update nur mit eingerichtetem Wiederherstellungsschlüssel. Ausgegeben wird
dessen Kennung, nie der Schlüssel selbst. Ob er in AD, Entra ID oder anderswo gesichert ist, musst
du selbst prüfen. Lässt sich der Zustand nicht lesen, startet das Update nicht. Bis zum Neustart
bleibt BitLocker ausgesetzt, also warte damit nicht zu lange.

Ist ein BIOS-Passwort gesetzt, erzeugst du mit `HpqPswd.exe` von HP eine Datei und gibst sie mit
`--password-file <Datei>` an. Lesen dürfen sollten sie nur Administratoren und SYSTEM. `--log`,
`--json` und `--silent` wirken wie bei `install`, aber nur zusammen mit `--flash-bios`.

TPM, Laufwerke und Docks vergleicht das Tool mit dem Stand bei HP, aktualisiert sie aber nicht. HP
bietet dafür entweder keinen stillen Lauf oder nur einen über `HPUP.exe`. SSDs ordnet es über die
genaue Modellnummer aus dem HP-Paket zu. „Abweichend“ heißt, dass sich die Versionen unterscheiden
und nicht erkennbar ist, welche neuer ist. Code 10 bezieht sich nur auf das BIOS.

Gibt es ein neueres BIOS, zeigt `drivercli firmware` alle seitdem erschienenen Versionen mit Datum und
markiert die, die HP als kritisch einstuft.

## Optionen von `install`

| Option | Wirkung |
|---|---|
| `--source <Ordner>` | vorbereitete Treiber statt Download |
| `--skip-class Net,Display` | Geräteklassen auslassen, z. B. während der Arbeitszeit |
| `--only sp175179,sp174725` | nur diese Pakete, die Nummern zeigt `scan` |
| `--select` | Liste im Terminal zeigen, Nummern eingeben, nur diese installieren |
| `--recheck` | auch schon erledigte Pakete erneut laden und prüfen |
| `--log <Datei>` | Standard: `C:\Windows\Logs\drivercli\drivercli.log` |
| `--json <Datei>` | Ergebnis zusätzlich als JSON |
| `--silent` | keine Ausgabe in der Konsole |

`--only` beendet den Lauf mit Code 1, wenn HP eines der Pakete für das Modell nicht oder nicht mehr
anbietet. Die übrigen werden trotzdem installiert.

`--select` ist für die Arbeit am einzelnen PC gedacht und nicht mit `--only`, `--json` oder
`--silent` kombinierbar. Ohne Terminal eines angemeldeten Benutzers, etwa über ACMP, endet es sofort
mit Code 2. Ohne Eingabe bricht es nach 10 Minuten ab.

`scan` und `--select` zeigen zu jedem Paket die Wichtigkeit laut HP. In den Katalogen, die ich
angesehen habe, stand bei keinem Treiber „kritisch“, deshalb gibt es dafür keinen Filter.

Ein Proxy lässt sich über die Umgebungsvariable `HTTPS_PROXY` angeben.

## Wenn HP für die Windows-Version nichts anbietet

Viele ältere Modelle haben bei HP keinen Katalog für das neueste Windows. Dann nimmt `drivercli` den
der nächstälteren Version desselben Windows und meldet das. Das gilt auch für `fetch` und
`firmware`. Im JSON von `scan` steht die benutzte Version als `catalog_os`.

Ist der Katalog nicht erreichbar oder fehlt das Modell darin, fragen `scan`, `install` und `fetch`
den neuen Dienst, den auch HPs PowerShell-Modul CMSL benutzt. Dessen Antwort ist nicht signiert,
deshalb gelten dieselben Regeln wie sonst: Jedes Paket muss von `ftp.hp.com` kommen, zur Prüfsumme
passen und von HP signiert sein. Für BIOS-Updates wird dieser Dienst nie benutzt.

## Exitcodes

| Code | Bedeutung |
|---|---|
| 0 | fertig oder alles aktuell |
| 3010 | fertig, Neustart nötig |
| 10 | nur `scan`, `firmware` und `update`: Updates verfügbar, nichts geändert |
| 1 | mindestens ein Treiber oder das BIOS-Update fehlgeschlagen, Details im Log |
| 2 | falscher Aufruf |
| 3 | kein HP-Gerät, oder Modell bzw. Windows-Version nicht verfügbar |
| 4 | HP-Server oder Treiberordner nicht erreichbar oder beschädigt |
| 5 | drivercli läuft bereits |
| 6 | keine Adminrechte |

In ACMP sollten 0 und 3010 als Erfolg gelten.

## Getestet mit

Bisher lief das Tool auf fünf HP Pro Mini 400 G9 (Platform-IDs `8AC9` und `8955`) unter Windows 11.

| Version | Windows | Ergebnis |
|---|---|---|
| 0.7.0 | 24H2 | `scan` fand dieselben 9 veralteten Pakete wie `scan --full`, `install` hat danach 30 Treiber ohne Fehler installiert |
| 0.7.0 | 25H2 | `install` hat 26 Treiber ohne Fehler installiert |
| 0.6.0 | 25H2 | `install --select` hat 28 Treiber ohne Fehler installiert |
| 0.6.0 | 25H2 | BIOS-Update von 02.21.00 auf 02.24.01, ohne BitLocker |

Noch nicht ausprobiert:

- andere Modelle, sie nutzen aber dasselbe Katalogformat
- der Rückfall auf ältere Kataloge auf einem PC, der ihn braucht (gegen HPs Server getestet)
- das BIOS-Update mit aktivem BitLocker
- Treiber als SYSTEM installieren. Ein Lauf über eine geplante Aufgabe ging, dabei gab es aber keine
  neuen Treiber zu installieren

Rückmeldungen zu anderen Modellen sind als Issue willkommen. Entferne vorher den PC-Namen aus
JSON-Dateien.

## Sicherheit

`drivercli` braucht Adminrechte. Deshalb steht hier, was es damit macht.

Treiberkatalog und SoftPaqs kommen per HTTPS von HP. Der Katalog muss gültig von HP signiert sein.
Nur wenn er für Treiber nicht verfügbar ist, nimmt das Tool die unsignierten Angaben aus HPs neuem
Dienst. Jedes SoftPaq muss in beiden Fällen zur angegebenen SHA-256-Summe passen und von HP signiert
sein, sonst wird es nicht geöffnet. Die Treiber installiert dann Windows selbst über `pnputil`, mit den
üblichen Regeln für Treibersignaturen.

Entpackt wird in einen Ordner, auf den nur Administratoren und SYSTEM Zugriff haben. Danach wird er
gelöscht. Es gibt keine Telemetrie, siehe [Datenschutz](PRIVACY.de.md). Das Tool spricht nur mit HP
und bei `drivercli update` mit GitHub. Ins BIOS schreibt es nur mit `firmware --flash-bios`.

Auch die Grenzen solltest du kennen. Die EXE hat kein Windows-Zertifikat, und es gab keine professionelle
Sicherheitsprüfung. Der Code entstand mit viel Hilfe einer KI und wurde auch mit KI geprüft. Ob ein
Zertifikat gesperrt wurde, prüft das Tool nicht. Mit `--source` vertraut es dem angegebenen Ordner,
dort sollten also nur Administratoren schreiben dürfen. Wer sichergehen will, liest den Quelltext
und baut die EXE selbst.

Sicherheitsprobleme bitte [vertraulich melden](SECURITY.md), nicht als öffentliches Issue.

## Grenzen

- `install` ändert weder BIOS noch Firmware und installiert keine HP-Zusatzprogramme
- Pakete ohne INF-Treiber werden ausgelassen
- Treiber, die nur der Hersteller und nicht Microsoft signiert hat, lässt `install` aus, wenn Windows
  dem Herausgeber noch nicht vertraut. Sonst würde Windows mit einem Fenster nachfragen. Im Log steht
  dann „ausgelassen“, der Exitcode ändert sich dadurch nicht
- nur Windows 10 und 11 auf x64
- Der HP-Katalog ist keine zugesicherte Schnittstelle, HP kann ihn ändern.
  Aufbau und geprüftes Verhalten: [docs/hp-katalog.md](docs/hp-katalog.md)

## Bauen

```text
cargo test
cargo build --release
```

`release.ps1` (PowerShell 7) baut die Datei zum Weitergeben nach `dist`, ohne lokale Pfade in der EXE.

## Entstehung

Das Tool wurde zuerst privat entwickelt und auf dem oben genannten Gerät getestet. Der Verlauf auf
GitHub beginnt deshalb mit Version 0.4.0.

## Lizenz

MIT, Copyright (c) 2026 Rainer Trunk. Siehe [LICENSE](LICENSE).
