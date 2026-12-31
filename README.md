<img src="assets/logo.png" width="128" alt="">

# driver-updater-for-hp

[Deutsch](README.de.md)

> **Unofficial project.** Not affiliated with, reviewed or supported by HP Inc. HP is a
> trademark of HP Inc. and is only mentioned to say which devices the tool is made for. Use at
> your own risk, especially the BIOS update.

The command is called **`drivercli`**. It needs neither HP Image Assistant (HPIA) nor other HP
tools to install SoftPaq drivers silently.

Finds, downloads and installs drivers for HP business devices. Runs by hand on the
command line or unattended through a deployment tool such as ACMP. Drivers are installed
by `pnputil`, no HP setup is started. BIOS updates are only available through a separate
command.

## By hand

Open a console as administrator:

```text
drivercli info       model, platform ID and Windows version
drivercli scan       show missing and outdated drivers, install nothing
drivercli install    download and install matching drivers
```

`scan` and `install` remember in `C:\Windows\drivercli\cache.json` which packages have been
checked. If everything is up to date, later runs only download the HP catalog. A package is
downloaded again when HP changes it or when an affected device or its driver changes.
`install --recheck` checks everything again. Drivers that Windows already decided on during
`install` are no longer listed by `scan`.

`install` deletes the downloaded packages when it finishes. Leftovers of an aborted run are
removed by the next one.

`install` never asks questions and never restarts the computer. Screen and network may drop
out briefly. After two hours `install` starts no further drivers and ends with code 1.

## Language

Output is German on a German Windows and English everywhere else. `--lang de` or
`--lang en` sets it explicitly. This is recommended for deployment tools, because Windows may
report a different language for SYSTEM than for the signed-in user. Commands, exit codes and
JSON field names do not depend on the language. Errors about wrong arguments (code 2) are
partly in English.

## Deployment

```text
drivercli.exe install --silent --lang en
drivercli.exe install --silent --source \\server\drivercli\prod
drivercli.exe scan --json C:\Windows\Logs\drivercli\scan.json
```

`scan` installs nothing and is suitable for reporting: code 0 means up to date, code 10 means
that drivers are missing or outdated.

Without `--source` every client downloads directly from HP. With `--source` it uses prepared
drivers and needs no internet access.

Prepare a driver folder on any Windows PC:

```text
drivercli fetch --platform 8b41,8c26 --os win11-25H2 --out \\server\drivercli\test
```

- Verify with `test` first, then copy to `prod`: package folders first, `manifest.json`
  **last**. Otherwise clients see drivers that are not there yet.
- If a package fails, `fetch` ends with code 1 and the previous manifest stays valid.
- Disk space: about 6 GB per model and Windows version (EliteBook G10).
- Write access to the share for administrators only, read access for the computer accounts
  (`Domain Computers`). The tool installs whatever is there as SYSTEM.
- Model and Windows version must have been prepared, otherwise `install` ends with code 3.
- **Fresh installation:** Without a network driver the share cannot be reached. The driver has
  to come from the operating system deployment, or `--source` points to a local folder.

## BIOS and firmware

> **WARNING:** An interrupted BIOS update can make the device unusable. Do not switch it off
> or unplug it during the update and the following restart. Have the BitLocker recovery key
> ready. Try each model on a test device first.

Separate command, cannot be combined with driver installation:

```text
drivercli firmware                 show BIOS status, change nothing (code 10: update available)
drivercli firmware --flash-bios    update the BIOS without asking
```

- Uses the signed HP tool from the BIOS package. There is no automatic restart: code 3010
  means that the update completes on the next restart. Until then another call writes nothing.
- The update only starts on mains power and only if the BIOS family matches. It never
  downgrades.
- **BitLocker check:** `drivercli firmware` shows the status of the Windows drive. If protection
  is on, the update only starts if a recovery key is set up. Only its ID is shown. The tool
  cannot check whether the key is backed up in AD, Entra ID or elsewhere.
- If the status cannot be read, the update does not start.
- BitLocker is suspended until the restart. The drive is not protected until then, so restart
  soon.
- BIOS password: create a file with HP's `HpqPswd.exe` and pass it with
  `--password-file <file>`. Grant read access to administrators and SYSTEM only.
- If writing takes longer than 45 minutes, `drivercli` reports an error but does not stop the HP
  tool.
- `--log`, `--json` and `--silent` work as for `install`, but only with `--flash-bios`.
- `drivercli firmware` only displays TPM, drives and docks and compares them with HP. SSDs are
  matched by the exact model number listed in the HP package. "Different" means that the
  versions differ, but which one is newer cannot be determined.
- This firmware is not installed. HP offers either no silent installation or only one through
  `HPUP.exe`. Code 10 refers to the BIOS only.

## Options of `install`

| Option | Effect |
|---|---|
| `--source <folder>` | prepared drivers instead of download |
| `--skip-class Net,Display` | skip device classes, e.g. during working hours |
| `--recheck` | download and check packages again even if already done |
| `--log <file>` | default: `C:\Windows\Logs\drivercli\drivercli.log` |
| `--json <file>` | additionally write the result as JSON |
| `--silent` | no console output |

A proxy can be set through the environment variable `HTTPS_PROXY`.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | done or everything up to date |
| 3010 | done, restart required |
| 10 | only `scan` and `firmware`: updates available, nothing changed |
| 1 | at least one driver or the BIOS update failed, details in the log |
| 2 | wrong arguments |
| 3 | not an HP device, or model or Windows version not available |
| 4 | HP server or driver folder unreachable or damaged |
| 5 | drivercli is already running |
| 6 | no administrator rights |

Deployment tools should treat 0 and 3010 as success.

## Tested on

HP Pro Mini 400 G9 (platform ID `8AC9`) with Windows 11 25H2: drivers and BIOS update. Other
models should work the same way but have not been tested. Not tested yet: BIOS update with
active BitLocker, running as SYSTEM.

## Limits

- `install` changes neither BIOS nor firmware and installs no additional HP programs
- packages without INF drivers are skipped
- only Windows 10 and 11 on x64
- The HP catalog is not a guaranteed interface, HP may change it. Structure and verified
  behaviour (German): [docs/hp-katalog.md](docs/hp-katalog.md)

## Building

```text
cargo test
cargo build --release
```

`release.ps1` (PowerShell 7) builds the file for distribution in `dist`, without local paths in the binary.

## License

MIT, Copyright (c) 2026 Rainer Trunk. See [LICENSE](LICENSE).
