param([Parameter(Mandatory)][string]$OutputDirectory)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$repo = Split-Path $PSScriptRoot -Parent
$scratch = Join-Path ([IO.Path]::GetTempPath()) "forward-it-frp-$([guid]::NewGuid())"
New-Item -ItemType Directory -Path $scratch | Out-Null
try {
    $archive = Join-Path $scratch 'frp.tar.gz'
    Invoke-WebRequest 'https://codeload.github.com/fatedier/frp/tar.gz/refs/tags/v0.72.0' -OutFile $archive
    if ((Get-FileHash $archive -Algorithm SHA256).Hash.ToLowerInvariant() -ne '20e2249c2b17cb7624317b0a9a0baed06c80c547d27568d18a32c78e46d79230') {
        throw 'Unexpected frp source checksum.'
    }
    tar -xzf $archive -C $scratch
    Push-Location (Join-Path $scratch 'frp-0.72.0')
    try {
        git apply (Join-Path $repo 'packaging/frp-pq.patch')
        Copy-Item (Join-Path $repo 'tests/frp-pq_test.go') 'pkg/transport/forward_it_pq_test.go'
        $env:GOTOOLCHAIN = 'go1.27.5'
        $env:CGO_ENABLED = '0'
        go test -tags forwardit_frp_test ./pkg/transport
        New-Item -ItemType Directory -Force $OutputDirectory | Out-Null
        go build -trimpath -tags noweb -ldflags '-s -w' -o (Join-Path $OutputDirectory 'frpc.exe') ./cmd/frpc
        $env:GOOS = 'linux'
        try {
            foreach ($arch in @('amd64', 'arm64')) {
                $env:GOARCH = $arch
                $relay = Join-Path $OutputDirectory "relay-payload/$arch"
                New-Item -ItemType Directory -Force $relay | Out-Null
                go build -trimpath -tags noweb -ldflags '-s -w' -o (Join-Path $relay 'frps') ./cmd/frps
            }
        } finally {
            Remove-Item Env:GOOS, Env:GOARCH -ErrorAction SilentlyContinue
        }
        Copy-Item LICENSE (Join-Path $OutputDirectory 'LICENSE-frp')
    } finally {
        Pop-Location
    }
} finally {
    Remove-Item $scratch -Recurse -Force
}
