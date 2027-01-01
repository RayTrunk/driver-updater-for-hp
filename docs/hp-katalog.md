# HP-Katalog und SoftPaqs: geprüftes Verhalten

Geprüft am 30.12.2026 mit Platform-ID `8b41` (EliteBook 830/840/860 G10,
ZBook Firefly G10, EliteBook 1040 G10), Windows 11 25H2. Andere Modelle sind
nicht geprüft.

## Adressen

- Modellliste: `https://hpia.hpcloud.hp.com/ref/platformList.cab`
- Katalog: `https://hpia.hpcloud.hp.com/ref/8b41/8b41_64_11.0.25h2.cab`
- Der Dateiname ist **klein geschrieben**. `25H2` ergibt 404.
- Beide CABs sind gültig von HP Inc. signiert und enthalten je eine XML-Datei
  (UTF-8 mit BOM, kein Namespace).

## Modellliste

`/ImagePal/Platform` mit `SystemID`, mehreren `ProductName` und je
Windows-Version einem `OS`: `OSReleaseIdFilename` (z. B. `25H2`),
`OSBuildId`, `IsWindows11` (`true`/`false`).

## Katalog

Aktuelle Pakete: `/ImagePal/Solutions/UpdateInfo`. Ersetzte Pakete stehen
getrennt in `Solutions-Superseded` und werden nicht verwendet.

| Feld | Beispiel |
|---|---|
| `Id` | `sp174156` |
| `Name`, `Version` | `HP 5G Mobile Broadband Wireless`, `1.3.4.6` |
| `Category` | `Driver - Network` |
| `Url` | `ftp.hp.com/pub/softpaq/...` ohne Schema, per `https://` abrufbar |
| `SHA256`, `Size` | Hex in Großbuchstaben, Bytes |

Kategorien: `BIOS - System Firmware`, `Diagnostic`, `Dock - Firmware and Driver`,
`Driver - Audio`, `Driver - Chipset`, `Driver - Enabling`, `Driver - Graphics`,
`Driver - Keyboard, Mouse and Input Devices`, `Driver - Network`,
`Driver - Storage`, `Firmware`, `Manageability - Driver Pack`,
`Software - Security`, `Software - Solutions`, `Utility - Tools`

Geräte: `/ImagePal/Devices/Device` mit `DeviceId`, `HardwareId` (kann leer
sein), `DriverDate` (MM/TT/JJJJ), `DriverVersion` und
`Solutions/UpdateInfo[@IdRef]` als Verweis auf das Paket. Nicht jedes
Treiberpaket hat Geräteverweise (hier `sp154708` und `sp151555`).

## Entpacken

`spNNNNN.exe /s /e /f "<Ordner>"`

- Pfad mit Leerzeichen und Umlaut funktioniert
- alle Pakete mit Adminrechten getestet, `sp157308` zusätzlich mit deaktivierter
  Administratorengruppe (`runas /trustlevel:0x20000`)
- als SYSTEM nicht getestet
- 28 von 28 Paketen entpackt, 0 bis 79 Sekunden
- kein direkter Kindprozess beobachtet (Abfrage alle 0,3 s)
- **Erfolg meldet Exitcode 1168**, nicht 0
- ist das Ziel eine Datei, kommt -2144337645

## INF-Dateien

- 27 von 28 Treiberpaketen enthalten INF-Dateien. Ohne INF: `sp154708`
  Intel Processor Power Management (`.ppkg`).
- `sp174156` und `sp155280` (Mobilfunk) enthalten je eine INF der Klasse
  `Firmware` (`FwUpdateDriver.inf`).
- `sp174823` heißt „Seamless Firmware Update Service“.
- `Class` kann ein Platzhalter sein (`Class=%ClassName%`), die Schreibweise
  schwankt (`net`, `Net`), `DriverVer` kann Leerzeichen nach dem Komma haben.

Alle Pakete zusammen: 2,9 GB, davon NVIDIA 1,3 GB und Intel-Grafik 0,7 GB.

## BIOS und Firmware

Geprüft am 31.12.2026 mit `8AC9` (Pro Mini 400 G9) und `8b41`, Windows 11 25H2.
Die Pakete wurden nur geladen und entpackt, **kein Update wurde ausgeführt**.

- BIOS: Kategorie `BIOS - System Firmware`, dazu
  `DetailFileInformation/BiosDetail` mit `BiosFamily` (`U23`) und `BiosVersion`
  (`02.24.01`). Windows zeigt die installierte Version laut Katalog als
  `U23 Ver. 02.24.01`.
