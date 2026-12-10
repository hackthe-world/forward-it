param([Parameter(Mandatory)][string]$Installer)

$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path $Installer).Path
function Invoke-InstalledProcess([string]$Path, [string]$Arguments) {
    $errPath = Join-Path $env:RUNNER_TEMP "forward-it-stderr-$([guid]::NewGuid()).log"
    $process = Start-Process -FilePath $Path -ArgumentList $Arguments -Wait -PassThru -RedirectStandardError $errPath
    if ($process.ExitCode -ne 0) {
        $detail = Get-Content $errPath -Raw
        throw "$Path $Arguments exited with code $($process.ExitCode). $detail"
    }
}

Invoke-InstalledProcess $exe '/S'
$install = Join-Path $env:ProgramFiles 'Forward It'
$daemon = Join-Path $install 'forwarditd.exe'
foreach ($arch in @('amd64','arm64')) {
    foreach ($binary in @('frps','forwarditd')) {
        if (!(Test-Path (Join-Path $install "relay-payload/$arch/$binary"))) {
            throw "Missing bundled Linux relay payload $arch/$binary"
        }
    }
}

$agent = Join-Path $env:LOCALAPPDATA 'forward-it\agent'
$relay = Join-Path $env:RUNNER_TEMP 'forward-it-relay-fixture'

try {
    Invoke-InstalledProcess $daemon "relay init --dir `"$relay`" --host 127.0.0.1 --tunnel-port 47223 --ports 47224"
    New-Item -ItemType Directory -Force $agent | Out-Null
    $pairing = Get-Content (Join-Path $relay 'pairing.json') -Raw | ConvertFrom-Json -AsHashtable
    @{ relay = $pairing } | ConvertTo-Json -Depth 10 | Set-Content (Join-Path $agent 'agent.json') -Encoding utf8NoBOM
    $pairing['certificate'] | Set-Content (Join-Path $agent 'relay.pem') -Encoding utf8NoBOM
    '{"proxies":[]}' | Set-Content (Join-Path $agent 'forwards.json') -Encoding utf8NoBOM
    Invoke-InstalledProcess $daemon "agent service-install --dir `"$agent`""

    function Read-Control {
        $controlPath = Join-Path $agent 'control.json'
        $inputPath = Join-Path $env:RUNNER_TEMP 'forward-it-control-request.json'
        $errorPath = Join-Path $env:RUNNER_TEMP 'forward-it-control-error.log'
        $outputPath = Join-Path $env:RUNNER_TEMP 'forward-it-control-output.json'
        '{}' | Set-Content $inputPath -Encoding utf8NoBOM
        for ($attempt = 0; $attempt -lt 30; $attempt++) {
            if (Test-Path $controlPath) {
                $control = Get-Content $controlPath -Raw | ConvertFrom-Json
                $args = "desktop request --dir `"$agent`" --method status"
                $process = Start-Process -FilePath $daemon -ArgumentList $args -Wait -PassThru `
                    -RedirectStandardInput $inputPath -RedirectStandardError $errorPath -RedirectStandardOutput $outputPath
                if ($process.ExitCode -eq 0) {
                    $status = Get-Content $outputPath -Raw | ConvertFrom-Json
                    if ($status.relay -ne '127.0.0.1:47223') { throw 'Incorrect relay status.' }
                    try {
                        Invoke-WebRequest -Uri "https://$($control.address)/api/status" -SkipCertificateCheck | Out-Null
                        throw 'The local service accepted a request without its control token.'
                    } catch [Microsoft.PowerShell.Commands.HttpResponseException] {
                        if ([int]$_.Exception.Response.StatusCode -ne 401) { throw }
                    }
                    return $control
                }
            }
            Start-Sleep -Milliseconds 500
        }
        throw 'The Windows service did not publish an authenticated control endpoint.'
    }

    $first = Read-Control
    $service = Get-CimInstance Win32_Service -Filter "Name='ForwardItAgent'"
    if ($service.State -ne 'Running' -or $service.StartMode -ne 'Auto' -or $service.StartName -notmatch 'LocalService$') {
        throw 'Forward It is not running as an automatic, least-privilege Windows service.'
    }
    Restart-Service ForwardItAgent
    $second = Read-Control
    if ($first.token -eq $second.token) { throw 'The control credentials did not rotate on service restart.' }
    Write-Output 'PASS: Windows install, automatic LocalService startup, local management authentication, and service restart.'
} catch {
    $log = Join-Path $agent 'service.log'
    if (Test-Path $log) { Get-Content $log }
    throw
} finally {
    Invoke-InstalledProcess (Join-Path $install 'Uninstall.exe') '/S'
}
