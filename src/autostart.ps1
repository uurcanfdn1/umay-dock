$ErrorActionPreference = 'Stop'
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$task = "Umay Dock ($sid)"
$legacy = Get-ScheduledTask -TaskPath '\' -TaskName "Kenar Alpha ($sid)" -ErrorAction SilentlyContinue
$existing = Get-ScheduledTask -TaskPath '\' -TaskName $task -ErrorAction SilentlyContinue
if (!$env:KENAR_LOGON_EXE) {
    if ($existing) {
        Unregister-ScheduledTask -InputObject $existing -Confirm:$false
    }
    if ($legacy) {
        Unregister-ScheduledTask -InputObject $legacy -Confirm:$false
    }
    exit
}

$exe = $env:KENAR_LOGON_EXE
$arguments = '--background --startup'
if ($existing -and $existing.State -ne 'Disabled' -and
    $existing.Actions.Count -eq 1 -and $existing.Actions[0].Execute -eq $exe -and
    $existing.Actions[0].Arguments -eq $arguments -and !$legacy) {
    exit
}

$action = New-ScheduledTaskAction -Execute $exe -Argument $arguments -WorkingDirectory (Split-Path -LiteralPath $exe)
$trigger = New-ScheduledTaskTrigger -AtLogOn -User $sid
$trigger.Delay = 'PT3S'
$principal = New-ScheduledTaskPrincipal -UserId $sid -LogonType Interactive -RunLevel Limited
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
    -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew -Priority 5
Register-ScheduledTask -TaskPath '\' -TaskName $task -Action $action -Trigger $trigger `
    -Principal $principal -Settings $settings -Description 'Windows oturumu açıldığında Umay Dock başlar.' -Force | Out-Null
if ($legacy) {
    Unregister-ScheduledTask -InputObject $legacy -Confirm:$false
}
