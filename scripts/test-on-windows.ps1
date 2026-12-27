# Tries the finished app on a real Windows: setup, tray icon, both windows, the menu, the Edge screen, a session, a bad
# update, removal.
# GitHub runs it after each build. It installs and removes the app for the current user, so don't run it on a PC where
# you use the app.
#
# A small stand-in for CML.tools runs on this PC, so nothing goes to the real site.
param(
    [string] $Dist = 'dist',
    [string] $Screenshots = 'screenshots',
    [switch] $StandIn
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false

$Port = 38123
$Site = "http://127.0.0.1:$Port"
$Settings = Join-Path $env:APPDATA 'CML Companion'
$ConfigFile = Join-Path $Settings 'config.json'
$InstallFolder = Join-Path $env:LOCALAPPDATA 'Programs\CML Companion'
$App = Join-Path $InstallFolder 'cml-companion.exe'
$RunList = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$UninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\CMLCompanion'
$RequestLog = Join-Path ([IO.Path]::GetTempPath()) 'cml-test-requests.txt'
$Passphrase = 'only-a-test-passphrase'
$FakeUpdate = 'not an app'

# ---- The stand-in site. This script starts itself a second time with -StandIn to run it. ----

function Start-StandIn {
    $listener = [System.Net.HttpListener]::new()
    $listener.Prefixes.Add("$Site/")
    $listener.Start()
    $polls = 0
    while ($true) {
        $context = $listener.GetContext()
        $path = $context.Request.Url.AbsolutePath
        $body = [IO.StreamReader]::new($context.Request.InputStream).ReadToEnd()
        @{ path = $path; auth = $context.Request.Headers['Authorization']; body = $body } |
            ConvertTo-Json -Compress | Add-Content $RequestLog
        $answer = switch ($path) {
            '/api/companion/pair/start' { @{ code = 'ABCD2345'; poll_secret = 's'; pair_url = "$Site/pair" } }
            '/api/companion/pair/poll' {
                $polls++
                if ($polls -lt 2) { @{ status = 'pending' } }
                else { @{ status = 'paired'; token = 'test-token'; handle = 'Tester'; sc_handle = 'Tester' } }
            }
            '/api/companion/config' {
                @{ uploads_enabled = $true; sharing = $true; share_mode = 'always'; upload_interval_s = 5 }
            }
            '/api/companion/side' { @{ ok = $true; key = 'cmls_test' } }
            '/api/side' { @{ ok = $true; people = 3 } }
            '/api/companion/ingest' { @{ stored = 1; snapshot = $true } }
            # An update whose signature is not CML's.
            '/api/companion/latest' {
                $file = [Text.Encoding]::ASCII.GetBytes($FakeUpdate)
                $sha = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($file))
                @{ version = '99.0.0'; size = $file.Length; sha256 = $sha; signature = '00' * 64; notes = '' }
            }
            '/api/companion/download' { $FakeUpdate }
            default { @{} }
        }
        if ($answer -isnot [string]) { $answer = $answer | ConvertTo-Json -Compress }
        $bytes = [Text.Encoding]::UTF8.GetBytes($answer)
        $context.Response.OutputStream.Write($bytes, 0, $bytes.Length)
        $context.Response.Close()
    }
}

if ($StandIn) { Start-StandIn; return }

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Native -Name Win -MemberDefinition @'
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr window, int id);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessageW(IntPtr w, uint m, IntPtr a, System.Text.StringBuilder b);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessageW(IntPtr w, uint m, IntPtr a, string b);
    [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr w, uint m, IntPtr a, IntPtr b);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr w, uint m, IntPtr a, IntPtr b);
    [DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr menu);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetMenuStringW(IntPtr menu, uint i, System.Text.StringBuilder s, int max, uint flags);
'@

function Assert($condition, [string] $what) {
    if (-not $condition) { throw "FAILED: $what" }
    Write-Host "ok  $what"
}

function Wait-For([scriptblock] $condition, [string] $what, [int] $seconds = 20) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
        $result = & $condition
        if ($result) { Write-Host "ok  $what"; return $result }
        Start-Sleep -Milliseconds 200
    }
    Show-WindowText
    Save-Screenshot 'failure'
    throw "FAILED: $what (waited $seconds seconds)"
}

