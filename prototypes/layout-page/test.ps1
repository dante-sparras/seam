#requires -Version 7.0
param([Parameter(Mandatory)][string] $Program, [string] $Pictures = '.')
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing
if ($env:CI) { . (Join-Path $PSScriptRoot '../../scripts/driving.ps1'); . (Join-Path $PSScriptRoot '../../scripts/display.ps1') }
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Threading;
public static class Hand {
  [DllImport("user32")] static extern void mouse_event(uint f, int x, int y, uint d, IntPtr e);
  [DllImport("user32")] static extern bool SetWindowPos(IntPtr w, IntPtr after, int x, int y, int cx, int cy, uint f);
  [DllImport("user32")] static extern IntPtr WindowFromPoint(long p);
  [DllImport("user32")] static extern IntPtr GetAncestor(IntPtr w, uint f);
  public static void KeepOnTop(IntPtr w) { SetWindowPos(w, (IntPtr)(-1), 0, 0, 0, 0, 0x13); }
  public static bool IsUnder(IntPtr w, int x, int y) { return GetAncestor(WindowFromPoint(((long)y << 32) | (uint)x), 2) == w; }
  [DllImport("user32")] static extern bool PrintWindow(IntPtr w, IntPtr d, uint f);
  [DllImport("user32")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
  [DllImport("user32")] public static extern bool PostMessageW(IntPtr w, uint m, IntPtr a, IntPtr b);
  [DllImport("user32")] static extern int GetSystemMetrics(int i);
  static void MoveTo(int x, int y) { mouse_event(0x8001, (x * 65536 + 32768) / GetSystemMetrics(0), (y * 65536 + 32768) / GetSystemMetrics(1), 0, IntPtr.Zero); Thread.Sleep(15); }
  public static void Drag(int x1, int y1, int x2, int y2) { MoveTo(x1 - 3, y1); MoveTo(x1, y1); Thread.Sleep(200); mouse_event(2,0,0,0,IntPtr.Zero); Thread.Sleep(50); for (int i = 1; i <= 30; i++) { MoveTo(x1 + (x2 - x1) * i / 30, y1 + (y2 - y1) * i / 30); } Thread.Sleep(200); mouse_event(4,0,0,0,IntPtr.Zero); Thread.Sleep(700); }
  public static void Print(IntPtr w, IntPtr d) { PrintWindow(w, d, 2); }
}
'@
$null = [Hand]::SetThreadDpiAwarenessContext([IntPtr] -4)
$A = [Windows.Automation.AutomationElement]
$env:PROTOTYPE_LOG = Join-Path (Resolve-Path $Pictures) 'events.log'
if (Test-Path $env:PROTOTYPE_LOG) { Remove-Item $env:PROTOTYPE_LOG }

function Open-Page([string] $Variant) {
    $script:process = Start-Process $Program -ArgumentList $Variant -PassThru
    $deadline = (Get-Date).AddSeconds(20)
    while ($process.MainWindowHandle -eq 0) { if ((Get-Date) -gt $deadline -or $process.HasExited) { throw "no window for $Variant" }; Start-Sleep -Milliseconds 50; $process.Refresh() }
    Start-Sleep -Milliseconds 1500
    $script:window = $A::FromHandle($process.MainWindowHandle)
    if ($env:CI) { [Hand]::KeepOnTop($process.MainWindowHandle) }
}
function Find([string] $Id) {
    $found = $window.FindFirst('Descendants', [Windows.Automation.PropertyCondition]::new($A::AutomationIdProperty, $Id))
    if ($null -eq $found) { throw "nothing is named $Id" }
    $found
}
function Invoke-Button([string] $Id) { (Find $Id).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke(); Start-Sleep -Milliseconds 600 }
function Place([string] $Name) { $r = (Find "computer-$Name").Current.BoundingRectangle; [pscustomobject]@{ X = [int] $r.X; Y = [int] $r.Y; W = [int] $r.Width; H = [int] $r.Height } }
function Expect([bool] $Holds, [string] $What) {
    if (-not $Holds) {
        Save 'failed'
        if (Test-Path $env:PROTOTYPE_LOG) { Get-Content $env:PROTOTYPE_LOG | Select-Object -First 25 | Write-Host } else { Write-Host 'the page got no pointer events' }
        throw "failed: $What. DESKTOP $(Place 'DESKTOP') LAPTOP $(Place 'LAPTOP')"
    }
    "ok  $What"
}
function Save([string] $Name) {
    $r = $window.Current.BoundingRectangle; $b = [Drawing.Bitmap]::new([int] $r.Width, [int] $r.Height); $g = [Drawing.Graphics]::FromImage($b); $d = $g.GetHdc()
    [Hand]::Print($process.MainWindowHandle, $d); $g.ReleaseHdc($d); $b.Save((Join-Path $Pictures "$Name.png"))
}
function Close-Page { $null = $process.CloseMainWindow(); if (-not $process.WaitForExit(8000)) { $process.Kill(); throw 'it did not close' }; $process.ExitCode }

if ($env:CI) { Set-Display 1920 1080 100 }
foreach ($variant in 'A', 'B', 'C') {
    Open-Page $variant
    $slack = $variant -eq 'B' ? 45 : 3
    $desktop, $laptop = (Place 'DESKTOP'), (Place 'LAPTOP')
    Expect ([Math]::Abs($desktop.X + $desktop.W - $laptop.X) -le $slack) "$variant the laptop touches the right side of the desktop"
    if ($env:CI) {
        Expect ([Hand]::IsUnder($process.MainWindowHandle, $laptop.X + $laptop.W / 2, $laptop.Y + $laptop.H / 2)) "$variant nothing covers the laptop"
        [Hand]::Drag($laptop.X + $laptop.W / 2, $laptop.Y + $laptop.H / 2, $desktop.X + $desktop.W / 3, $desktop.Y - $laptop.H)
        $desktop, $laptop = (Place 'DESKTOP'), (Place 'LAPTOP')
        Expect ([Math]::Abs($laptop.Y + $laptop.H - $desktop.Y) -le $slack) "$variant dragged onto the top of the desktop"
        Save "$variant-dragged"
        Invoke-Button 'undo'
        $desktop, $laptop = (Place 'DESKTOP'), (Place 'LAPTOP')
        Expect ([Math]::Abs($desktop.X + $desktop.W - $laptop.X) -le $slack) "$variant undo brings it back"
        Set-Display 1920 1080 150
        Start-Sleep -Seconds 2
        $wide = Place 'DESKTOP'
        Expect ($wide.W -gt $desktop.W * 1.2) "$variant follows a change to 150%: $($desktop.W) to $($wide.W)"
        $laptop = Place 'LAPTOP'
        [Hand]::Drag($laptop.X + $laptop.W / 2, $laptop.Y + $laptop.H / 2, $wide.X + $wide.W / 3, $wide.Y - $laptop.H)
        $wide, $laptop = (Place 'DESKTOP'), (Place 'LAPTOP')
        Expect ([Math]::Abs($laptop.Y + $laptop.H - $wide.Y) -le $slack) "$variant dragged at 150%"
        Save "$variant-at-150"
        Set-Display 1920 1080 100
        Start-Sleep -Seconds 1
    }
    $net = @(Get-NetTCPConnection -OwningProcess $process.Id -ErrorAction SilentlyContinue).Count + @(Get-NetUDPEndpoint -OwningProcess $process.Id -ErrorAction SilentlyContinue).Count
    Expect ($net -eq 0) "$variant has no network connections"
    "    code $(Close-Page) after closing $variant"
}
Open-Page 'A'
Invoke-Button 'pair'
Expect ($null -ne $window.FindFirst('Descendants', [Windows.Automation.PropertyCondition]::new($A::NameProperty, 'They match'))) 'the dialog opens'
Save 'A-dialog'
$code = Close-Page
"code $code after closing with a dialog open"
