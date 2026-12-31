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
    [void][W]::ShowWindow($hwnd, 9)
    Close-ToTray
}
Step 'tray-reopen' {
    Alive
    if (-not (Open-FromTray)) { Note 'recorded only: UI Automation found no tray icon on this runner' }
}
Stop-App
Step 'session-end' {
    Launch 'session-end'
    Send-SessionEnd 1
    Assert-Ends 'session-end'
}
Stop-App
Step 'session-end-in-tray' {
    Launch 'session-end-tray'
    Close-ToTray
    Send-SessionEnd 1
    Assert-Ends 'session-end-tray'
}
Stop-App
# Another app refuses the shutdown: the app goes on, with its drafts and its tray.
Step 'session-cancelled' {
    Launch 'session-cancelled'
    Send-SessionEnd 0
    Start-Sleep 3
    Alive
    if ((Cleanups 'session-cancelled') -ne 1) { throw "$(Cleanups 'session-cancelled') cleanups after the question, not 1" }
    Focus
    [void]@(Nodes); Start-Sleep 2
    $composer = Find 'Edit' '^Message '
    if (-not $composer) { throw 'no composer' }
    $channel = $composer.Name -replace '^Message #?'
    Click-Node $composer
    foreach ($key in 0x4B, 0x45, 0x50, 0x54) { Keys $key }
    $other = Find 'Button' '^random($|,)'
    if (-not $other) { throw "no sidebar row 'random'" }
    Click-Node $other
    if (-not (Find 'Button' "^$channel, .*draft")) { throw "no draft on '$channel' after the cancelled shutdown" }
    Close-ToTray
    if (-not (Open-FromTray)) { throw 'no tray icon after the cancelled shutdown' }
    Send-SessionEnd 1
    Assert-Ends 'session-cancelled'
}
Stop-App
# Preferences > Advanced turns the tray icon off: closing then ends the app.
Step 'tray-off' {
    Launch 'tray-off'
    Keys 0x11, 0xBC
    [void]@(Nodes); Start-Sleep 2
    $tab = Find '.' '^Advanced$'
    if (-not $tab) { throw 'no Advanced tab in Preferences' }
    Click-Node $tab
    # The switch is the last section of the tab: the wheel, far down.
    $r = Rect
    [void][W]::SetCursorPos([int](($r.Left + $r.Right) / 2), [int](($r.Top + $r.Bottom) / 2))
    foreach ($i in 1..20) { [W]::mouse_event(0x800, 0, 0, [uint32]4294967176, [UIntPtr]::Zero); Start-Sleep -Milliseconds 50 }
    Start-Sleep 1
    $switch = Find '.' '^Show tray icon'
    if (-not $switch) { throw 'no tray icon switch' }
    Click-Node $switch
    Keys 0x1B
    $x, $y = BarPoint 'close'
    Click $x $y
    Assert-Ends 'tray-off'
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
# Show in Explorer, through the app's own function: the file is selected, odd name and all.
# The other ways are controls, to tell the runner's Explorer from the app.
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Sh {
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr ILCreateFromPathW(string path);
    [DllImport("shell32.dll")] public static extern int SHOpenFolderAndSelectItems(IntPtr folder, uint count, IntPtr items, uint flags);
}
'@
function Reveal($how, $folderName, $name) {
    $folder = (New-Item -ItemType Directory -Force (Join-Path $env:RUNNER_TEMP $folderName)).FullName
    $file = Join-Path $folder $name
    Set-Content -LiteralPath $file 'x'
    if ($how -eq 'app') {
        $env:RUSTY_SLACK_REVEAL = $file
        cargo test --locked -p slack-core --lib -- --ignored --exact media::open::tests::reveal_for_the_desktop_check *>> "$Out/reveal.log"
        if ($LASTEXITCODE) { throw "the app's function failed, see reveal.log" }
    } elseif ($how -eq 'unquoted') {
        Start-Process explorer.exe "/select,$file"
    } else {
        Note "SHOpenFolderAndSelectItems: $([Sh]::SHOpenFolderAndSelectItems([Sh]::ILCreateFromPathW($file), 0, [IntPtr]::Zero, 0))"
    }
    $shell = New-Object -ComObject Shell.Application
    $script:window = $null
    $script:picked = @()
    $script:seen = ''
    $found = WaitFor 15 {
        foreach ($w in @($shell.Windows())) {
            try {
                if ($w.Document.Folder.Self.Path -ne $folder) { continue }
                $script:window = $w
                $selected = $w.Document.SelectedItems()
                $script:picked = @(for ($i = 0; $i -lt $selected.Count; $i++) { $selected.Item($i).Path })
                $script:seen = "count $($selected.Count), focused '$($w.Document.FocusedItem.Path)'"
            } catch { $script:seen = "$($_.Exception.Message)" } # A window still loading, or one that is no folder.
        }
        $script:picked -ccontains $file
    }
    Note "$how '$name': window $($null -ne $script:window), $($script:seen), selected: $($script:picked -join ' | ')"
    try { Shot "reveal-$how-$($folderName.Substring(0, 5))" } catch { }
    if ($script:window) {
        # The reading itself: what the folder view selects when asked is read back.
        try {
            $view = $script:window.Document
            $view.SelectItem($view.Folder.ParseName($name), 29)
            Start-Sleep 1
            Note "  after SelectItem: count $($view.SelectedItems().Count)"
        } catch { Note "  SelectItem: $($_.Exception.Message)" }
        $script:window.Quit()
    }
    Start-Sleep 2
    $found
}
Step 'reveal-in-explorer' {
    $odd = 'Ünï code, a  b & (1) 日本.txt'
    $results = foreach ($how in 'app', 'unquoted', 'shell') {
        "$how plain $(Reveal $how "plain-$how" 'plain.txt')"
        "$how odd $(Reveal $how "shown files, (1) & more $how" $odd)"
    }
    if ($results -notcontains 'app odd True') { throw "the file is not selected ($($results -join ', '))" }
}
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
