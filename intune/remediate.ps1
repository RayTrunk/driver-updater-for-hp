# Intune remediation, remediation script: installs the drivers found by detect.ps1.
param([string]$Exe = "$env:ProgramW6432\drivercli\drivercli.exe")
if (-not (Test-Path $Exe)) { 'drivercli is not installed'; exit 1 }

& $Exe install --silent --lang en --json "$env:windir\Logs\drivercli\install.json"
switch ($LASTEXITCODE) {
    0       { 'Drivers installed'; exit 0 }
    3010    { 'Drivers installed, restart required'; exit 0 }
    default { "Installation failed with exit code $_, see C:\Windows\Logs\drivercli\drivercli.log"; exit 1 }
}
