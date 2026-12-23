# Drives the real program on the current desktop: tick three windows, start, type, stop.
# Usage: e2e-windows.ps1 <rustkey.exe> [screenshot folder]
# Moves the mouse and types, so do not run it on a desktop you are using.
param([Parameter(Mandatory)][string]$Exe, [string]$Shots)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path $Exe).Path

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$refs = [System.Windows.Forms.Form], [System.Drawing.Point], [System.ComponentModel.Component] |
    ForEach-Object { $_.Assembly.Location } | Select-Object -Unique
if ($PSVersionTable.PSVersion.Major -ge 6) {
    $refs += 'System.Runtime', 'System.Collections', 'System.Threading', 'System.Threading.Thread',
        'System.Runtime.InteropServices', 'System.ComponentModel.Primitives', 'System.Windows.Forms.Primitives',
        'System.Drawing.Primitives', 'System.Private.Windows.Core', 'System.Private.Windows.GdiPlus' |
        Where-Object { try { [void][Reflection.Assembly]::Load($_); $true } catch { $false } }
}
Add-Type -IgnoreWarnings -WarningAction SilentlyContinue -ReferencedAssemblies $refs @'
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

// A window that records the key messages it receives, as "msg wParam lParam" in hex.
public class Target : Form {
    readonly List<string> log = new List<string>();
    public IntPtr Id;
    protected override void WndProc(ref Message m) {
        if (m.Msg >= 0x100 && m.Msg <= 0x105 && m.Msg != 0x102)
            lock (log) log.Add(string.Format("{0:X3} {1:X2} {2:X8}", m.Msg, (long)m.WParam, (uint)(long)m.LParam));
        base.WndProc(ref m);
    }
    public string[] Take() { lock (log) { var all = log.ToArray(); log.Clear(); return all; } }
    public static Target Open(string title, int x, int y) {
        Target t = null;
        var ready = new ManualResetEvent(false);
        var thread = new Thread(() => {
            t = new Target { Text = title, StartPosition = FormStartPosition.Manual, Bounds = new Rectangle(x, y, 240, 140) };
            t.Shown += (s, e) => { t.Id = t.Handle; ready.Set(); };
            Application.Run(t);
        });
        thread.SetApartmentState(ApartmentState.STA);
        thread.IsBackground = true;
        thread.Start();
        ready.WaitOne();
        return t;
    }
}