- `SilentInstall` ist bei beiden Modellen `"HpFirmwareUpdRec.exe" -s -b -r`:
  still, BitLocker aussetzen, kein Neustart. `-a` würde ein Zurückstufen erlauben.
  `-p<Datei>` gibt eine mit `HpqPswd` erzeugte Passwortdatei an.
- Exitcodes laut CVA-Datei: 3010 Erfolg mit Neustart, 282 gleiche Version, 273 älter,
  128 Passwort, 290 BitLocker, 1602 Abhängigkeit, 259 interner Fehler, 3011 und 3012
  Rücknahme. Code 0 ist nicht aufgeführt und gilt deshalb als Fehler.
- `MinimumBIOSVersion_<Familie>` unter `[Dependency]` ist **nicht geklärt** und wird nicht
  ausgewertet. `sp175457` (02.24.01) nennt dort 02.22.01. In 1420 BIOS-Paketen (Stand 01.01.2027)
  gab es 557 solche Angaben, in 216 davon ist es die Version des Pakets selbst. Als Voraussetzung
  ergibt das keinen Sinn, es könnte die Grenze für das Zurückstufen sein. Keine Beschreibung
  nennt eine nötige Zwischenversion. Ein Pro Mini 400 G9 (`8955`) ging am 01.01.2027 mit
  `sp175457` direkt von 02.21.00 auf 02.24.01, also unterhalb der genannten Version. Lehnt HPs Werkzeug ein Update ab, kommt Code 1602.
- SSD-Firmware: HP nennt keinen stillen Aufruf. TPM (`sp174106`) und Docks laufen
  über `HPUP.exe`.
- Zu jedem Paket gibt es eine CVA-Datei (gleiche Adresse, Endung `.cva`, nicht
  signiert). SSD-Pakete nennen dort unter `[Devices]` die genauen Modellnummern
  (`MZVL4512HBJD-00BH1`) und unter `[General]` den Firmware-Stand. TPM-Pakete nennen
  keine Geräte.

## Liste der BIOS-Versionen

Geprüft am 01.01.2027. `https://ftp.hp.com/pub/pcbios/8AC9/8AC9.xml`, hier ist die Platform-ID
**groß geschrieben**, klein ergibt 404. Nicht signiert. Je Version ein `Rel` mit `Ver`, `Date`,
`Bin`, `RB`, `L` und Prüfsummen.

`L="1"` heißt offenbar kritisch: Verglichen mit 37 Katalogen waren alle 20 so markierten Versionen
dort `Critical`. Umgekehrt waren zwei kritische Versionen nicht markiert. `RB` steht vermutlich für
Zurückstufen und wird nicht benutzt.

## Windows-Versionen ohne Katalog

Von 445 Modellen mit Windows-11-Katalogen hatten am 01.01.2027 131 nur Kataloge für Versionen vor
25H2. Für 26H2 waren es 222. Der Dienst unten liefert in diesem Fall die Daten der neuesten älteren Version.

## Neuer Dienst

CMSL fragt seit Version 1.8.6 zuerst diesen Dienst ab und nutzt die Kataloge nur noch als Reserve:
`https://workforceexperience.hp.com/services/srs/api/1.1/recommendations/`

Die Parameter sind nicht dokumentiert, der Dienst nennt sie in seinen Fehlermeldungen:
`system-id`, `os-build-number`, `is-ltsc`, `os-arch` (`AMD64` oder `ARM64`). Ein Schlüssel ist nicht
nötig. Unbekannte Modelle ergeben Code 204 ohne Inhalt.

Für `8ac9` nannte er am 01.01.2027 dieselben Treiberpakete mit denselben Prüfsummen wie der
Katalog, außer `sp156886`. `softpaqDrivers` enthält je Gerät Klasse, Hersteller, Datum und Version
des Treibers. `releaseType` im Katalog und im Dienst stimmt überein, kritische Treiber gab es bei
`8ac9` und `8b41` keine.

## Treiberstände im Katalog

Geprüft am 01.01.2027 mit 26 entpackten Paketen für `8b41`: Von 1946 Angaben (Geräte-ID, Hersteller,
Datum, Version) stimmen 1942 genau mit einer INF-Datei des Pakets überein. Bei den übrigen 4 steht die
ID so nicht in der INF. 59-mal nennt der Katalog eine andere Geräteklasse als die INF, etwa `USB`
statt `Camera`. Erweiterungen waren immer als solche erkennbar.

In 110 Katalogen hatten 2226 von 2364 Treiberpaketen solche Angaben. Den übrigen 138 waren gar keine
Geräte zugeordnet. Erweiterungen und Software-Komponenten sind nur zum Teil enthalten.
