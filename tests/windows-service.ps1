param([Parameter(Mandatory)][string]$Installer)

$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path $Installer).Path
# Start-Process -Credential inherits the runner's environment even after
# loading the new profile. Resolve the profile from the actual Windows SID.
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$env:USERPROFILE = Get-ItemPropertyValue "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$sid" ProfileImagePath
$env:LOCALAPPDATA = Join-Path $env:USERPROFILE 'AppData\Local'
$env:APPDATA = Join-Path $env:USERPROFILE 'AppData\Roaming'
$env:USERNAME = Split-Path $env:USERPROFILE -Leaf
if ($env:USERNAME -notlike 'ForwardTest*') { throw "Unexpected test user profile" }
$env:TEMP = $env:TMP = $env:RUNNER_TEMP = Join-Path $env:LOCALAPPDATA "Temp"
New-Item -ItemType Directory -Force $env:TEMP | Out-Null
function Invoke-InstalledProcess([string]$Path, [string]$Arguments) {
    $errPath = Join-Path $env:RUNNER_TEMP "forward-it-stderr-$([guid]::NewGuid()).log"
    $process = Start-Process -FilePath $Path -ArgumentList $Arguments -PassThru -RedirectStandardError $errPath
    if (!$process.WaitForExit(45000)) { throw "Timed out waiting for $Path $Arguments" }
    if ($process.ExitCode -ne 0) {
        $detail = Get-Content $errPath -Raw
        throw "$Path $Arguments exited with code $($process.ExitCode). $detail"
    }
}

if ([Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw "Run this test from a standard Windows account."
}
Invoke-InstalledProcess $exe '/S'
$install = Join-Path $env:LOCALAPPDATA 'Programs\Forward It'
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
    $pairing = Join-Path $relay 'pairing.json'
    Invoke-InstalledProcess $daemon "agent init --dir `"$agent`" --pairing `"$pairing`""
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
    if (Get-Service ForwardItAgent -ErrorAction SilentlyContinue) { throw 'Unexpected system service' }
    $runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
    $entry = Get-ItemPropertyValue $runKey 'Forward It'
    if ($entry -ne ('"' + $daemon + '" agent service-run')) { throw "Incorrect sign-in command $entry" }
    Invoke-InstalledProcess $daemon "agent service-stop --dir `"$agent`""
    if (Test-Path (Join-Path $agent 'control.json')) { throw 'Stop did not clean up local control.' }
    # Simulate the registered sign-in command, then an in-place update.
    $login = Start-Process -FilePath $daemon -ArgumentList 'agent service-run' -PassThru
    $second = Read-Control
    if ($first.token -eq $second.token) { throw 'Credentials did not rotate on restart.' }
    Invoke-InstalledProcess $exe '/S'
    $third = Read-Control
    if ($third.token -eq $second.token) { throw 'Update did not restart the agent.' }
} catch {
    $log = Join-Path $agent 'service.log'
    if (Test-Path $log) { Get-Content $log }
    throw
} finally {
    Invoke-InstalledProcess (Join-Path $install 'Uninstall.exe') '/S'
}
# NSIS copies the uninstaller to a temp directory before running it.
for ($attempt = 0; $attempt -lt 60 -and (Test-Path $daemon); $attempt++) { Start-Sleep -Milliseconds 250 }
if ((Test-Path $daemon) -or (Test-Path (Join-Path $agent 'control.json')) -or
    (Get-ItemPropertyValue $runKey 'Forward It' -ErrorAction SilentlyContinue)) { throw 'Incomplete uninstall' }
if (!(Test-Path (Join-Path $agent 'agent.json'))) { throw 'Uninstall removed pairing' }
Write-Output 'PASS: Windows user install, local authentication, sign-in, update, and uninstall.'
