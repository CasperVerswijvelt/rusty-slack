# The steps, run by windows.ps1 in this order.
(New-Object -ComObject Shell.Application).MinimizeAll() # The runner's consoles.
$screen = [System.Windows.Forms.SystemInformation]::VirtualScreen

Step 'launch' {
    Note "screen $($screen.Width)x$($screen.Height), system dpi $([W]::GetDpiForSystem())"
    Launch 'small-screen'
    Record-Rects
}
# On the runner's own small screen.
Step 'start-fits-screen' { Alive; Assert-Fits }
# Half of this screen, a quarter, then the right half are below the minimum: the window grows back and stays.
Step 'snap-small-left' { Alive; Assert-SnapGrows 0x25 'Win+Left' }
Step 'snap-small-up' { Alive; Assert-SnapGrows 0x26 'Win+Up' }
Step 'snap-small-right' { Alive; Assert-SnapGrows 0x27 'Win+Right' }
# The rest on a usual desktop size.
Stop-App
Set-Resolution 1920 1080
$screen = [System.Windows.Forms.SystemInformation]::VirtualScreen
Step 'launch-1920' {
    Note "screen $($screen.Width)x$($screen.Height)"
    Launch 'main'
    Record-Rects
}
Step 'one-title-bar' {
    Alive
    $band = (ClientRect).Top - (Rect).Top
    if ($band -gt 12) { throw "a ${band}px system title bar above the app's own bar" }
}
Step 'hit-test' {
    Alive
    $wrong = @()
    # HTCLIENT 1, HTCAPTION 2, HTMAXBUTTON 9, HTCLOSE 20.
    foreach ($case in @(@('drag', 2), @('search', 1), @('maximise', 9), @('close', 20))) {
        $x, $y = BarPoint $case[0]
        $result = [IntPtr]::Zero
        $at = [IntPtr](($y -shl 16) -bor ($x -band 0xffff))
        [void][W]::SendMessageTimeout($hwnd, 0x84, [IntPtr]::Zero, $at, 2, 5000, [ref]$result)
        Note "WM_NCHITTEST $($case[0]) at $x,${y}: $result (expected $($case[1]))"
        if ($result -ne $case[1]) { $wrong += "$($case[0]) is $result" }
    }
    if ($wrong) { throw ($wrong -join ', ') }
}
Step 'drag-bar' {
    Alive; Focus
    $before = Rect
    $x, $y = BarPoint 'drag'
    Drag $x $y 60 40
    $after = Rect
    Note "dragged by 60,40: $(Show-Rect $before) -> $(Show-Rect $after)"
    if ($after.Left -eq $before.Left -or $after.Top -eq $before.Top) { throw 'the window did not move' }
}
Step 'edge-resize' {
    Alive; Focus
    $before = Rect
    Drag ($before.Right - 4) ([int](($before.Top + $before.Bottom) / 2)) -100 0
    $after = Rect
    Note "right edge dragged by -100: $(Show-Rect $before) -> $(Show-Rect $after)"
    if ($after.Right -ge $before.Right) { throw 'the width did not change' }
}
Step 'menu-alt-space' {
    Alive; Focus
    Keys 0x12, 0x20
    if (-not (MenuShown)) { throw 'no system menu on Alt+Space' }
}
Keys 0x1B
Step 'menu-right-click' {
    Alive; Focus
    $x, $y = BarPoint 'drag'
    Click $x $y -Right
    Start-Sleep 2
    if (-not (MenuShown)) { throw 'no system menu on a right click on the bar' }
}
Keys 0x1B
Step 'tree' {
    Alive
    [void]@(Nodes) # The first query switches the app's accessibility on.
    Start-Sleep 2
    $nodes = @(Nodes)
    $controls = 'Button|CheckBox|ComboBox|Edit|Hyperlink|ListItem|MenuItem|RadioButton|TabItem|Slider'
    $lines = foreach ($node in $nodes) {
        $bare = if ($node.Type -match $controls -and -not $node.Name) { ' UNNAMED' } else { '' }
        $off = if ($node.Offscreen) { ' offscreen' } else { '' }
        "$('  ' * $node.Depth)$($node.Type) '$($node.Name)' $($node.Box)$off$bare"
    }
    $lines | Set-Content "$Out/a11y.txt"
    Note "tree: $($nodes.Count) nodes, $(@($lines -match 'UNNAMED').Count) unnamed controls"
    if ($nodes.Count -lt 10) { throw 'the tree is nearly empty' }
}
Step 'context-menu' {
    Alive; Focus
    $message = Find 'Group' ', [0-9]+:[0-9]+, '
    if (-not $message) { throw 'no message found' }
    Click-Node $message -Right
    if (-not (Find 'MenuItem' '.')) { throw 'no menu item in the tree' }
}
Step 'conversation-window' {
    Alive; Keys 0x1B
    $row = Find '.' '^#? ?random($|,)'
    if (-not $row) { throw "no sidebar row 'random'" }
    Click-Node $row -Ctrl
    if (-not (WaitFor 15 { @(AppWindows).Count -eq 2 })) { throw 'no second window' }
    Start-Sleep 3
}
foreach ($other in @(AppWindows)) { if ($other -ne $hwnd) { [void][W]::PostMessage($other, 0x10, 0, 0) } }
Start-Sleep 2
Step 'preferences' {
    Alive; Focus; Keys 0x11, 0xBC
    if (-not (Find '.' 'Preferences')) { throw 'no Preferences in the accessibility tree' }
}
Step 'zoom-in' { Alive; Keys 0x1B; Picture-Changes { Keys 0x11, 0xBB; Keys 0x11, 0xBB }; Record-Rects }
Step 'zoom-out' { Alive; Picture-Changes { Keys 0x11, 0xBD }; Record-Rects }
Step 'below-minimum' {
    Alive; Keys 0x11, 0x30
    $min = [W]::MinSize($hwnd)
    [void][W]::MoveWindow($hwnd, 40, 40, 300, 300, $true)
    Start-Sleep 2
    $r = Rect
    Note "minimum $($min.X)x$($min.Y), asked 300x300, got $(Show-Rect $r)"
    if (($r.Right - $r.Left) -lt $min.X -or ($r.Bottom - $r.Top) -lt $min.Y) {
        throw "stayed $(Show-Rect $r), below the minimum $($min.X)x$($min.Y)"
    }
}
Step 'snap-left' {
    Alive
    [void][W]::MoveWindow($hwnd, 60, 40, 900, 650, $true); Focus
    Keys 0x5B, 0x25
    Start-Sleep 2
    $r = Rect
    Note "after Win+Left: $(Show-Rect $r)"
    Keys 0x1B # Closes snap assist.
    if ($r.Left -gt 10 -or ($r.Right - $r.Left) -gt $screen.Width / 2 + 40) { throw "not on the left half: $(Show-Rect $r)" }
}
Step 'snap-up' {
    Alive; Focus
    $before = Show-Rect (Rect)
    Keys 0x5B, 0x26
    Start-Sleep 2
    Note "after Win+Up: $(Show-Rect (Rect)), maximised $([W]::IsZoomed($hwnd))"
    if ((Show-Rect (Rect)) -eq $before) { throw 'Win+Up changed nothing' }
}
Step 'maximise-double-click' {
    Alive
    [void][W]::ShowWindow($hwnd, 9)
    [void][W]::MoveWindow($hwnd, 60, 40, 900, 650, $true); Focus
    $c = ClientRect; $w = Rect
    # Between the history buttons and the search field.
    $y = [int]($c.Top + 20 * [W]::GetDpiForWindow($hwnd) / 96)
    $x = $w.Left + 200
    Click $x $y; Click $x $y
    Start-Sleep 2
    Note "double click at $x,${y}: $(Show-Rect (Rect)), maximised $([W]::IsZoomed($hwnd))"
    if (-not [W]::IsZoomed($hwnd)) { throw 'not maximised' }
}
Step 'close-button-to-tray' {
    Alive
    [void][W]::ShowWindow($hwnd, 9); Focus
    $x, $y = BarPoint 'close'
    Click $x $y
    if (-not (WaitFor 10 { @(AppWindows).Count -eq 0 })) { throw 'the window is still there' }
    Start-Sleep 3
    Alive
}
Step 'tray-reopen' {
    Alive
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
    if (-not $icon) { Note 'recorded only: UI Automation found no tray icon on this runner'; return }
    Click-Node $icon
    if (-not (WaitFor 10 { @(AppWindows).Count -eq 1 })) { throw 'a click on the tray icon did not bring the window back' }
    $script:hwnd = @(AppWindows)[0]
    Keys 0x1B # The overflow flyout.
}
Stop-App
Step 'session-end' {
    Launch 'session-end'
    $result = [IntPtr]::Zero
    $tops = @([W]::Windows($proc.Id) | Where-Object { [W]::Class($_) -eq 'RuneSession' -or [W]::IsWindowVisible($_) })
    # Read before the messages: the windows go with them.
    $classes = @{}
    foreach ($top in $tops) { $classes[$top] = [W]::Class($top) }
    foreach ($message in 0x11, 0x16) {
        foreach ($top in $tops) {
            [void][W]::SendMessageTimeout($top, $message, 1, [IntPtr]::Zero, 2, 8000, [ref]$result)
            Note ("message 0x{0:x} to {1}: {2}" -f $message, $classes[$top], $result)
        }
    }
    if (-not (WaitFor 10 { $proc.HasExited })) { throw 'still running 10 s after WM_ENDSESSION' }
    Note "exit $($proc.ExitCode)"
}
Stop-App
Step 'ctrl-q' {
    Launch 'quit'
    Keys 0x11, 0x51
    if (-not (WaitFor 10 { $proc.HasExited })) { throw 'still running after Ctrl+Q' }
    Note "exit $($proc.ExitCode)"
    if ($proc.ExitCode -ne 0) { throw "exit $($proc.ExitCode)" }
}
Stop-App
# Last: it changes the display for good.
Step 'scale-150' {
    $set = [W]::SystemParametersInfo(0x9F, 2, [IntPtr]::Zero, 1)
    Note "SPI_SETLOGICALDPIOVERRIDE +2 steps: $set, error $([System.Runtime.InteropServices.Marshal]::GetLastWin32Error())"
    Start-Sleep 5
    Launch 'scale'
    Record-Rects
    $dpi = [W]::GetDpiForWindow($hwnd)
    if ($dpi -ne 144) { throw "the runner refused: dpi $dpi" }
    Assert-Fits
}
