# Drives a demo window on a real Windows desktop: one ok or FAIL line and one picture per step.
# Exits 1 when any step failed. For a CI runner: it moves the mouse and can change the display.
# Usage: windows.ps1 -App <rusty-slack.exe> -Out <folder>
param([Parameter(Mandatory)][string]$App, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
$App = (Resolve-Path $App).Path
$Out = (New-Item -ItemType Directory -Force $Out).FullName
. "$PSScriptRoot/win32.ps1"
[void][W]::SetProcessDpiAwarenessContext([IntPtr]-4)
Add-Type -AssemblyName System.Drawing, System.Windows.Forms, UIAutomationClient, UIAutomationTypes

$env:RUSTY_SLACK_DEMO = '1'
$env:RUSTY_SLACK_DEMO_LIVE = '0'
$env:RUSTY_SLACK_DEMO_TRAY = '1'
$env:RUSTY_SLACK_NO_UPDATE_CHECK = '1'
$n = 0; $fails = 0; $proc = $null; $hwnd = [IntPtr]::Zero

function Note($text) { $line = "   $text"; Write-Host $line; Add-Content "$Out/results.txt" $line }
function Shot($name) {
    $area = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bitmap = [System.Drawing.Bitmap]::new($area.Width, $area.Height)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $bitmap.Save("$Out/$name.png")
    $graphics.Dispose(); $bitmap.Dispose()
}
# A step fails by throwing; the reason is the message.
function Step($name, [scriptblock]$body) {
    $script:n++
    try { & $body; $result = "ok $name" }
    catch { $result = "FAIL ${name}: $($_.Exception.Message)"; $script:fails++ }
    Write-Host $result; Add-Content "$Out/results.txt" $result
    try { Shot ('{0:d2}-{1}' -f $n, $name) } catch { Note "no picture: $($_.Exception.Message)" }
}
function WaitFor($seconds, [scriptblock]$test) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
        if (& $test) { return $true }
        Start-Sleep -Milliseconds 250
    }
    return $false
}
# The app's visible main and conversation windows; their titles end in the app's name.
function AppWindows {
    [W]::Windows($proc.Id) | Where-Object { [W]::IsWindowVisible($_) -and [W]::Title($_) -match 'Rusty Slack$' }
}
function Set-Resolution($width, $height) {
    $mode = [W+DEVMODE]::new()
    $mode.Size = [System.Runtime.InteropServices.Marshal]::SizeOf($mode)
    [void][W]::EnumDisplaySettings($null, -1, [ref]$mode)
    $mode.PelsWidth = $width; $mode.PelsHeight = $height; $mode.Fields = 0x180000
    Note "ChangeDisplaySettings ${width}x${height}: $([W]::ChangeDisplaySettings([ref]$mode, 0)) (0 is done)"
    Start-Sleep 3
}
function Launch($label) {
    # No console of its own (a released app has none).
    $script:proc = Start-Process $App -NoNewWindow -PassThru -RedirectStandardOutput "$Out/app-$label.out.log" `
        -RedirectStandardError "$Out/app-$label.err.log"
    $null = $proc.Handle # Without it the exit code is lost.
    if (-not (WaitFor 60 { $proc.HasExited -or @(AppWindows).Count -gt 0 })) { throw 'no window in 60 s' }
    if ($proc.HasExited) { throw "the process ended, exit $($proc.ExitCode)" }
    $script:hwnd = @(AppWindows)[0]
    Start-Sleep 5
    Focus
}
function Stop-App { if ($proc -and -not $proc.HasExited) { $proc.Kill(); $proc.WaitForExit(5000) | Out-Null } }
function Alive { if (-not $proc -or $proc.HasExited) { throw 'the process is gone' } }
function Focus { [void][W]::SetForegroundWindow($hwnd); Start-Sleep -Milliseconds 500 }
function Rect { $r = [W+RECT]::new(); [void][W]::GetWindowRect($hwnd, [ref]$r); $r }
function ClientRect {
    $r = [W+RECT]::new(); [void][W]::GetClientRect($hwnd, [ref]$r)
    $p = [W+POINT]::new(); [void][W]::ClientToScreen($hwnd, [ref]$p)
    [W+RECT]@{ Left = $p.X; Top = $p.Y; Right = $p.X + $r.Right; Bottom = $p.Y + $r.Bottom }
}
function Assert-Fits {
    $area = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    $r = Rect
    Note "work area $($area.Width)x$($area.Height), window $(Show-Rect $r)"
    # The content, not the frame: its invisible resize borders may hang over the edges.
    $c = ClientRect
    Note "content right $($c.Right) of $($area.Right), bottom $($c.Bottom) of $($area.Bottom)"
    if ($c.Left -lt $area.Left -or $c.Right -gt $area.Right -or $c.Bottom -gt $area.Bottom) {
        throw "the content $(Show-Rect $c) does not end within the work area $($area.Width)x$($area.Height)"
    }
}
# Snaps with Win and an arrow, then waits for a window that has its minimum size again, is on
# the screen and no longer changes.
function Assert-SnapGrows([byte]$arrow, $label) {
    Focus
    $min = [W]::MinSize($hwnd)
    Note "before ${label}: $(Show-Rect (Rect)), minimum $($min.X)x$($min.Y)"
    Keys 0x5B, $arrow
    Start-Sleep 2
    $r = Show-Rect (Rect)
    Start-Sleep 2
    Note "after ${label}: $r, 2 s later $(Show-Rect (Rect)), maximised $([W]::IsZoomed($hwnd))"
    Keys 0x1B # Closes snap assist.
    if ((Show-Rect (Rect)) -ne $r) { throw "still changing: $r then $(Show-Rect (Rect))" }
    if ([W]::IsZoomed($hwnd)) { return }
    $now = Rect
    if ($now.Right - $now.Left -lt $min.X -or $now.Bottom - $now.Top -lt $min.Y) {
        throw "stayed $(Show-Rect $now), below the minimum $($min.X)x$($min.Y)"
    }
    if ($now.Left -lt -16 -or $now.Top -lt -16) { throw "off the screen: $(Show-Rect $now)" }
    Assert-Fits
}
function Show-Rect($r) { "$($r.Right - $r.Left)x$($r.Bottom - $r.Top) at $($r.Left),$($r.Top)" }
function Record-Rects {
    $style = [W]::GetWindowLongPtr($hwnd, -16).ToInt64()
    Note ("window {0}, client {1}, style 0x{2:x8}, dpi {3}" -f (Show-Rect (Rect)),
        (Show-Rect (ClientRect)), $style, [W]::GetDpiForWindow($hwnd))
}
function Keys([byte[]]$codes) {
    foreach ($c in $codes) { [W]::keybd_event($c, 0, 0, [UIntPtr]::Zero) }
    [array]::Reverse($codes)
    foreach ($c in $codes) { [W]::keybd_event($c, 0, 2, [UIntPtr]::Zero) }
    Start-Sleep 1
}
function Click($x, $y, [switch]$Right, [switch]$Ctrl) {
    [void][W]::SetCursorPos($x, $y)
    Start-Sleep -Milliseconds 300
    $down, $up = if ($Right) { 8, 16 } else { 2, 4 }
    if ($Ctrl) { [W]::keybd_event(0x11, 0, 0, [UIntPtr]::Zero) }
    [W]::mouse_event($down, 0, 0, 0, [UIntPtr]::Zero)
    [W]::mouse_event($up, 0, 0, 0, [UIntPtr]::Zero)
    if ($Ctrl) { Start-Sleep -Milliseconds 100; [W]::keybd_event(0x11, 0, 2, [UIntPtr]::Zero) }
}

# A point of the app's title bar, 40 units high: 'drag' right of the search field, 'search' on it,
# 'maximise' and 'close' on Rune's buttons, 46 units wide at the right end.
function BarPoint($what) {
    $c = ClientRect; $s = [W]::GetDpiForWindow($hwnd) / 96
    $x = switch ($what) {
        'drag' { $c.Left + ($c.Right - $c.Left) * 0.8 }
        'search' { $c.Left + ($c.Right - $c.Left) / 2 }
        'maximise' { $c.Right - 69 * $s }
        'close' { $c.Right - 23 * $s }
    }
    @([int]$x, [int]($c.Top + 20 * $s))
}
# Typed: an argument such as -100 arrives as text otherwise.
function Drag([int]$x, [int]$y, [int]$dx, [int]$dy) {
    [void][W]::SetCursorPos($x, $y)
    Start-Sleep -Milliseconds 500
    [W]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
    # A button left down would leave the window in its size or move loop.
    try {
        foreach ($i in 1..5) {
            [void][W]::SetCursorPos($x + $dx * $i / 5, $y + $dy * $i / 5)
            [W]::mouse_event(1, 0, 0, 0, [UIntPtr]::Zero)
            Start-Sleep -Milliseconds 100
        }
    } finally { [W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero) }
    Start-Sleep 2
}
# How often the launch of this label ran the quit cleanup to its end (a debug demo prints it).
function Cleanups($label) {
    @(Select-String -Path "$Out/app-$label.err.log" -Pattern 'rusty-slack: quit cleanup done' -SimpleMatch).Count
}
# WM_QUERYENDSESSION to the app's windows, then WM_ENDSESSION: 1 ends the session, 0 says another
# app refused.
function Send-SessionEnd([int]$ending) {
    $result = [IntPtr]::Zero
    $tops = @([W]::Windows($proc.Id) | Where-Object { [W]::Class($_) -eq 'RuneSession' -or [W]::IsWindowVisible($_) })
    # Read before the messages: the windows go with them.
    $classes = @{}
    foreach ($top in $tops) { $classes[$top] = [W]::Class($top) }
    foreach ($message in 0x11, 0x16) {
        $w = if ($message -eq 0x16) { $ending } else { 0 }
        foreach ($top in $tops) {
            [void][W]::SendMessageTimeout($top, $message, $w, [IntPtr]::Zero, 2, 8000, [ref]$result)
            Note ("message 0x{0:x}({1}) to {2}: {3}" -f $message, $w, $classes[$top], $result)
        }
    }
}
function Assert-Ends($label) {
    if (-not (WaitFor 10 { $proc.HasExited })) { throw 'still running after 10 s' }
    Note "exit $($proc.ExitCode)"
    if ($proc.ExitCode -ne 0) { throw "exit $($proc.ExitCode)" }
    if ((Cleanups $label) -lt 1) { throw 'no quit cleanup ran' }
}
function Close-ToTray {
    Focus
    $x, $y = BarPoint 'close'
    Click $x $y
    if (-not (WaitFor 10 { @(AppWindows).Count -eq 0 })) { throw 'the window is still there' }
    Start-Sleep 3
    Alive
}
# Clicks the tray icon and waits for the window. False when UI Automation finds no icon.
function Open-FromTray {
    $desktop = [W]::Windows((Get-Process explorer)[0].Id) | Where-Object { [W]::Class($_) -eq 'Shell_TrayWnd' }
    $icon = if ($desktop) { Find 'Button' 'Rusty Slack' $desktop }
    if ($desktop -and -not $icon) {
        $chevron = Find 'Button' 'Hidden Icons|Chevron' $desktop
        if ($chevron) {
            Click-Node $chevron
            $root = [System.Windows.Automation.AutomationElement]::RootElement
            $icon = Walk $root 0 (Get-Date).AddSeconds(40) | Where-Object { $_.Name -match 'Rusty Slack|^Demo' -and
                $_.Type -eq 'Button' } | Select-Object -First 1
        }
    }
    if (-not $icon) { return $false }
    # What Windows keeps of an icon by program: its first tooltip.
    Get-ChildItem 'HKCU:\Control Panel\NotifyIconSettings' -ErrorAction SilentlyContinue |
        ForEach-Object { Get-ItemProperty $_.PSPath } | Where-Object { $_.ExecutablePath -match 'rusty-slack' } |
        ForEach-Object { Note "NotifyIconSettings InitialTooltip: '$($_.InitialTooltip)'" }
    Click-Node $icon
    if (-not (WaitFor 10 { @(AppWindows).Count -eq 1 })) { throw 'a click on the tray icon did not bring the window back' }
    $script:hwnd = @(AppWindows)[0]
    Keys 0x1B # The overflow flyout.
    return $true
}

# A system menu of the app is on screen.
function MenuShown { @([W]::Windows($proc.Id) | Where-Object { [W]::IsWindowVisible($_) -and [W]::Class($_) -eq '#32768' }).Count -gt 0 }

# UI Automation, depth and time capped.
function Walk($element, $depth, $end) {
    if (-not $element -or $depth -gt 30 -or (Get-Date) -gt $end) { return }
    try { $c = $element.Current } catch { return }
    [pscustomobject]@{ Depth = $depth; Type = $c.ControlType.ProgrammaticName -replace 'ControlType\.'
        Name = $c.Name; Box = $c.BoundingRectangle; Offscreen = $c.IsOffscreen; Element = $element }
    $walker = [System.Windows.Automation.TreeWalker]::ControlViewWalker
    $child = $walker.GetFirstChild($element)
    while ($child) {
        Walk $child ($depth + 1) $end
        $child = $walker.GetNextSibling($child)
    }
}
function Nodes($handle = $hwnd, $seconds = 60) {
    Walk ([System.Windows.Automation.AutomationElement]::FromHandle($handle)) 0 (Get-Date).AddSeconds($seconds)
}
function Find($type, $name, $handle = $hwnd) {
    # The last one: of the messages, the newest.
    Nodes $handle | Where-Object { $_.Type -match $type -and $_.Name -match $name -and -not $_.Offscreen -and
        $_.Box.Width -gt 0 } | Select-Object -Last 1
}
function Click-Node($node, [switch]$Right, [switch]$Ctrl) {
    $x = [int]($node.Box.X + $node.Box.Width / 2); $y = [int]($node.Box.Y + $node.Box.Height / 2)
    Note "click $x $y # $($node.Type) '$($node.Name)'"
    Click $x $y -Right:$Right -Ctrl:$Ctrl
    Start-Sleep 2
}
function Picture-Changes([scriptblock]$act) {
    Shot 'before'; & $act; Shot 'after'
    $same = (Get-FileHash "$Out/before.png").Hash -eq (Get-FileHash "$Out/after.png").Hash
    Remove-Item "$Out/before.png", "$Out/after.png"
    if ($same) { throw 'the picture did not change' }
}

. "$PSScriptRoot/windows-steps.ps1"

Stop-App
exit [int]($fails -gt 0)
