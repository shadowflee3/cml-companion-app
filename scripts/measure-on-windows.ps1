# Measures what the app costs on Windows: processor time, memory, disk and threads, in the states a member has it in.
# GitHub runs it after each build. It uses a stand-in for the game and for cml.tools (examples/stand_in.rs) and replaces
# the app's settings, so don't run it on a PC where you use the app.
param(
    [string] $Exe = 'cml-companion-windows\cml-companion.exe',
    [string] $StandIn = 'windows-tests\stand_in.exe',
    [int] $Seconds = 30
)
$ErrorActionPreference = 'Stop'

$Site = 'http://127.0.0.1:38124'
$Settings = Join-Path $env:APPDATA 'CML Companion'
$Folder = Join-Path ([IO.Path]::GetTempPath()) 'cml-measure'
$Log = Join-Path $Folder 'stand-in.txt'
$Exe = (Resolve-Path $Exe).Path
$Cores = [Environment]::ProcessorCount

function Get-Uploads { @(Get-Content $Log -ErrorAction SilentlyContinue | Where-Object { $_ -like 'Uploads:*' }).Count }

# Starts the tray app in a certain state.
function Start-App([string] $token = 'on', [bool] $paused = $false, [string] $logs = $null) {
    New-Item -ItemType Directory -Force $Settings | Out-Null
    @{ site = $Site; token = $token; sc_handle = $null; paused = $paused; auto_update = $false; game_folder = $logs } |
        ConvertTo-Json | Set-Content (Join-Path $Settings 'config.json')
    # As src/secret.rs saves it.
    $text = [Text.Encoding]::UTF8.GetBytes('a-test-passphrase')
    $secret = [Security.Cryptography.ProtectedData]::Protect($text, $null, 'CurrentUser')
    [IO.File]::WriteAllBytes((Join-Path $Settings 'passphrase.bin'), $secret)
    Start-Process $Exe -PassThru
}

function Measure-App([string] $what, $app, [int] $seconds) {
    $read = { param($id) (Get-CimInstance Win32_Process -Filter "ProcessId = $id") }
    $uploads = Get-Uploads
    $before = & $read $app.Id
    $clock = [Diagnostics.Stopwatch]::StartNew()
    Start-Sleep -Seconds $seconds
    $after = & $read $app.Id
    $time = $clock.Elapsed.TotalSeconds
    $app.Refresh()
    # Win32_Process counts in units of 100 ns.
    $busy = ($after.KernelModeTime + $after.UserModeTime - $before.KernelModeTime - $before.UserModeTime) / 1e7
    [pscustomobject] @{
        State = $what
        'CPU, % of one core' = [math]::Round(100 * $busy / $time, 2)
        'CPU, % of this PC' = [math]::Round(100 * $busy / $time / $Cores, 3)
        'Memory, MB' = [math]::Round($app.WorkingSet64 / 1MB, 1)
        'Most memory, MB' = [math]::Round($app.PeakWorkingSet64 / 1MB, 1)
        Threads = $app.Threads.Count
        'Read, MB' = [math]::Round(($after.ReadTransferCount - $before.ReadTransferCount) / 1MB, 2)
        'Written, MB' = [math]::Round(($after.WriteTransferCount - $before.WriteTransferCount) / 1MB, 2)
        Uploads = (Get-Uploads) - $uploads
    }
}

function Stop-App { Start-Process $Exe 'quit' -Wait }

Remove-Item $Folder -Recurse -ErrorAction SilentlyContinue
New-Item -ItemType Directory $Folder | Out-Null
Add-Type -AssemblyName System.Security
$busyWork = @()
$server = $null
$results = try {
    $app = Start-App
    Start-Sleep -Seconds 10
    Measure-App 'No game running' $app $Seconds
    Stop-App

    $server = Start-Process $StandIn -PassThru -NoNewWindow -RedirectStandardOutput $Log
    while ((Get-Content $Log -ErrorAction SilentlyContinue) -notcontains 'Ready.') { Start-Sleep -Milliseconds 200 }

    foreach ($state in
        @{ What = 'Flying, everything shared' },
        @{ What = 'Flying, paused'; Paused = $true },
        @{ What = 'Flying, sharing off'; Token = 'off' }) {
        $app = Start-App -token ($state.Token ?? 'on') -paused ([bool] $state.Paused)
        Start-Sleep -Seconds 10
        Measure-App $state.What $app $Seconds
        Stop-App
    }

    # 400 MB of old game logs, as much as someone who never clears them has.
    $logs = Join-Path $Folder 'LIVE'
    New-Item -ItemType Directory (Join-Path $logs 'logbackups') | Out-Null
    $line = '<2026-12-20T18:02:11.123Z> [Notice] <Some Part Of The Game> A line that has nothing to do with this app' +
        " [Team_Core][Services]`r`n"
    $text = $line * [int] (20MB / $line.Length)
    1..20 | ForEach-Object { [IO.File]::WriteAllText((Join-Path $logs "logbackups\$_.log"), $text) }
    [IO.File]::WriteAllText((Join-Path $logs 'Game.log'), $line)
    $app = Start-App -logs $logs
    Measure-App 'Reading 400 MB of old logs' $app $Seconds
    Measure-App 'After that' $app $Seconds
    Stop-App

    # A game that uses the whole processor. The app steps back then, but its uploads must still go out.
    $busyWork = 1..$Cores | ForEach-Object { Start-Process pwsh '-NoProfile', '-Command', 'while ($true) {}' -PassThru -NoNewWindow }
    Start-Sleep -Seconds 5
    $app = Start-App
    Start-Sleep -Seconds 10
    Measure-App 'Flying, processor full' $app $Seconds
    Stop-App
} finally {
    $busyWork + $server | Where-Object { $_ } | Stop-Process -Force
    Get-Process 'cml-companion' -ErrorAction SilentlyContinue | Stop-Process -Force
}
$results | Format-List
Get-Content $Log | Select-Object -First 1

# Generous limits, because GitHub's machines are slow and shared. They catch a mistake, not a small change.
foreach ($result in $results) {
    if ($result.'Most memory, MB' -gt 60) { throw "$($result.State): too much memory" }
    if ($result.State -notlike 'Reading*' -and $result.'CPU, % of one core' -gt 5) { throw "$($result.State): too much CPU" }
}
$flying = $results | Where-Object State -like 'Flying, everything*'
$full = $results | Where-Object State -like '*processor full'
if ($flying.Uploads -lt 2 -or $full.Uploads -lt 2) { throw 'Uploads are missing' }
