<img src="assets/logo.png" width="128" alt="">

# driver-updater-for-hp

[Deutsch](README.de.md)

`drivercli` is a command line tool that finds, downloads and installs drivers for HP business
PCs. You can run it by hand or let a deployment tool such as ACMP run it unattended. It gets
the drivers from HP's own catalog and installs them with Windows' `pnputil`, so you need
neither HP Image Assistant (HPIA) nor any HP setup program. There is also a separate command
that updates the BIOS.

> **Unofficial project.** It is not affiliated with HP Inc., and HP has neither reviewed it nor
> does it provide support. HP is a trademark of HP Inc. and is mentioned here only to say which
> devices the tool is made for. Use it at your own risk, especially the BIOS update.

## Installation

With the Windows Package Manager, in a console as administrator:

```powershell
winget install RayTrunk.drivercli --scope machine
```

Open a new console afterwards so that Windows finds `drivercli`. Updates come with
`winget upgrade RayTrunk.drivercli`. A new version can take a few days to appear there.

Or download `drivercli.exe` from the
[latest release](https://github.com/RayTrunk/driver-updater-for-hp/releases/latest). It is a single
file and needs no setup.

## By hand

Open a console as administrator:

```text
drivercli info       model, platform ID and Windows version
drivercli scan       show missing and outdated drivers, install nothing
drivercli install    download and install matching drivers

drivercli install --select    choose drivers from a table
```

With `--select` you enter the numbers of the drivers you want:

```text
No  Status    Driver                         Installed    Available   Importance   Package
--  --------  -----------------------------  -----------  ----------  -----------  --------
 1  outdated  Intel Bluetooth Driver         24.30.1.1    24.80.0.2   routine      sp175217
 2  outdated  Intel HID Event Filter Driver  2.2.2.10     2.2.2.17    routine      sp172138

Install which ones? (e.g. 1,3 or all, Enter = cancel): 1,2
```

`scan` compares the drivers with the data in HP's catalog and downloads no packages for that. The
table of `--select` is made the same way, only your selection is downloaded. Additional components
such as audio extensions are not always in the catalog. If it lists no devices at all for a package,
`scan` says so.

`scan --full` opens all matching packages instead. This is more precise, but it downloads a lot the
first time (about 1.2 GB on a Pro Mini 400 G9) and needs administrator rights. `install` always works
this precisely.

`scan --full` and `install` remember in `C:\Windows\drivercli\cache.json` which packages have been
checked. If everything is up to date, later runs only download the HP catalog. A package is
downloaded again when HP changes it or when an affected device or its driver changes.
`install --recheck` checks everything again. Drivers that Windows already decided on during
`install` are no longer listed by `scan`.

Keep about 8 GB free on the system drive for the first run. If there is not enough space for a
package, `drivercli` skips it with a clear message, ends with code 1 and tries again next time.

`install` deletes the downloaded packages when it finishes. Leftovers of an aborted run are
removed by the next one.

`install` asks no questions (except with `--select`) and does not restart the computer. Screen and
network may drop out briefly while it runs. After two hours `install` starts no further drivers and
ends with code 1.

## Language

Output is German on a German Windows and English everywhere else. `--lang de` or
`--lang en` sets it explicitly. This is recommended for deployment tools, because Windows may
report a different language for SYSTEM than for the signed-in user. Commands, exit codes and
JSON field names do not depend on the language. Errors about wrong arguments (code 2) are
partly in English.

## Updating drivercli and verifying the file

```text
drivercli update              check GitHub for a new version, change nothing (code 10: available)
drivercli update --install    download it, verify it and replace this EXE
```

`drivercli` never updates itself on its own. The new file is only put in place if it carries a valid
signature from the publisher, its SHA-256 checksum matches and it reports the expected version.
Otherwise the old file stays. The previous version remains next to it as `drivercli.exe.old` until
the next start. If `drivercli` was installed with winget, it only points to `winget upgrade`.

Every release contains `drivercli.exe.sha256`. To check a download by hand, compare it with:

```powershell
Get-FileHash .\drivercli.exe
```

The checksum only detects damaged downloads. Since version 0.5.3 every release is also signed with
[minisign](https://jedisct1.github.io/minisign/). The secret key is not on GitHub, so somebody who
takes over the account cannot publish an update that `drivercli` accepts. To check the signature by
hand:

```text
minisign -Vm drivercli.exe -P RWT/69CdxVzbphkZhPYLOYd9m8Gag+A6sEcK6GyoVoL1NF+3U9Bwf/Us
```

## Deployment

```text
drivercli.exe install --silent --lang en
drivercli.exe install --silent --source \\server\drivercli\prod
drivercli.exe scan --json C:\Windows\Logs\drivercli\scan.json
```

`scan` installs nothing and is suitable for reporting: code 0 means up to date, code 10 means
that drivers are missing or outdated. The JSON also contains the computer name and BIOS version.
`complete` is `false` there if only the catalog was used for the comparison.

Without `--source` every client downloads directly from HP. With `--source` it uses prepared
drivers and needs no internet access.

For Microsoft Intune there is a [guide with sample scripts](docs/intune.md).

Prepare a driver folder on any Windows PC:

```text
drivercli fetch --platform 8b41,8c26 --os win11-25H2 --out \\server\drivercli\test
```

Test the drivers from `test` before you copy them to `prod`. Copy the package folders first and
`manifest.json` last, otherwise clients see drivers that are not there yet. If a package fails,
`fetch` ends with code 1 and the previous manifest stays valid. For the EliteBook G10, one
Windows version took about 6 GB.

Only administrators should have write access to the share, because the tool installs whatever is
there as SYSTEM. The computer accounts (`Domain Computers`) need read access. If the model or
Windows version has not been prepared, `install` ends with code 3.

On a freshly installed PC without a network driver, the share cannot be reached. Either the
driver comes with your operating system deployment, or you point `--source` to a local folder.

## BIOS and firmware

> **WARNING:** An interrupted BIOS update can make the device unusable. Do not switch it off
> or unplug it during the update and the following restart. Have the BitLocker recovery key
> ready. Try each model on a test device first.

Separate command, cannot be combined with driver installation:

```text
drivercli firmware                 show BIOS status, change nothing (code 10: update available)
drivercli firmware --flash-bios    update the BIOS without asking
```

The update uses the signed HP tool from the BIOS package. `drivercli` does not restart the
computer. Code 3010 means that the update completes on the next restart, and until then another
call writes nothing. It only starts on mains power and if the BIOS family matches, and it never
downgrades. If writing takes longer than 45 minutes, `drivercli` reports an error but leaves the
HP tool running, because stopping it halfway would be worse. As long as it runs, `install` and
another BIOS update refuse to start with code 1, so that nothing asks for a restart.

`drivercli firmware` also shows the BitLocker status of the Windows drive. If protection is on,
the update only starts when a recovery key has been set up. The output contains the ID of that
key, never the key itself. Whether it is backed up in AD, Entra ID or elsewhere is something you
have to check yourself. If the status cannot be read, the update does not start. BitLocker stays
suspended until the restart, so do not wait too long with it.

If a BIOS password is set, create a file with HP's `HpqPswd.exe` and pass it with
`--password-file <file>`. Only administrators and SYSTEM should be able to read that file.
`--log`, `--json` and `--silent` work as for `install`, but only together with `--flash-bios`.

TPM, drives and docks are listed and compared with HP, but not updated. For these, HP offers
either no silent installation or only one through `HPUP.exe`. SSDs are matched by the exact model
number from the HP package. "Different" means that the versions differ and the tool cannot tell
which one is newer. Code 10 refers to the BIOS only.

If there is a newer BIOS, `drivercli firmware` lists all versions released since then with their
dates and marks those that HP rates critical.

## Options of `install`

| Option | Effect |
|---|---|
| `--source <folder>` | prepared drivers instead of download |
| `--skip-class Net,Display` | skip device classes, e.g. during working hours |
| `--only sp175179,sp174725` | only these packages, `scan` shows the numbers |
| `--select` | show a list in the terminal, enter numbers, install only those |
| `--recheck` | download and check packages again even if already done |
| `--log <file>` | default: `C:\Windows\Logs\drivercli\drivercli.log` |
| `--json <file>` | additionally write the result as JSON |
| `--silent` | no console output |

`--only` ends with code 1 if HP does not offer one of the packages for the model, or no longer does.
The others are installed anyway.

`--select` is meant for work on a single PC and cannot be combined with `--only`, `--json` or
`--silent`. Without the terminal of a logged-on user, for example in a software deployment, it ends
immediately with code 2. Without input it stops after 10 minutes.

`scan` and `--select` show how important HP rates each package. In the catalogs I looked at, no
driver was rated "critical", so there is no filter for it.

A proxy can be set through the environment variable `HTTPS_PROXY`.

## If HP has nothing for the Windows version

Many older models have no HP catalog for the latest Windows. `drivercli` then uses the one for the
next older version of the same Windows and says so. This also applies to `fetch` and `firmware`. The
JSON of `scan` contains the version used as `catalog_os`.

If the catalog cannot be reached or does not contain the model, `scan`, `install` and `fetch` ask the
new service that HP's PowerShell module CMSL uses as well. Its answer is not signed, so the usual
rules apply: every package must come from `ftp.hp.com`, match the checksum and be signed by HP. This
service is never used for BIOS updates.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | done or everything up to date |
| 3010 | done, restart required |
| 10 | only `scan`, `firmware` and `update`: updates available, nothing changed |
| 1 | at least one driver or the BIOS update failed, details in the log |
| 2 | wrong arguments |
| 3 | not an HP device, or model or Windows version not available |
| 4 | HP server or driver folder unreachable or damaged |
| 5 | drivercli is already running |
| 6 | no administrator rights |

Deployment tools should treat 0 and 3010 as success.

## Tested on

So far the tool has run on five HP Pro Mini 400 G9 (platform IDs `8AC9` and `8955`) with Windows 11.

| Version | Windows | Result |
|---|---|---|
| 0.7.0 | 24H2 | `scan` found the same 9 outdated packages as `scan --full`, `install` then installed 30 drivers without errors |
| 0.7.0 | 25H2 | `install` installed 26 drivers without errors |
| 0.6.0 | 25H2 | `install --select` installed 28 drivers without errors |
| 0.6.0 | 25H2 | BIOS update from 02.21.00 to 02.24.01, without BitLocker |

Not tried yet:

- other models, but they use the same catalog format
- the fallback to older catalogs on a PC that needs it (tested against HP's servers)
- the BIOS update with BitLocker turned on
- installing drivers as SYSTEM. A run from a scheduled task worked, but there were no new drivers
  to install

Feedback on other models is welcome as an issue. Please remove the computer name from JSON files first.

## Security

`drivercli` needs administrator rights, so here is what it does with them.

The driver catalog and the SoftPaqs come from HP over HTTPS. The catalog must carry a valid
signature from HP. Only if it is not available for drivers does the tool use the unsigned data from
HP's new service. In both cases each SoftPaq must match the given SHA-256 value and be signed by HP,
otherwise it is not opened. The drivers are then installed by Windows itself through
`pnputil`, which applies its usual driver signature rules.

Files are unpacked in a folder that only administrators and SYSTEM can access, and deleted
afterwards. There is no telemetry, see [Privacy](PRIVACY.md). The tool only contacts HP, and GitHub
if you run `drivercli update`. It writes to the BIOS only with `firmware --flash-bios`.

You should also know the limits. The EXE has no Windows code signing certificate, and there has been no professional
security audit. The code was written with a lot of help from an AI assistant and reviewed with AI
as well. Certificate revocation is not checked. With `--source`, the tool trusts the folder you
point it to, so only administrators should be able to write there. If you want to be sure, read the
source and build it yourself.

Please report security problems [privately](SECURITY.md) instead of opening a public issue.

## Limits

- `install` changes neither BIOS nor firmware and installs no additional HP programs
- packages without INF drivers are skipped
- `install` skips drivers that are signed by the manufacturer only and not by Microsoft, if Windows does
  not trust that publisher yet. Otherwise Windows would open a window and ask. The log then says
  "skipped", and the exit code does not change because of it
- only Windows 10 and 11 on x64
- The HP catalog is not a guaranteed interface, HP may change it. Structure and verified
  behaviour (German): [docs/hp-katalog.md](docs/hp-katalog.md)

## Building

```text
cargo test
cargo build --release
```

`release.ps1` (PowerShell 7) builds the file for distribution in `dist`, without local paths in the binary.

## History

The tool was developed privately at first and tested on the device above. That is why the history
on GitHub starts with version 0.4.0.

## License

MIT, Copyright (c) 2026 Rainer Trunk. See [LICENSE](LICENSE).