public static class Desk {
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] static extern uint MapVirtualKey(uint code, uint type);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, int x, int y, int data, UIntPtr extra);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr window, ref Point p);
    public static Point Origin(IntPtr window) { var p = new Point(); ClientToScreen(window, ref p); return p; }
    // Arrow keys carry the extended flag, like the real ones.
    static uint Flags(byte vk) { return vk >= 0x21 && vk <= 0x2E ? 1u : 0u; }
    public static void Down(byte vk) { keybd_event(vk, (byte)MapVirtualKey(vk, 0), Flags(vk), UIntPtr.Zero); Thread.Sleep(30); }
    public static void Up(byte vk) { keybd_event(vk, (byte)MapVirtualKey(vk, 0), Flags(vk) | 2, UIntPtr.Zero); Thread.Sleep(30); }
    public static void Click(int x, int y) {
        SetCursorPos(x, y); Thread.Sleep(80);
        mouse_event(2, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(40);
        mouse_event(4, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(200);
    }
}
'@

$CTRL = 0xA2; $ALT = 0xA4; $F9 = 0x78; $F10 = 0x79; $UP = 0x26; $ONE = 0x31; $TWO = 0x32; $Q = 0x51
function Press([byte[]]$keys) {
    foreach ($k in $keys) { [Desk]::Down($k) }
    [array]::Reverse($keys)
    foreach ($k in $keys) { [Desk]::Up($k) }
}
function Check([string]$what, [bool]$ok, $detail) {
    if (-not $ok) { Shot 'failure'; throw "FAIL: $what $($detail | Out-String)" }
    Write-Host "ok: $what"
}
function Same($a, $b) { ($a -join '|') -eq ($b -join '|') }
function Shot([string]$name) {
    if (-not $Shots) { return }
    New-Item -ItemType Directory -Force $Shots | Out-Null
    $area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    [System.Drawing.Graphics]::FromImage($image).CopyFromScreen(0, 0, 0, 0, $area.Size)
    $image.Save((Join-Path (Resolve-Path $Shots) "$name.png"))
}

[void][Desk]::SetProcessDPIAware()
$env:APPDATA = Join-Path ([IO.Path]::GetTempPath()) "rustkey-e2e-$PID" # keep the user's settings out of it
New-Item -ItemType Directory $env:APPDATA | Out-Null
$bottom = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Height - 220
$a = [Target]::Open('target A', 20, $bottom)
$b = [Target]::Open('target B', 280, $bottom)
$c = [Target]::Open('target C', 540, $bottom)
$app = Start-Process $Exe -PassThru
try {
    Start-Sleep 2
    Check 'starts' (-not $app.HasExited)
    $panel = [Desk]::FindWindow('RustKeyWindow', 'RustKey')
    $bar = [Desk]::FindWindow('RustKeyWindow', 'RustKey bar')
    $scale = [Desk]::GetDpiForWindow($bar) / 96
    function ClickIn($window, $x, $y) {
        $o = [Desk]::Origin($window)
        [Desk]::Click($o.X + $x * $scale, $o.Y + $y * $scale)
    }
    $focusA = { $o = [Desk]::Origin($a.Id); [Desk]::Click($o.X + 60, $o.Y + 60) }

    ClickIn $panel 100 79 # filter field
    foreach ($k in [byte[]][char[]]'TARGET') { Press $k }
    foreach ($row in 122, 159, 196) { ClickIn $panel 100 $row }
    Shot 'panel'
    & $focusA
    Check 'a target has focus' ([Desk]::GetForegroundWindow() -eq $a.Id)
    $a, $b, $c | ForEach-Object { [void]$_.Take() }

    Press $ONE
    Start-Sleep -Milliseconds 200
    Check 'nothing is copied while stopped' ($b.Take().Count -eq 0)

    Press $CTRL, $F9
    [void]$a.Take()
    Press $ONE; Press $UP; Press $ALT, $TWO
    Start-Sleep -Milliseconds 200
    # Identical down to scancodes and flags, minus the Alt key, which is not selected.
    $expected = @($a.Take() | Where-Object { $_ -notmatch '^10[0-5] 12 ' })
    $gotB = $b.Take(); $gotC = $c.Take()
    Check 'six key messages were typed' ($expected.Count -eq 6) $expected
    Check 'copies match the real messages (B)' (Same $gotB $expected) @($expected, '--', $gotB)
    Check 'copies match the real messages (C)' (Same $gotC $expected) @($expected, '--', $gotC)

    & $focusA
    Press $Q
    Start-Sleep -Milliseconds 200
    Check 'unselected keys are not copied' ($b.Take().Count -eq 0)

    [Desk]::Down($UP); [Desk]::Down($CTRL); [Desk]::Down($F10)
    Start-Sleep -Milliseconds 200
    $got = $b.Take()
    Check 'stopping releases held keys' ($got[-1] -match '^101 26 ') $got
    [Desk]::Up($F10); [Desk]::Up($CTRL); [Desk]::Up($UP)
    Start-Sleep -Milliseconds 200
    Check 'nothing more arrives after stopping' ($b.Take().Count -eq 0)

    [void]$c.Take()
    ClickIn $bar 279 15
    Check 'clicking the bar keeps the game focused' ([Desk]::GetForegroundWindow() -eq $a.Id)
    Press $TWO
    Start-Sleep -Milliseconds 200
    $got = $c.Take()
    Check 'the bar starts copying' ($got.Count -eq 2) $got

    $second = Start-Process $Exe -PassThru
    Check 'only one copy runs' ($second.WaitForExit(3000))

    $app.Refresh(); $cpu = $app.TotalProcessorTime; Start-Sleep 5; $app.Refresh()
    $used = ($app.TotalProcessorTime - $cpu).TotalMilliseconds
    Write-Host "idle: $used ms CPU in 5 s, $([math]::Round($app.PrivateMemorySize64 / 1MB, 1)) MB private memory"
    Check 'idles quietly' ($used -lt 100)

    ClickIn $panel 977 34
    Check 'quits' ($app.WaitForExit(3000))
}
finally {
    if (-not $app.HasExited) { $app.Kill() }
    Remove-Item -Recurse -Force $env:APPDATA
}
