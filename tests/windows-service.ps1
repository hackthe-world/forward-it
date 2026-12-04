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
        for ($attempt = 0; $attempt -lt 30; $attempt++) {
            if (Test-Path $controlPath) {
                $control = Get-Content $controlPath -Raw | ConvertFrom-Json
                try {
                    $status = Invoke-WebRequest "https://$($control.address)/api/status" -Headers @{ 'X-Forward-It-Token' = $control.token } -SkipCertificateCheck -SkipHttpErrorCheck -TimeoutSec 2
                    if ($status.StatusCode -eq 401) { return $control }
                } catch {
                    # The control file is written before the TLS listener starts serving.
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
    Write-Output 'PASS: Windows install, automatic LocalService startup, Clerk management gate, and service restart.'
} catch {
    $log = Join-Path $agent 'service.log'
    if (Test-Path $log) { Get-Content $log }
    throw
} finally {
    Invoke-InstalledProcess (Join-Path $install 'Uninstall.exe') '/S'
}
