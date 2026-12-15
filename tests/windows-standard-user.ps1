# Run only on a disposable Windows test runner.
param([Parameter(Mandatory)][string]$Installer)
$ErrorActionPreference = 'Stop'
$name = "ForwardTest" + [guid]::NewGuid().ToString('N').Substring(0, 6)
$stage = Join-Path $env:PUBLIC $name
$secret = ConvertTo-SecureString ("Aa1!" + [guid]::NewGuid().ToString('N')) -AsPlainText -Force
$account = New-LocalUser -Name $name -Password $secret
try {
    if (!(Get-LocalGroupMember -SID "S-1-5-32-545" | Where-Object { $_.SID -eq $account.SID })) {
        Add-LocalGroupMember -SID "S-1-5-32-545" -Member $account
    }
    New-Item -ItemType Directory $stage | Out-Null
    Copy-Item $Installer (Join-Path $stage 'Forward-It-Windows-x64.exe')
    Copy-Item "$PSScriptRoot/windows-service.ps1" $stage
    $credential = [pscredential]::new("$env:COMPUTERNAME\$name", $secret)
    $profilePath = Join-Path "$env:SystemDrive\Users" $name
    $sessionEnv = @{
        USERNAME = $name
        USERPROFILE = $profilePath
        LOCALAPPDATA = Join-Path $profilePath 'AppData\Local'
        APPDATA = Join-Path $profilePath 'AppData\Roaming'
        TEMP = Join-Path $profilePath 'AppData\Local\Temp'
        TMP = Join-Path $profilePath 'AppData\Local\Temp'
    }
    $test = Start-Process -FilePath "$PSHOME\pwsh.exe" -Credential $credential -LoadUserProfile -Environment $sessionEnv `
        -WorkingDirectory $stage -ArgumentList '-NoProfile -NonInteractive -File windows-service.ps1 -Installer Forward-It-Windows-x64.exe' `
        -RedirectStandardOutput "$env:RUNNER_TEMP\user-test.out" -RedirectStandardError "$env:RUNNER_TEMP\user-test.err" -PassThru
    if (!$test.WaitForExit(150000)) { throw 'Windows standard user test timed out' }
    Get-Content "$env:RUNNER_TEMP\user-test.out", "$env:RUNNER_TEMP\user-test.err"
    if ($test.ExitCode -ne 0) { throw "Windows standard user test failed ($($test.ExitCode))" }
} finally {
    Remove-LocalUser -Name $name
    Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
}
