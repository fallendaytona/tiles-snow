# Tries the finished program on the real desktop: its settings file, its menu, the icon next to the clock, and snow on windows.
# Takes less than a minute; leave mouse and keyboard alone meanwhile. Your own settings and autostart entry stay as they are.
#   powershell -ExecutionPolicy Bypass -File scripts\desktop-test.ps1 [-Exe target\release\tiles-snow.exe] [-Parts "snow, numbers"]
param([string]$Exe, [string]$Parts = 'settings, menu, snow, numbers')
$ErrorActionPreference = 'Stop'
if (-not $Exe) { $Exe = "$PSScriptRoot\..\Tiles Snow.exe" }
$Exe = (Resolve-Path $Exe).Path
if (Get-Process 'Tiles Snow', 'tiles-snow', 'Snow Window', 'snow-window' -ErrorAction SilentlyContinue) { throw 'Tiles Snow is running. Quit it first: there can only be one.' }

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -ReferencedAssemblies System.Drawing @'
using System; using System.Drawing; using System.Drawing.Imaging; using System.Runtime.InteropServices;
public static class N {
  [StructLayout(LayoutKind.Sequential)] public struct Box { public int l, t, r, b; }
  [StructLayout(LayoutKind.Sequential)] struct Spot { public int x, y; }
  [StructLayout(LayoutKind.Sequential)] struct IconName { public int size; public IntPtr h; public uint id; public Guid g; }
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct IconData { public int size; public IntPtr h; public uint id, flags, msg; public IntPtr icon; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string tip; }
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string kind, string title);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out int process);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out Box b);
  [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h, ref Spot p);
  public static Box Inside(IntPtr h) { Box b; GetClientRect(h, out b); var o = new Spot(); ClientToScreen(h, ref o); b.l = o.x; b.t = o.y; return b; }
  [DllImport("user32.dll")] public static extern bool GetWindowDisplayAffinity(IntPtr h, out uint a);
  [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Spot p);
  [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint which);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int t, uint flags);
  [DllImport("user32.dll")] public static extern IntPtr SetWindowLongPtr(IntPtr h, int i, IntPtr v);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern uint RegisterWindowMessage(string s);
  [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
  [DllImport("shell32.dll")] static extern int Shell_NotifyIconGetRect(ref IconName n, out Box b);
  [DllImport("shell32.dll", CharSet = CharSet.Unicode)] static extern bool Shell_NotifyIcon(uint what, ref IconData d);
  [DllImport("kernel32.dll")] public static extern bool QueryProcessCycleTime(IntPtr process, out ulong cycles);

  public static IntPtr Find(string kind, int process) {
    IntPtr h = IntPtr.Zero; int p;
    while ((h = FindWindowEx(IntPtr.Zero, h, kind, null)) != IntPtr.Zero) { GetWindowThreadProcessId(h, out p); if (p == process) break; }
    return h;
  }
  public static IntPtr At(int x, int y) { return GetAncestor(WindowFromPoint(new Spot { x = x, y = y }), 2); }
  public static bool HasIcon(IntPtr h) { Box b; var n = new IconName { size = Marshal.SizeOf(typeof(IconName)), h = h, id = 1 }; return Shell_NotifyIconGetRect(ref n, out b) == 0; }
  public static bool DropIcon(IntPtr h) { var d = new IconData { size = Marshal.SizeOf(typeof(IconData)), h = h, id = 1 }; return Shell_NotifyIcon(2, ref d); }

  // The layer with the snow and nothing else, whatever is on the screen behind or in front of it
  static byte[] Look(IntPtr h, int w, int t) {
    using (var b = new Bitmap(w, t, PixelFormat.Format32bppRgb)) {
      using (var g = Graphics.FromImage(b)) { var dc = g.GetHdc(); PrintWindow(h, dc, 2); g.ReleaseHdc(dc); }
      var d = b.LockBits(new Rectangle(0, 0, w, t), ImageLockMode.ReadOnly, b.PixelFormat);
      var p = new byte[w * t * 4]; Marshal.Copy(d.Scan0, p, 0, p.Length); b.UnlockBits(d); return p;
    }
  }
  // How much of a part of the screen is snow, in percent
  public static double Snow(IntPtr h, int x, int y, int w, int t) {
    var p = Look(h, x + w, y + t); int n = 0;
    for (int j = y; j < y + t; j++) for (int i = x; i < x + w; i++) if (p[(j * (x + w) + i) * 4 + 1] > 128) n++;
    return 100.0 * n / (w * t);
  }
  public static bool Moves(IntPtr h, int w, int t) {
    var a = Look(h, w, t); System.Threading.Thread.Sleep(200); var b = Look(h, w, t);
    for (int i = 0; i < a.Length; i++) if (a[i] != b[i]) return true;
    return false;
  }
}
'@
[void][N]::SetProcessDPIAware()

