# Signs dist\drivercli.exe for a release. Asks for the password of the secret key.
#   .\sign.ps1 -NewKey   creates the key pair once
#   .\sign.ps1           signs the file built by release.ps1
param(
    [string]$Key = "$env:USERPROFILE\.drivercli-signing\drivercli.key",
    [switch]$NewKey
)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$rsign = (Get-Command rsign -ErrorAction SilentlyContinue)?.Source ?? 'target\rsign\bin\rsign.exe'
if (-not (Test-Path $rsign)) { throw 'rsign not found. Install it with: cargo install rsign2 --locked' }

if ($NewKey) {
    if (Test-Path $Key) { throw "$Key already exists. A new key would lock out all installed versions." }
    New-Item -ItemType Directory -Force (Split-Path $Key) | Out-Null
    & $rsign generate -E -s $Key -p "$Key.pub"
    if ($LASTEXITCODE -ne 0) { throw 'Creating the key failed' }
    "`nPublic key for PUBLIC_KEYS in src\update.rs:"
    (Get-Content "$Key.pub")[-1]
    "`nBack up $Key and its password in two places outside this PC. Never put it on GitHub."
    return
}

$exe = 'dist\drivercli.exe'
$signature = "$exe.minisig"
$version = (& $exe --version)
Remove-Item $signature -ErrorAction SilentlyContinue
& $rsign sign -s $Key -x $signature -t $version $exe
if ($LASTEXITCODE -ne 0 -or -not (Test-Path $signature)) { throw 'Signing failed' }
# Check against the key that is built into the program, not against the one next to the secret key.
$public = [regex]::Match((Get-Content src\update.rs -Raw), 'PUBLIC_KEYS: &\[&str\] = &\["([^"]+)"').Groups[1].Value
if (-not $public) { throw 'PUBLIC_KEYS in src\update.rs is empty' }
& $rsign verify -P $public -x $signature $exe
if ($LASTEXITCODE -ne 0) { throw 'The signature does not match PUBLIC_KEYS in src\update.rs' }
"`n$version is signed: $signature"
