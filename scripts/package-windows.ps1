$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Join-Path $PSScriptRoot '..')

$cargoTarget = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PWD 'desktop\target' }
$env:CARGO_TARGET_DIR = $cargoTarget
$tempRoot = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { [IO.Path]::GetTempPath() }
$stage = Join-Path $tempRoot "forward-it-$([guid]::NewGuid())"
New-Item -ItemType Directory -Path $stage | Out-Null
try {
    $archive = Join-Path $stage 'frp.zip'
    Invoke-WebRequest 'https://github.com/fatedier/frp/releases/download/v0.71.1/frp_0.71.1_windows_amd64.zip' -OutFile $archive
    if ((Get-FileHash $archive -Algorithm SHA256).Hash.ToLowerInvariant() -ne 'b90074b2b6a1d792a7a40f085ac6d276bcab2d1bc60201f8a86ca53ce65ce821') {
        throw 'Unexpected frp release checksum.'
    }
    Expand-Archive -Path $archive -DestinationPath $stage
    $frp = Join-Path $stage 'frp_0.71.1_windows_amd64'
    Copy-Item (Join-Path $frp 'frpc.exe') $stage
    Copy-Item (Join-Path $frp 'LICENSE') (Join-Path $stage 'LICENSE-frp')
    Copy-Item README.md $stage
    cargo build --locked --release --manifest-path desktop/Cargo.toml
    Copy-Item (Join-Path $cargoTarget 'release\forward-it.exe') (Join-Path $stage 'Forward It.exe')
    $env:CGO_ENABLED = '0'
    go build -trimpath -ldflags '-H windowsgui' -o (Join-Path $stage 'forwarditd.exe') ./cmd/forwarditd

    $nsis = Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe'
    if (!(Test-Path $nsis)) { throw 'Install NSIS to compile the Windows installer.' }
    New-Item -ItemType Directory -Path dist -Force | Out-Null
    $installer = Join-Path $PWD 'dist\Forward-It-Windows-x64.exe'
    & $nsis "/DPAYLOAD=$stage" "/DOUTPUT=$installer" 'packaging\windows.nsi'
} finally {
    Remove-Item $stage -Recurse -Force
}