function Save-Screenshot([string] $name) {
    New-Item -ItemType Directory -Force $Screenshots | Out-Null
    $area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $picture = [System.Drawing.Bitmap]::new($area.Width, $area.Height)
    $graphics = [System.Drawing.Graphics]::FromImage($picture)
    $graphics.CopyFromScreen(0, 0, 0, 0, $picture.Size)
    $picture.Save((Join-Path (Resolve-Path $Screenshots) "$name.png"))
}

function Find-Window([string] $class) {
    $window = [Native.Win]::FindWindowW($class, [NullString]::Value)
    if ($window -ne [IntPtr]::Zero) { $window }
}

function Get-ControlText([IntPtr] $window, [int] $id) {
    $text = [System.Text.StringBuilder]::new(1024)
    # WM_GETTEXT
    [void] [Native.Win]::SendMessageW([Native.Win]::GetDlgItem($window, $id), 0x000D, [IntPtr] 1024, $text)
    $text.ToString()
}

# For the log of a failed run.
function Show-WindowText {
    $window = Find-Window 'CMLCompanionPanel'
    if ($window) { 100..105 | ForEach-Object { Write-Host "    control ${_}: $(Get-ControlText $window $_)" } }
    Get-AppProcess | ForEach-Object { Write-Host "    process: $($_.Id), exited: $($_.HasExited)" }
    Get-Requests | Select-Object -Last 5 | ForEach-Object { Write-Host "    request: $($_.path)" }
}

function Push-Button([IntPtr] $window, [int] $id) {
    # The window can be there a moment before its buttons are.
    $button = Wait-For {
        $control = [Native.Win]::GetDlgItem($window, $id)
        if ($control -ne [IntPtr]::Zero) { $control }
    } "the window has button $id"
    # BM_CLICK
    [void] [Native.Win]::PostMessageW($button, 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero)
}

# Opens the tray menu, gives its lines, and chooses the one that starts with $choose.
function Use-Menu([string] $choose) {
    $main = Find-Window 'CMLCompanionTrayWindow'
    # The app's own "the tray icon was clicked" message, with a right click.
    [void] [Native.Win]::PostMessageW($main, 0x8001, [IntPtr]::Zero, [IntPtr] 0x0205)
    $popup = Wait-For { Find-Window '#32768' } 'the tray menu opens'
    # MN_GETHMENU
    $menu = [Native.Win]::SendMessageW($popup, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero)
    $lines = foreach ($i in 0..([Native.Win]::GetMenuItemCount($menu) - 1)) {
        $text = [System.Text.StringBuilder]::new(256)
        # MF_BYPOSITION
        [void] [Native.Win]::GetMenuStringW($menu, $i, $text, 256, 0x400)
        $text.ToString()
    }
    Save-Screenshot ("menu-" + ($choose -replace '\W+', '-').ToLower())
    $key = { param($code) [void] [Native.Win]::PostMessageW($popup, 0x0100, [IntPtr] $code, [IntPtr]::Zero); Start-Sleep -Milliseconds 100 }
    if ($choose) {
        $target = 0..($lines.Count - 1) | Where-Object { $lines[$_] -like "$choose*" } | Select-Object -First 1
        Assert ($null -ne $target) "the menu has '$choose'"
        # MN_SELECTITEM, then Enter.
        [void] [Native.Win]::SendMessageW($popup, 0x01E5, [IntPtr] $target, [IntPtr]::Zero)
        & $key 0x0D
    } else {
        & $key 0x1B
    }
    $lines
}

function Get-Config { Get-Content -Raw $ConfigFile | ConvertFrom-Json }
function Get-Requests { if (Test-Path $RequestLog) { @(Get-Content $RequestLog | ConvertFrom-Json) } else { @() } }
function Get-AppProcess { Get-Process 'cml-companion' -ErrorAction SilentlyContinue }

