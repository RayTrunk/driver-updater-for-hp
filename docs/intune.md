# Using drivercli with Microsoft Intune

This page shows how to report missing HP drivers with Intune remediations and, if you want, install
them. The scripts have only been tested with simulated results, because I have no Intune
environment. `drivercli` itself has been run as SYSTEM from a scheduled task. If you try this,
please open an issue and tell me how it went.

## Requirements

Remediations need Windows Enterprise E3/E5, Education A3/A5 or VDA licences, and devices that are
joined to Microsoft Entra ID or hybrid joined. Microsoft lists the details in
[Remediations](https://learn.microsoft.com/en-us/intune/device-management/tools/deploy-remediations).

## 1. Deploy the EXE

Package `drivercli.exe` as a Win32 app that installs as SYSTEM and copies the file to
`C:\Program Files\drivercli`. Do not use a folder that normal users can write to, because the file
runs with full rights. An install command could look like this:

```text
powershell.exe -ExecutionPolicy Bypass -Command "New-Item -ItemType Directory -Force $env:ProgramW6432\drivercli; Copy-Item .\drivercli.exe $env:ProgramW6432\drivercli -Force"
```

As a detection rule, check the version of `C:\Program Files\drivercli\drivercli.exe` with "greater
than or equal to".

## 2. Report missing drivers

Create a remediation and upload [detect.ps1](../intune/detect.ps1) as the detection script. Leave
the remediation script empty for now and do not run the script with the logged-on credentials,
because `drivercli` should run as SYSTEM.

| Exit code | Meaning | Output |
|---|---|---|
| 0 | drivers are up to date | `Drivers are up to date` |
| 1 | updates available, Intune reports an issue | number of drivers and the SoftPaqs |
| 2 | check not possible, Intune reports no issue | the reason, for example a failed scan |

Because Intune does not count exit code 2 as an issue, look at the output column as well. You can
export the results of all devices as a CSV file.

The first scan downloads every SoftPaq that matches the device to read the driver versions. On an HP
Pro Mini 400 G9 that was about 1.2 GB. Later scans only download the catalog and packages that have
changed. Start with a small group and once a day at most.

## 3. Install the drivers

If the results look right, add [remediate.ps1](../intune/remediate.ps1) as the remediation script
and assign it to a test group first. Intune runs it on devices where the detection script ended with
code 1. Screen and network may drop out briefly.

`drivercli` never restarts the device. If a restart is needed, the output says so, and you have to
schedule it yourself. The scripts do not touch the BIOS, and I would not add
`firmware --flash-bios` to a remediation.

## Troubleshooting

`drivercli` writes its log to `C:\Windows\Logs\drivercli\drivercli.log`. The last results are next
to it in `scan.json` and `install.json`, including the computer name and BIOS version.
