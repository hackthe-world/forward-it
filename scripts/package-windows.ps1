$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Join-Path $PSScriptRoot '..')

$cargoTarget = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PWD 'desktop\target' }
$env:CARGO_TARGET_DIR = $cargoTarget
$tempRoot = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { [IO.Path]::GetTempPath() }
$stage = Join-Path $tempRoot "forward-it-$([guid]::NewGuid())"
New-Item -ItemType Directory -Path $stage | Out-Null
try {
    & "$PSScriptRoot/build-frp.ps1" -OutputDirectory $stage
    Copy-Item README.md $stage
    cargo build --locked --release --manifest-path desktop/Cargo.toml
    Copy-Item (Join-Path $cargoTarget 'release\forward-it.exe') (Join-Path $stage 'Forward It.exe')
    $env:CGO_ENABLED = '0'
    go build -trimpath -ldflags '-H windowsgui' -o (Join-Path $stage 'forwarditd.exe') ./cmd/forwarditd

    $env:GOOS = 'linux'
    try {
        foreach ($arch in @('amd64', 'arm64')) {
            $env:GOARCH = $arch
            go build -trimpath -o (Join-Path $stage "relay-payload/$arch/forwarditd") ./cmd/forwarditd
        }
    } finally {
        Remove-Item Env:GOOS, Env:GOARCH -ErrorAction SilentlyContinue
    }

    $nsis = Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe'
    if (!(Test-Path $nsis)) { throw 'Install NSIS to compile the Windows installer.' }
    New-Item -ItemType Directory -Path dist -Force | Out-Null
    $installer = Join-Path $PWD 'dist\Forward-It-Windows-x64.exe'
    & $nsis "/DPAYLOAD=$stage" "/DOUTPUT=$installer" 'packaging\windows.nsi'
} finally {
    Remove-Item $stage -Recurse -Force
}