$count = 0; $bad = 0; $p = $null
function Check($what, $ok, $more = '') { $script:count++; if (-not $ok) { $script:bad++ }; '{0,-7}{1}  {2}' -f $(if ($ok) { 'ok' } else { 'FAILED' }), $what, $more }
function Wait-For($s) { [void](Until { $false } $s) }
function Until([scriptblock]$ok, $s = 3) {
    $t = [Diagnostics.Stopwatch]::StartNew()
    while (-not (& $ok)) { if ($t.Elapsed.TotalSeconds -gt $s) { return $false }; [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 15 }
    $true
}

function Menu { [N]::Find('SnowWindowMenu', $p.Id) }
function Overlay { [N]::Find('SnowWindowOverlay', $p.Id) }
function Shown($h) { [N]::IsWindowVisible($h) }
function Snow($x, $y, $w, $t) { [N]::Snow((Overlay), $x, $y, $w, $t) }
function Value($name) { if ((Get-Content $ini -Raw -ErrorAction SilentlyContinue) -match "(?m)^$name = (\S+)") { $Matches[1] } }
function Autostart { (Get-ItemProperty $run).'Tiles Snow' }
function Note { (Get-ItemProperty $allowed -ErrorAction SilentlyContinue).'Tiles Snow' }     # what Task Manager remembers about that entry
function Hears { $p.Refresh(); [bool]($p.Modules | Where-Object ModuleName -eq 'MMDevAPI.dll') }     # has the app loaded what it takes to look for music?
# Processor time the app has used so far, in ms. Counts cycles: Windows' usual clock misses work that takes less than 16 ms.
function Work { $c = [uint64]0; [void][N]::QueryProcessCycleTime($p.Handle, [ref]$c); $c / $perMs }
function Memory { $p.Refresh(); $p.WorkingSet64 / 1MB }

# What Windows would send the menu for a mouse or a key. Positions are in the menu's own 900 x 600 pixels. Works while it is hidden, too.
function Place($x, $y) { $b = [N]::Inside((Menu)); $z = $b.r / 900; [int]($x * $z), [int]($y * $z), $b.l, $b.t }
function Post($m, $w = 0, $l = 0) { [void][N]::PostMessage((Menu), $m, [IntPtr]$w, [IntPtr]$l) }
function Click($x, $y) { $x, $y, $null = Place $x $y; foreach ($m in 0x200, 0x201, 0x202) { Post $m 0 ($y * 65536 + $x) }; Wait-For 0.1 }
function Keys { $args | ForEach-Object { Post 0x100 $_ }; Wait-For 0.1 }
function Part($x, $y) { $x, $y, $l, $t = Place $x $y; [N]::SendMessage((Menu), 0x84, [IntPtr]0, [IntPtr](($t + $y) * 65536 + $l + $x)).ToInt64() }
function Tab($name) { Click 100 (91 + 40 * ('Presets', 'Fall', 'Look', '8-Bit', 'Wind', 'Piles', 'Mouse', 'Screen', 'System').IndexOf($name)) }
$down = 0x28; $right = 0x27; $enter = 0x0D; $escape = 0x1B
# Opens the menu of the icon and picks its n-th entry
function Pick($n) {
    Post 0x8001 0 0x1007B
    if (-not (Until { Shown ([N]::Find('#32768', $p.Id)) })) { return $false }
    $all = @($down) * $n + $enter; Keys @all
    Until { -not (Shown ([N]::Find('#32768', $p.Id))) }
}

function Start-App($arguments = '--quiet', [scriptblock]$meanwhile = {}) {
    $script:p = [Diagnostics.Process]::Start($Exe, $arguments)
    & $meanwhile
    if (-not (Until { (Menu) -ne [IntPtr]::Zero } 5)) { throw 'The app did not start.' }
}
function Stop-App { Tab 'System'; Click 325 334; if (-not $p.WaitForExit(3000)) { $p.Kill() } }
function Settings($text) { [IO.File]::WriteAllText($ini, ($text -replace '; ', "`n")) }
function New-Win($x, $y, $w, $h, $style = 'Sizable') {
    $f = New-Object System.Windows.Forms.Form -Property @{ StartPosition = 'Manual'; FormBorderStyle = $style; Text = 'Snow test'; BackColor = 'MidnightBlue' }
    $f.SetBounds($x, $y, $w, $h); $f.Show()
    foreach ($z in -1, -2) { [void][N]::SetWindowPos($f.Handle, [IntPtr]$z, 0, 0, 0, 0, 0x13) }   # in front of the others, but not always on top
    $f
}

$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $floor = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea.Bottom
$perMs = (Get-ItemProperty 'HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0').'~MHz' * 1000
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$allowed = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$autostart = Autostart; $note = Note; $appdata = $env:APPDATA
# The program moves an entry under its old name to the new one, so that one is set aside too.
$oldStart = (Get-ItemProperty $run).'Snow Window'; $oldNote = (Get-ItemProperty $allowed -ErrorAction SilentlyContinue).'Snow Window'
Remove-ItemProperty $run, $allowed 'Snow Window' -ErrorAction SilentlyContinue
$env:APPDATA = Join-Path $env:TEMP 'tiles-snow-desktop-test'
$dir = Join-Path $env:APPDATA 'Tiles Snow'; $ini = Join-Path $dir 'settings.ini'; $slot = Join-Path $dir 'slot1.ini'
try {
    [void](New-Item -ItemType Directory -Force $dir)
    Remove-Item "$dir\*.ini"

    if ($Parts -match 'settings') {
        foreach ($case in 'an ordinary file', 'one odd letter in the file', 'another program holds the file for a moment', 'another program holds the file for long') {
            $odd = if ($case -match 'odd') { 0x23, 0xFC, 0x0A }     # a letter in an old encoding, which is not valid today
            [IO.File]::WriteAllBytes($ini, [byte[]]($odd + [Text.Encoding]::ASCII.GetBytes("amount = 1234`nspeed = 205`n")))
            $held = if ($case -match 'holds') { [IO.File]::Open($ini, 'Open', 'Read', 'None') }
            Start-App '--quiet' { if ($case -match 'moment') { Wait-For 0.3; $held.Close() } }
            if ($case -match 'long') {
                $held.Close()
                Post 0x16 1; Wait-For 0.3                        # what Windows sends when the PC shuts down
                Check "settings survive a shutdown: $case" ((Value 'speed') -eq '205' -and (Value 'amount') -eq '1234') "speed $(Value 'speed'), amount $(Value 'amount')"
            } else {
                Tab 'Fall'; Keys $down $down $right; Post 0x16 1; Wait-For 0.3
                Check "settings survive a change and a shutdown: $case" ((Value 'speed') -eq '205' -and [double](Value 'amount') -gt 1234) "speed $(Value 'speed'), amount $(Value 'amount')"
            }
            Stop-App
        }
    }

    if ($Parts -match 'menu') {
        Check 'the program file names no folder of the PC it was built on' ([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($Exe)) -notmatch '[A-Za-z]:\\\w')
        Settings 'pixels = 1; amount = 900'                           # falls straight, so music cannot move it
        Start-App; Wait-For 1.5; $deaf = -not (Hears)
        Tab '8-Bit'; Click 427 182
        Check 'the app looks for music only while music can move the snow' ($deaf -and (Until { Hears }))
        Stop-App

        Settings 'monitors = 1; amount = 900; capture = 1'
        Set-ItemProperty $run 'Tiles Snow' '"C:\old place\Tiles Snow.exe" --quiet'
        Set-ItemProperty $allowed 'Tiles Snow' ([byte[]](3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0))     # switched off in Task Manager
        Start-App ''
        Check 'the menu opens on a normal start' (Until { Shown (Menu) })
        Check 'the icon is next to the clock' ([N]::HasIcon((Menu)))
        $a = [uint32]0
        Check 'Hide on Share keeps the snow out of captures' (Until { [void][N]::GetWindowDisplayAffinity((Overlay), [ref]$a); $a -eq 17 })
        Check 'the title can be dragged, the close button and the content cannot' (((Part 200 20), (Part 862 30), (Part 828 32), (Part 500 300), (Part 100 91)) -join '' -eq '22111')
        Check 'Windows resizes the menu at its sides, bottom and top, and looks after its maximize button' (((Part -3 300), (Part 902 300), (Part 450 602), (Part 450 2), (Part 802 32)) -join ' ' -eq '10 11 15 12 9')

        Tab '8-Bit'; Click 655 152
        Check 'a click changes a setting' (Until { (Value 'pixels') -eq '1' })
        Tab 'Fall'; Keys $down $down $right
        Check 'so does an arrow key' (Until { (Value 'amount') -eq '950' })

        Tab 'Presets'; Click 751 266; Wait-For 1.2
        Check 'a preset asks before it replaces a look made by hand' ((Value 'amount') -eq '950')
        Click 751 266
        Check 'the second click replaces it' (Until { (Value 'amount') -eq '1100' })
        Click 726 347
        Check 'a look can be saved' (Until { Test-Path $slot })
        Click 542 180
        Check 'a preset replaces a saved look at once' (Until { (Value 'amount') -eq '260' })
        Click 638 347
        Check 'the saved look can be loaded' (Until { (Value 'amount') -eq '1100' })
        Click 542 180; $old = (Get-Item $slot).LastWriteTimeUtc; Click 726 347; Wait-For 0.3
        Check 'a saved look is not overwritten by one click' ((Get-Item $slot).LastWriteTimeUtc -eq $old)
        Click 726 347
        Check 'the second click overwrites it' (Until { (Get-Item $slot).LastWriteTimeUtc -ne $old })
        Click 814 347; Wait-For 0.3
        Check 'a saved look is not deleted by one click' (Test-Path $slot)
        Click 814 347
        Check 'the second click deletes it' (Until { -not (Test-Path $slot) })

        Keys $escape
        Check 'Escape closes the menu, the snow goes on' ((Until { -not (Shown (Menu)) }) -and (Shown (Overlay)))
        $two = [Diagnostics.Process]::Start($Exe)
        Check 'a second start only opens the menu again' ($two.WaitForExit(3000) -and (Until { Shown (Menu) }))
        Tab 'System'
        $kept = (Autostart) -eq "`"$Exe`" --quiet" -and (Note)[0] -eq 3; Click 427 152
        Check 'autostart switched off in Task Manager stays off, and shows as off: one click switches it on' ($kept -and (Autostart) -and -not (Note))
        $seen = 1..2 | ForEach-Object { Click 427 152; "$(Autostart)" }     # once on, once off, whatever it was before
        Check 'autostart can be switched on and off' (($seen | Sort-Object) -join '|' -eq "|`"$Exe`" --quiet")

        foreach ($kind in (4, 2, '24-bit'), (3, 1, '8-bit'), (4, 2, '24-bit again'), (2, 0, 'smooth')) {
            Check "icon menu: $($kind[2]) snow" ((Pick $kind[0]) -and (Until { (Value 'pixels') -eq $kind[1] }))
        }
        Check 'icon menu: Show snow, off' ((Pick 5) -and (Until { -not (Shown (Overlay)) }))
        Check 'icon menu: Show snow, on' ((Pick 5) -and (Until { Shown (Overlay) }))
        Post 0x2B1 7
        Check 'no snow while Windows is locked' (Until { -not (Shown (Overlay)) })
        Post 0x2B1 8
        Check 'snow again once it is unlocked' (Until { Shown (Overlay) })
        $lost = [N]::DropIcon((Menu)) -and -not [N]::HasIcon((Menu)); Post ([N]::RegisterWindowMessage('TaskbarCreated'))
        Check 'the icon comes back after Explorer restarted' ($lost -and (Until { [N]::HasIcon((Menu)) }))
        $h = Menu
        Check 'icon menu: Quit' ((Pick 7) -and $p.WaitForExit(3000) -and $p.ExitCode -eq 0 -and -not [N]::HasIcon($h))
    }

    if ($Parts -match 'snow') {
        Settings 'monitors = 1; amount = 3000; speed = 400; build = 400; front = 30; gusts = 0; music = 0; mouse = 0'
        Start-App
        $lost = [N]::DropIcon((Menu)) -and -not [N]::HasIcon((Menu))
        $back = New-Win 100 100 1150 560; $f = New-Win 200 250 700 300
        Check 'no menu with --quiet' (-not (Shown (Menu)))
        Check 'snow piles up on a window' (Until { (Snow 220 238 660 12) -gt 60 } 12)
        Check 'clicks go through flakes and piles' ([N]::At(500, 400) -eq $f.Handle -and [N]::At(500, 244) -eq $back.Handle)
        Check 'an icon that got lost at the start is added again' ($lost -and (Until { [N]::HasIcon((Menu)) } 5))

        $m = New-Object System.Windows.Forms.Form -Property @{ FormBorderStyle = 'None'; ShowInTaskbar = $false; StartPosition = 'Manual'; BackColor = 'Maroon' }
        [void][N]::SetWindowLongPtr($m.Handle, -20, [IntPtr]0x08000088)     # on top, never active, not in the taskbar, as menus and tooltips are
        $m.Show(); [void][N]::SetWindowPos($m.Handle, [IntPtr]-1, 400, 180, 250, 100, 0x10)
        Check 'a menu hides the pile behind it' (Until { (Snow 410 238 230 12) -lt 10 })
        $m.Close()
        Check 'the pile is still there afterwards' (Until { (Snow 410 238 230 12) -gt 60 })

        $t = [Diagnostics.Stopwatch]::StartNew()
        do {
            $k = [Math]::Min($t.Elapsed.TotalSeconds * 2, 1)
            $f.Location = New-Object System.Drawing.Point ([int](200 + 250 * $k)), ([int](250 + 100 * $k)); [System.Windows.Forms.Application]::DoEvents()
        } while ($k -lt 1)
        Wait-For 0.7; $new = Snow 480 338 640 12; $old = Snow 220 238 200 12
        Check 'a dragged window takes its snow along' ($new -gt 30 -and $old -lt 10) ('{0:N0}% snow in its new place, {1:N0}% in the old one' -f $new, $old)
        $f.WindowState = 'Minimized'
        Check 'a minimized window drops it' (Until { (Snow 480 338 640 12) -lt 10 })

        $f.WindowState = 'Maximized'; Wait-For 1.5; $light = Snow 0 100 $screen.Width ($floor - 200)
        Check 'a maximized window gets light snow' ($light -gt 0.02 -and $light -lt 3) ('{0:N2}% snow' -f $light)
        Check 'the pile at the bottom stays' ((Snow 0 ($floor - 10) $screen.Width 10) -gt 40)
        $full = New-Win 0 0 $screen.Width $screen.Height 'None'
        Check 'a full-screen game hides the snow' (Until { -not (Shown (Overlay)) })
        $a = Work; Wait-For 1; $ms = (Work) - $a
        Check 'the app sleeps meanwhile' ($ms -lt 5) ('{0:N1} ms of work in a second' -f $ms)
        $full.Close(); $f.Close(); $back.Close()
        Check 'the snow falls again after the game' ((Until { Shown (Overlay) }) -and [N]::Moves((Overlay), $screen.Width, $floor))
        Stop-App
    }

    if ($Parts -match 'numbers') {
        Remove-Item $ini -ErrorAction SilentlyContinue               # factory settings
        Start-App; Wait-For 5; $closed = Memory
        $a = Work; Wait-For 5; $ms = ((Work) - $a) / 5
        [void][Diagnostics.Process]::Start($Exe); [void](Until { Shown (Menu) }); Wait-For 1
        '       processor time {0:N1} ms per second, memory {1:N1} MB, with the menu open {2:N1} MB' -f $ms, $closed, (Memory)
        Stop-App
    }
    if ($count) { "$($count - $bad) of $count checks passed" }
} finally {
    if ($p -and -not $p.HasExited) { $p.Kill() }
    $env:APPDATA = $appdata
    if ($oldStart) { Set-ItemProperty $run 'Snow Window' $oldStart }
    if ($oldNote) { Set-ItemProperty $allowed 'Snow Window' $oldNote }
    if ($autostart) { Set-ItemProperty $run 'Tiles Snow' $autostart } else { Remove-ItemProperty $run 'Tiles Snow' -ErrorAction SilentlyContinue }
    if ($note) { Set-ItemProperty $allowed 'Tiles Snow' $note } else { Remove-ItemProperty $allowed 'Tiles Snow' -ErrorAction SilentlyContinue }
}
exit [int]($bad -gt 0)