# Runs a command and gives its exit code and output.
function Invoke-App([string[]] $arguments) {
    $out = New-TemporaryFile
    $err = New-TemporaryFile
    $p = Start-Process $App $arguments -Wait -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
    [pscustomobject] @{ Code = $p.ExitCode; Text = "$(Get-Content -Raw $out)$(Get-Content -Raw $err)" }
}

Remove-Item $RequestLog -ErrorAction SilentlyContinue
$server = Start-Process pwsh '-NoProfile', '-File', "`"$PSCommandPath`"", '-StandIn' -PassThru -NoNewWindow
try {
    [void] (Wait-For { Invoke-RestMethod "$Site/hello" -SkipHttpErrorCheck -ErrorAction SilentlyContinue; Test-Path $RequestLog } 'the stand-in site runs')
    New-Item -ItemType Directory -Force $Settings | Out-Null
    @{ site = $Site; token = $null; sc_handle = $null } | ConvertTo-Json | Set-Content $ConfigFile

    Write-Host "`nSetup"
    $setup = (Resolve-Path (Join-Path $Dist 'CML-Companion-Setup-*.exe')).Path
    $p = Start-Process $setup '/S' -Wait -PassThru
    Assert ($p.ExitCode -eq 0) 'the setup file runs without questions'
    Assert (Test-Path $App) 'the app is installed for this user only'
    $same = (Get-FileHash $App).Hash -eq (Get-FileHash (Join-Path $Dist 'cml-companion.exe')).Hash
    Assert $same 'the installed app is the one that was built'
    foreach ($file in 'LICENSE.txt', 'THIRD-PARTY-NOTICES.txt', 'STAR-CITIZEN-DEVELOPER-TERMS.txt') {
        Assert (Test-Path (Join-Path $InstallFolder $file)) "$file is installed"
    }
    Assert (Test-Path $UninstallKey) 'Windows lists it under installed apps'
    $version = (Get-Item $App).VersionInfo
    Assert ($version.ProductName -eq 'CML Companion') "the file says it is CML Companion $($version.ProductVersion)"

    Write-Host "`nCommands"
    $result = Invoke-App 'help'
    Assert ($result.Code -eq 0 -and $result.Text -match 'cml-companion pair') 'help'
    $result = Invoke-App 'status'
    Assert ($result.Code -eq 0 -and $result.Text -match 'Paired:\s+no') 'status, not paired'
    $result = Invoke-App 'nonsense'
    Assert ($result.Code -ne 0 -and $result.Text -match 'Unknown command') 'an unknown command is an error'
    $result = Invoke-App 'run', '--game', '192.0.2.1:2942'
    Assert ($result.Code -ne 0) 'run refuses before pairing'

    Write-Host "`nPairing"
    Start-Process $App
    $window = Wait-For { Find-Window 'CMLCompanionPanel' } 'the pairing window opens'
    [void] (Wait-For { (Get-ControlText $window 101) -eq 'ABCD  2345' } 'it shows the code')
    Save-Screenshot 'pairing'
    [void] (Wait-For { (Get-ControlText $window 101) -eq 'Paired' } 'it says that this PC is paired')
    Assert ((Get-Config).token -eq 'test-token') 'the token is saved'
    $start = Get-Requests | Where-Object path -eq '/api/companion/pair/start' | Select-Object -First 1
    $sent = ($start.body | ConvertFrom-Json).PSObject.Properties.Name | Sort-Object
    Assert (($sent -join ' ') -eq 'app_version device_name') 'pairing sends only the PC name and the app version'

    Write-Host "`nPassphrase"
    Push-Button $window 1
    $window = Wait-For {
        $w = Find-Window 'CMLCompanionPanel'
        if ($w -and [Native.Win]::GetDlgItem($w, 103) -ne [IntPtr]::Zero) { $w }
    } 'the passphrase window opens'
    Push-Button $window 1
    [void] (Wait-For { (Get-ControlText $window 102) -match 'Paste the passphrase' } 'an empty passphrase is refused')
    # WM_SETTEXT
    [void] [Native.Win]::SendMessageW([Native.Win]::GetDlgItem($window, 103), 0x000C, [IntPtr]::Zero, $Passphrase)
    Save-Screenshot 'passphrase'
    Push-Button $window 1
    $secret = Join-Path $Settings 'passphrase.bin'
    [void] (Wait-For { Test-Path $secret } 'the passphrase is saved')
    $bytes = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($secret))
    Assert (-not $bytes.Contains('test-passphrase')) 'it is saved encrypted'
    [void] (Wait-For { Get-Requests | Where-Object path -eq '/api/companion/config' } 'the session reads the settings')

    Write-Host "`nTray"
    $lines = Use-Menu 'Pause sharing'
    Assert ($lines -contains 'Waiting for game') 'the menu shows the status'
    [void] (Wait-For { (Get-Config).paused } 'Pause sharing is remembered')
    [void] (Use-Menu 'Start with Windows')
    [void] (Wait-For { (Get-ItemProperty $RunList).'CML Companion' -eq "`"$App`"" } 'Start with Windows is on')
    [void] (Use-Menu 'Start with Windows')
    [void] (Wait-For { -not (Get-ItemProperty $RunList).'CML Companion' } 'Start with Windows is off again')
    Start-Process $App -Wait
    [void] (Wait-For { @(Get-AppProcess).Count -eq 1 } 'a second start leaves one copy running' 5)

    Write-Host "`nEdge screen"
    $listens = { Get-NetTCPConnection -LocalPort 29470 -State Listen -ErrorAction SilentlyContinue }
    Assert (-not (& $listens)) 'nothing listens for it before it is turned on'
    [void] (Use-Menu 'Edge screen on this PC')
    $question = Wait-For {
        $w = [Native.Win]::FindWindowW('#32770', 'CML Companion')
        if ($w -ne [IntPtr]::Zero) { $w }
    } 'it asks first'
    Save-Screenshot 'edge-screen'
    Assert (-not (Get-Config).edge_page -and -not (& $listens)) 'it is off until then'
    # WM_COMMAND with Yes
    [void] [Native.Win]::PostMessageW($question, 0x0111, [IntPtr] 6, [IntPtr]::Zero)
    [void] (Wait-For { (Get-Config).edge_page } 'it is remembered')
    $code = Wait-For { $text = Get-Clipboard -Raw; if ($text -like '<iframe *') { $text } } 'the code for iCUE is copied'
    [void] (Use-Menu 'Copy link for a browser')
    $link = Wait-For { $text = Get-Clipboard -Raw; if ($text -like 'http://127.0.0.1:*') { $text } } 'the link can be copied'
    Assert ($code.Contains("src=`"$link`"")) 'both open the same page'
    [void] (Use-Menu 'Copy code for iCUE')
    [void] (Wait-For { (Get-Clipboard -Raw) -eq $code } 'the code can be copied again')
    Assert ($link -match '^http://127\.0\.0\.1:29470/#[0-9a-f]{64}$') 'the link has a long key'
    $edge, $key = $link -split '#'
    $page = Wait-For { Invoke-WebRequest $edge -ErrorAction SilentlyContinue } 'the page opens'
    Assert ($page.Content -match 'app.js') 'it is the page of the app'
    $answer = Invoke-RestMethod "${edge}org" -Headers @{ 'x-cml-key' = $key }
    Assert ($answer.people -eq 3) 'it shows what the site says'
    $asked = @(Get-Requests | Where-Object path -eq '/api/side')[-1]
    Assert ($asked.auth -eq 'Side cmls_test') 'with a key that can only look'
    $answer = Invoke-WebRequest "${edge}press" -Method Post -Body '{"action":"v_lights"}' -SkipHttpErrorCheck
    Assert ($answer.StatusCode -eq 401) 'nothing can be pressed without the key'
    $answer = Invoke-RestMethod "${edge}press" -Method Post -Body '{"action":"v_lights"}' -Headers @{ 'x-cml-key' = $key }
    Assert ($answer.status -eq 'not_connected') 'without a game nothing is pressed'
    Assert ((@(& $listens).LocalAddress -join ' ') -eq '127.0.0.1') 'only this PC can reach it'
    [void] (Use-Menu 'Edge screen on this PC')
    [void] (Wait-For { -not (Get-Config).edge_page } 'it can be turned off')
    [void] (Wait-For { -not (& $listens) } 'the page is gone')

    Write-Host "`nA fake update"
    [void] (Wait-For { Get-Requests | Where-Object path -eq '/api/companion/download' } 'the app downloads it' 40)
    Start-Sleep -Seconds 2
    Assert ((Get-FileHash $App).Hash -eq (Get-FileHash (Join-Path $Dist 'cml-companion.exe')).Hash) 'it is not used'
    Assert (-not (Test-Path "$App.new")) 'it is not kept'
    Save-Screenshot 'fake-update'

    Write-Host "`nRestart"
    $result = Invoke-App 'quit'
    Assert ($result.Code -eq 0) 'quit says that it worked'
    [void] (Wait-For { -not (Get-AppProcess) } 'the running copy is gone' 5)
    # As version 0.7.0 leaves it.
    Get-Config | Add-Member edge_screen $true -PassThru | ConvertTo-Json | Set-Content $ConfigFile
    Start-Process $App
    $lines = Wait-For { if (Find-Window 'CMLCompanionTrayWindow') { Use-Menu '' } } 'the app starts again'
    Assert ($lines -contains 'Waiting for game') 'it uses the saved passphrase'
    Assert ($lines -contains 'Sharing paused on this PC') 'it is still paused'
    [void] (Wait-For { -not (Get-Config).PSObject.Properties['edge_screen'] } 'the Edge screen of 0.7.0 is forgotten')
    Assert (-not (Get-Config).edge_page -and -not (& $listens)) 'so it is off after an update'
    Assert ((Get-Config).edge_key -eq $key) 'and its link stays the same'
    [void] (Invoke-App 'quit')

    $result = Invoke-App 'run', '--mock', 'Tester'
    Assert ($result.Code -ne 0 -and $result.Text -match 'paused') 'the run command respects the pause too'
    $result = Invoke-App 'status'
    Assert ($result.Text -match 'Paused:\s+yes') 'status shows the pause'
    Start-Process $App
    [void] (Wait-For { Find-Window 'CMLCompanionTrayWindow' } 'the app starts once more')
    [void] (Use-Menu 'Resume sharing')
    [void] (Wait-For { -not (Get-Config).paused } 'Resume sharing is remembered')
    $result = Invoke-App 'run', '--mock', 'Tester'
    Assert ($result.Code -ne 0 -and $result.Text -match 'running already') 'the run command waits for its turn'
    [void] (Invoke-App 'quit')

    Write-Host "`nA test flight"
    $result = Invoke-App 'run', '--mock', 'Tester'
    Assert ($result.Code -eq 0 -and $result.Text -match 'Test flight finished') 'it runs to the end'
    $uploads = @(Get-Requests | Where-Object path -eq '/api/companion/ingest')
    Assert ($uploads.Count -gt 0) "it sent $($uploads.Count) uploads"
    Assert (-not ($uploads | Where-Object auth -ne 'Bearer test-token')) 'each with the token of this PC'
    Assert (-not ("$($uploads.body)" -match 'uec|crime|Orison')) 'without aUEC, CrimeStat or location'

    Write-Host "`nUnpair and remove"
    Start-Process $App
    [void] (Wait-For { Find-Window 'CMLCompanionTrayWindow' } 'the app runs')
    $result = Invoke-App 'unpair'
    [void] (Wait-For { -not (Get-AppProcess) } 'unpair closes the running copy, which has the token in memory' 5)
    Assert ($result.Code -eq 0 -and -not (Get-Config).token -and -not (Get-Config).edge_key -and -not (Test-Path $secret)) 'unpair deletes the secrets'
    # The uninstaller copies itself and returns at once, unless it is told where it is.
    Start-Process (Join-Path $InstallFolder 'Uninstall.exe') "/S _?=$InstallFolder" -Wait
    Assert (-not (Test-Path $App) -and -not (Test-Path $UninstallKey)) 'the app is removed'
    Assert (Test-Path $ConfigFile) 'a silent removal keeps the settings'
    Write-Host "`nAll good."
} finally {
    Get-AppProcess | Stop-Process -Force
    $server | Stop-Process -Force
}
