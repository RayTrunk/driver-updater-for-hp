# Privacy

[Deutsch](PRIVACY.de.md)

This page describes what `drivercli` 0.7.0 stores and transmits. The short version: there is no
telemetry, no user account and no server of mine. I do not receive any data from the program.

## Connections

`drivercli` only connects to the internet when you run one of these commands:

| Command | Server | What is transmitted |
|---|---|---|
| `scan`, `install`, `fetch`, `firmware` | `hpia.hpcloud.hp.com`, `ftp.hp.com` (HP) | the platform ID of the PC model and the Windows version as part of the catalog address, and the names of the requested files |
| `scan`, `install`, `fetch`, only if the catalog cannot be reached or does not contain the model | `workforceexperience.hp.com` (HP) | the platform ID and the build number of the Windows version |
| `update` | `github.com` and GitHub's download servers | the request for the latest release and, with `--install`, for its files |

As with every download, these servers also see your IP address and technical details such as the
name of the HTTP library (`ureq`). What HP and GitHub do with this information is described in the
[HP privacy statement](https://www.hp.com/us-en/privacy/privacy.html) and the
[GitHub privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

The hardware is compared with the catalog on your PC. The list of your devices is not sent anywhere,
although HP could draw conclusions about the hardware from the packages that are requested.
Windows itself may contact certificate authorities to check certificates. If you set a proxy with
`HTTPS_PROXY`, the connections go through it. `info` and `install --source` need no internet
connection.

## Data on your PC

- `C:\Windows\Logs\drivercli\drivercli.log` contains the PC model, platform ID, Windows version,
  packages, results and file paths. If you use `firmware --flash-bios`, it also contains the BIOS
  version, the BitLocker status and the ID of the recovery key. The recovery key itself is never read.
- `C:\Windows\drivercli\cache.json` contains details of the HP packages and a checksum of the device
  state, so that packages do not have to be downloaded again.
- Files you request with `--json` or `--log` are written where you specify. They contain the PC model,
  JSON files also the computer name and BIOS version, and, for `scan`, the names of devices with
  their driver versions.
- Downloaded packages are deleted after the run. `fetch` keeps them in the folder you specify.

`drivercli` writes the computer name only to the JSON files and does not transmit it. It does not
read user names or serial numbers. File paths in the log can
contain names if you use such folders. You can delete all of these files at any time.

## Other programs

A BIOS update is carried out by HP's own tool from the BIOS package. If you pass a password file,
`drivercli` only hands its path to this tool and does not read or log the content. I have no influence
on what HP's tool does.

## If you contact me

If you open an issue on GitHub, its content is public. Please check logs for private details before
you attach them. Security problems can be reported [privately](SECURITY.md).

If a later version handles data differently, this page will be updated. Questions are welcome as an
[issue](https://github.com/RayTrunk/driver-updater-for-hp/issues).

Last updated: 31 December 2026
