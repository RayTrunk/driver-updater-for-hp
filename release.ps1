# Builds dist\drivercli.exe without local paths and user names in the binary.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$flags = @(
    '-C', 'target-feature=+crt-static'   # as in .cargo\config.toml, which is overridden here
    "--remap-path-prefix=$cargoHome=cargo"
    "--remap-path-prefix=$PSScriptRoot=."
)
$before = $env:CARGO_ENCODED_RUSTFLAGS
try {
    # Separated by 0x1f, so paths may contain spaces.
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
    cargo build --release --locked --target-dir target\dist
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $before
}
$exe = 'target\dist\release\drivercli.exe'
$text = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes((Resolve-Path $exe)))
if ($text.Contains($env:USERPROFILE)) { throw 'The binary still contains the user profile path' }
New-Item -ItemType Directory -Force dist | Out-Null
Remove-Item dist\drivercli.exe.minisig -ErrorAction SilentlyContinue   # belongs to the previous build
Copy-Item $exe, LICENSE, README.md, README.de.md dist -Force
# Then run sign.ps1. `drivercli update` needs the EXE, the checksum and the signature.
$hash = (Get-FileHash dist\drivercli.exe -Algorithm SHA256).Hash.ToLower()
[IO.File]::WriteAllText("$PSScriptRoot\dist\drivercli.exe.sha256", "$hash  drivercli.exe`n")
"SHA-256: $hash"
