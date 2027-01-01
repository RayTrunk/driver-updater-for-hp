# Datenschutz

[English](PRIVACY.md)

Diese Seite beschreibt, was `drivercli` 0.7.0 speichert und überträgt. Kurz gesagt: Es gibt keine
Telemetrie, kein Benutzerkonto und keinen Server von mir. Ich bekomme vom Programm keinerlei Daten.

## Verbindungen

`drivercli` geht nur ins Internet, wenn du einen dieser Befehle ausführst:

| Befehl | Server | Was übertragen wird |
|---|---|---|
| `scan`, `install`, `fetch`, `firmware` | `hpia.hpcloud.hp.com`, `ftp.hp.com` (HP) | Platform-ID des PC-Modells und Windows-Version als Teil der Katalogadresse, dazu die Namen der abgerufenen Dateien |
| `scan`, `install`, `fetch`, nur wenn der Katalog nicht erreichbar ist oder das Modell dort fehlt | `workforceexperience.hp.com` (HP) | Platform-ID und Buildnummer der Windows-Version |
| `update` | `github.com` und die Downloadserver von GitHub | die Abfrage der neuesten Version und mit `--install` der Abruf ihrer Dateien |

Wie bei jedem Download sehen diese Server auch deine IP-Adresse und technische Angaben wie den Namen
der HTTP-Bibliothek (`ureq`). Was HP und GitHub damit machen, steht in der
[Datenschutzerklärung von HP](https://www.hp.com/de-de/privacy/privacy.html) und in der
[Datenschutzerklärung von GitHub](https://docs.github.com/de/site-policy/privacy-policies/github-general-privacy-statement).

Verglichen wird die Hardware auf deinem PC. Die Liste deiner Geräte wird nirgendwohin gesendet.
Aus den abgerufenen Paketen könnte HP aber auf die verbaute Hardware schließen.
Windows selbst kann Zertifizierungsstellen kontaktieren, um Zertifikate zu prüfen. Ist mit
`HTTPS_PROXY` ein Proxy eingestellt, laufen die Verbindungen darüber. `info` und `install --source`
brauchen keine Internetverbindung.

## Daten auf deinem PC

- `C:\Windows\Logs\drivercli\drivercli.log` enthält PC-Modell, Platform-ID, Windows-Version, Pakete,
  Ergebnisse und Dateipfade. Bei `firmware --flash-bios` stehen dort auch BIOS-Version,
  BitLocker-Zustand und die Kennung des Wiederherstellungsschlüssels. Der Schlüssel selbst wird nie
  gelesen.
- `C:\Windows\drivercli\cache.json` enthält Angaben zu den HP-Paketen und eine Prüfsumme des
  Gerätestands, damit Pakete nicht erneut geladen werden müssen.
- Dateien, die du mit `--json` oder `--log` anforderst, landen am angegebenen Ort. Sie enthalten das
  PC-Modell, JSON-Dateien auch PC-Name und BIOS-Version, und bei `scan` die Namen von Geräten mit
  ihren Treiberversionen.
- Geladene Pakete werden nach dem Lauf gelöscht. `fetch` behält sie im angegebenen Ordner.

Den PC-Namen schreibt `drivercli` nur in die JSON-Dateien, übertragen wird er nicht. Benutzernamen
und Seriennummern liest es nicht aus. Dateipfade im Log können Namen
enthalten, wenn deine Ordner so heißen. Alle diese Dateien kannst du jederzeit löschen.

## Andere Programme

Ein BIOS-Update führt das HP-Werkzeug aus dem BIOS-Paket aus. Gibst du eine Passwortdatei an, reicht
`drivercli` nur deren Pfad weiter und liest oder protokolliert den Inhalt nicht. Was das HP-Werkzeug
macht, kann ich nicht beeinflussen.

## Wenn du mich kontaktierst

Ein Issue auf GitHub ist öffentlich. Sieh Logs vor dem Anhängen auf private Angaben durch.
Sicherheitsprobleme kannst du [vertraulich melden](SECURITY.md).

Geht eine spätere Version anders mit Daten um, wird diese Seite angepasst. Fragen gern als
[Issue](https://github.com/RayTrunk/driver-updater-for-hp/issues).

Stand: 31. Dezember 2026
