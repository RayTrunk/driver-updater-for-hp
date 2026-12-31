# Intune remediation, detection script: reports missing or outdated HP drivers.
# Exit 0 = up to date, 1 = updates available (starts the remediation), 2 = could not check.
param(
    # ProgramW6432 is correct in 32-bit and 64-bit PowerShell.
    [string]$Exe  = "$env:ProgramW6432\drivercli\drivercli.exe",
    [string]$Json = "$env:windir\Logs\drivercli\scan.json"
)
if (-not (Test-Path $Exe)) { 'drivercli is not installed'; exit 2 }

& $Exe scan --lang en --json $Json | Out-Null
$code = $LASTEXITCODE
if ($code -eq 0)  { 'Drivers are up to date'; exit 0 }
if ($code -ne 10) { "Scan failed with exit code $code"; exit 2 }

$open = @((Get-Content $Json -Raw -Encoding UTF8 | ConvertFrom-Json).drivers |
    Where-Object { $_.status -ne 'windows_decides' })
$packages = @($open | ForEach-Object { "$($_.package_id) $($_.package_name)" } | Select-Object -Unique)
$text = "$($open.Count) driver updates: " + ($packages -join '; ')
# Intune keeps at most 2048 characters.
$text.Substring(0, [Math]::Min($text.Length, 2000))
exit 1
