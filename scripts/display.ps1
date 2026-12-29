#requires -Version 7.0
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

namespace Seam
{
    public static class Display
    {
        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        struct Mode
        {
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Device;
            public ushort Specification, Driver, Size, Extra;
            public uint Fields;
            public int X, Y;
            public uint Orientation, FixedOutput;
            public short Color, Duplex, YResolution, TrueType, Collate;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Form;
            public ushort LogicalPixels;
            public uint BitsPerPixel, Width, Height, Flags, Frequency, IcmMethod, IcmIntent, Media, Dither, Reserved1, Reserved2, PanningWidth, PanningHeight;
        }

        [StructLayout(LayoutKind.Sequential)] struct Point { public int X, Y; }
        [StructLayout(LayoutKind.Sequential)] struct Adapter { public uint Low; public int High; }
        [StructLayout(LayoutKind.Sequential)] struct Scale { public int Type; public uint Size; public Adapter Adapter; public uint Source; public int Steps; }

        [DllImport("user32", CharSet = CharSet.Unicode)] static extern bool EnumDisplaySettingsW(string device, int number, ref Mode mode);
        [DllImport("user32", CharSet = CharSet.Unicode)] static extern int ChangeDisplaySettingsW(ref Mode mode, uint flags);
        [DllImport("user32")] static extern int GetDisplayConfigBufferSizes(uint flags, out uint paths, out uint modes);
        [DllImport("user32")] static extern int QueryDisplayConfig(uint flags, ref uint pathCount, byte[] paths, ref uint modeCount, byte[] modes, IntPtr topology);
        [DllImport("user32")] static extern int DisplayConfigSetDeviceInfo(ref Scale scale);
        [DllImport("user32")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
        [DllImport("user32")] static extern IntPtr MonitorFromPoint(Point point, uint flags);
        [DllImport("shcore")] static extern int GetDpiForMonitor(IntPtr monitor, int type, out uint x, out uint y);
        [DllImport("user32")] static extern IntPtr WindowFromPoint(Point point);

        const uint OnlyActivePaths = 2;

        public static void UsePhysicalPixels()
        {
            SetThreadDpiAwarenessContext((IntPtr)(-4));
        }

        public static string PrimarySize()
        {
            var mode = new Mode();
            mode.Size = (ushort)Marshal.SizeOf(typeof(Mode));
            EnumDisplaySettingsW(null, -1, ref mode);
            return mode.Width + "x" + mode.Height;
        }

        public static uint PrimaryDpi()
        {
            uint x, y;
            GetDpiForMonitor(MonitorFromPoint(new Point(), 1), 0, out x, out y);
            return x;
        }

        public static int Resize(uint width, uint height)
        {
            var mode = new Mode();
            mode.Size = (ushort)Marshal.SizeOf(typeof(Mode));
            EnumDisplaySettingsW(null, -1, ref mode);
            mode.Width = width;
            mode.Height = height;
            mode.Fields = 0x180000;
            return ChangeDisplaySettingsW(ref mode, 0);
        }

        public static int SetScaleSteps(int steps)
        {
            uint pathCount, modeCount;
            GetDisplayConfigBufferSizes(OnlyActivePaths, out pathCount, out modeCount);
            var paths = new byte[pathCount * 72];
            var modes = new byte[modeCount * 64];
            QueryDisplayConfig(OnlyActivePaths, ref pathCount, paths, ref modeCount, modes, IntPtr.Zero);
            var scale = new Scale();
            scale.Type = -4;
            scale.Size = (uint)Marshal.SizeOf(typeof(Scale));
            scale.Adapter.Low = BitConverter.ToUInt32(paths, 0);
            scale.Adapter.High = BitConverter.ToInt32(paths, 4);
            scale.Source = BitConverter.ToUInt32(paths, 8);
            scale.Steps = steps;
            return DisplayConfigSetDeviceInfo(ref scale);
        }

        [DllImport("user32")] static extern bool GetCursorPos(out Point point);
        [DllImport("user32")] static extern bool SetCursorPos(int x, int y);
        [DllImport("user32")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32")] static extern bool SetForegroundWindow(IntPtr window);
        [DllImport("user32")] static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);

        public static void Focus(IntPtr window)
        {
            const byte Alt = 0x12;
            keybd_event(Alt, 0, 0, IntPtr.Zero);
            SetForegroundWindow(window);
            keybd_event(Alt, 0, 2, IntPtr.Zero);
        }

        public static void MovePointer(int x, int y)
        {
            SetCursorPos(x, y);
        }

        [DllImport("user32")] static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);

        [DllImport("user32")] static extern short GetAsyncKeyState(int key);

        public static int KeysHeld()
        {
            int held = 0;
            for (int key = 1; key < 255; key++) { if (GetAsyncKeyState(key) < 0) { held++; } }
            return held;
        }

        [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string type, string title);
        [DllImport("user32")] static extern bool IsWindowVisible(IntPtr window);

        public static bool ShowsSign(string text)
        {
            return IsWindowVisible(FindWindowW("SeamSign", text));
        }

        public static string MiddleOfSign(string text)
        {
            return CenterOf(FindWindowW("SeamSign", text));
        }

        [StructLayout(LayoutKind.Sequential)]
        struct TrayIcon { public int Size; public IntPtr Window; public uint Id; public Guid Item; }
        [DllImport("shell32")] static extern int Shell_NotifyIconGetRect(ref TrayIcon icon, out Edges edges);
        [DllImport("user32")] static extern bool SendNotifyMessageW(IntPtr window, uint message, IntPtr first, IntPtr second);

        public static bool HasTrayIcon(string name)
        {
            var icon = new TrayIcon { Size = Marshal.SizeOf(typeof(TrayIcon)), Window = FindWindowW("SeamTray", name), Id = 1 };
            Edges edges;
            return icon.Window != IntPtr.Zero && Shell_NotifyIconGetRect(ref icon, out edges) == 0;
        }

        public static void OpenTrayMenu(string name)
        {
            const uint IconUsed = 0x8002;
            const int ContextMenu = 0x7B;
            SendNotifyMessageW(FindWindowW("SeamTray", name), IconUsed, (IntPtr)((300 << 16) | 300), (IntPtr)ContextMenu);
        }

        [DllImport("user32")] static extern bool PostMessageW(IntPtr window, uint message, IntPtr first, IntPtr second);

        public static void PressInTrayMenu(string name, byte key)
        {
            const uint KeyDown = 0x100;
            PostMessageW(FindWindowW("SeamTray", name), KeyDown, (IntPtr)key, IntPtr.Zero);
        }

        public static bool HasOpenMenu()
        {
            return IsWindowVisible(FindWindowW("#32768", null));
        }

        public static void AskToClose(string name)
        {
            const uint Close = 0x10;
            SendNotifyMessageW(FindWindowW("SeamTray", name), Close, IntPtr.Zero, IntPtr.Zero);
        }

        public static int HeightOfSign(string text)
        {
            Edges edges;
            GetWindowRect(FindWindowW("SeamSign", text), out edges);
            return edges.Bottom - edges.Top;
        }

        public static bool SignIsHit(string text)
        {
            var sign = FindWindowW("SeamSign", text);
            var middle = CenterOf(sign).Split(',');
            return Hits(sign, int.Parse(middle[0]), int.Parse(middle[1]));
        }

        [DllImport("advapi32", SetLastError = true)] static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
        [DllImport("advapi32", SetLastError = true)] static extern bool CreateRestrictedToken(IntPtr token, uint flags, uint sids, IntPtr disabled, uint privileges, IntPtr deleted, uint restricting, IntPtr restricted, out IntPtr made);
        [DllImport("advapi32", SetLastError = true)] static extern bool SetTokenInformation(IntPtr token, int kind, IntPtr value, int length);
        [DllImport("advapi32", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool CreateProcessAsUserW(IntPtr token, string program, System.Text.StringBuilder line, IntPtr process, IntPtr thread, bool inherit, uint flags, IntPtr environment, string folder, ref Startup startup, out Started started);
        [StructLayout(LayoutKind.Sequential)] struct Startup { public int Size; public IntPtr A, B, C; public int D, E, F, G, H, I, J, Flags; public short Show, K; public IntPtr L, M, N, O; }
        [StructLayout(LayoutKind.Sequential)] struct Started { public IntPtr Process, Thread; public int Id, ThreadId; }

        static void Require(bool worked) { if (!worked) { throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error()); } }

        static void SetSid(IntPtr token, int kind, System.Security.Principal.SecurityIdentifier sid, int attributes)
        {
            var bytes = new byte[sid.BinaryLength];
            sid.GetBinaryForm(bytes, 0);
            int start = attributes == 0 ? IntPtr.Size : 2 * IntPtr.Size;
            IntPtr memory = Marshal.AllocHGlobal(start + bytes.Length);
            Marshal.WriteIntPtr(memory, memory + start);
            if (attributes != 0) { Marshal.WriteIntPtr(memory, IntPtr.Size, (IntPtr)attributes); }
            Marshal.Copy(bytes, 0, memory + start, bytes.Length);
            Require(SetTokenInformation(token, kind, memory, start + bytes.Length));
            Marshal.FreeHGlobal(memory);
        }

        static void LetThePersonOpen(IntPtr token, System.Security.Principal.SecurityIdentifier person)
        {
            var list = new System.Security.AccessControl.RawAcl(2, 2);
            var system = new System.Security.Principal.SecurityIdentifier("S-1-5-18");
            foreach (var each in new[] { person, system })
            {
                list.InsertAce(0, new System.Security.AccessControl.CommonAce(0, System.Security.AccessControl.AceQualifier.AccessAllowed, 0x10000000, each, false, null));
            }
            var bytes = new byte[list.BinaryLength];
            list.GetBinaryForm(bytes, 0);
            IntPtr memory = Marshal.AllocHGlobal(IntPtr.Size + bytes.Length);
            Marshal.WriteIntPtr(memory, memory + IntPtr.Size);
            Marshal.Copy(bytes, 0, memory + IntPtr.Size, bytes.Length);
            Require(SetTokenInformation(token, 6, memory, IntPtr.Size + bytes.Length));
            Marshal.FreeHGlobal(memory);
        }

        public static int StartAsNormalUser(string program, string arguments)
        {
            const uint AllAccess = 0xF01FF, WithoutAdministrator = 4 | 1, NoWindow = 0x08000000;
            const int Owner = 4, Integrity = 25, IsIntegrity = 0x20;
            IntPtr own, normal;
            Require(OpenProcessToken((IntPtr)(-1), AllAccess, out own));
            Require(CreateRestrictedToken(own, WithoutAdministrator, 0, IntPtr.Zero, 0, IntPtr.Zero, 0, IntPtr.Zero, out normal));
            var person = System.Security.Principal.WindowsIdentity.GetCurrent().User;
            SetSid(normal, Owner, person, 0);
            LetThePersonOpen(normal, person);
            SetSid(normal, Integrity, new System.Security.Principal.SecurityIdentifier("S-1-16-8192"), IsIntegrity);
            var startup = new Startup { Size = Marshal.SizeOf(typeof(Startup)) };
            Started started;
            Require(CreateProcessAsUserW(normal, program, new System.Text.StringBuilder("\"" + program + "\" " + arguments), IntPtr.Zero, IntPtr.Zero, false, NoWindow, IntPtr.Zero, null, ref startup, out started));
            return started.Id;
        }
        public static bool IsShown(string kind, string title)
        {
            return IsWindowVisible(FindWindowW(kind, title));
        }

        [DllImport("user32")] public static extern uint GetClipboardSequenceNumber();

        public static void PressTogether(params byte[] keys)
        {
            foreach (var key in keys) { keybd_event(key, 0, 0, IntPtr.Zero); }
            for (int i = keys.Length - 1; i >= 0; i--) { keybd_event(keys[i], 0, 2, IntPtr.Zero); }
        }

        [DllImport("user32")] static extern int GetSystemMetrics(int index);
        [DllImport("user32", EntryPoint = "mouse_event")] static extern void SendMouse(uint flags, int x, int y, uint data, IntPtr extra);

        public static void MoveMouseTo(int x, int y)
        {
            const uint MoveAbsolute = 0x8001;
            SendMouse(MoveAbsolute, (x * 65536 + 32768) / GetSystemMetrics(0), (y * 65536 + 32768) / GetSystemMetrics(1), 0, IntPtr.Zero);
        }

        public static void HoldKey(byte key, bool down)
        {
            keybd_event(key, 0, down ? 0u : 2u, IntPtr.Zero);
        }

        public static bool IsHeld(byte key)
        {
            return GetAsyncKeyState(key) < 0;
        }

        public static void PressMouse(bool down)
        {
            SendMouse(down ? 2u : 4u, 0, 0, 0, IntPtr.Zero);
        }

        public static string PointerPlace()
        {
            Point point;
            GetCursorPos(out point);
            return point.X + "," + point.Y;
        }

        public static double MillisecondsToFollow(int x, int y)
        {
            var before = PointerPlace();
            var watch = System.Diagnostics.Stopwatch.StartNew();
            MoveMouseTo(x, y);
            while (PointerPlace() == before && watch.ElapsedMilliseconds < 1000) { System.Threading.Thread.SpinWait(50); }
            return watch.Elapsed.TotalMilliseconds;
        }

        public static void TouchMouse(uint mark)
        {
            const uint Move = 1;
            mouse_event(Move, 0, 0, 0, (UIntPtr)mark);
        }

        [StructLayout(LayoutKind.Sequential)] struct Edges { public int Left, Top, Right, Bottom; }
        [DllImport("user32")] static extern bool GetWindowRect(IntPtr window, out Edges edges);

        public static string CenterOf(IntPtr window)
        {
            Edges edges;
            GetWindowRect(window, out edges);
            return (edges.Left + edges.Right) / 2 + "," + (edges.Top + edges.Bottom) / 2;
        }

        static System.Threading.Thread watcher;
        static volatile bool isWatching;
        static System.Collections.Generic.HashSet<string> seen;

        public static void StartWatching()
        {
            seen = new System.Collections.Generic.HashSet<string>();
            isWatching = true;
            watcher = new System.Threading.Thread(() =>
            {
                UsePhysicalPixels();
                while (isWatching) { seen.Add(PointerAndFocus()); System.Threading.Thread.Sleep(2); }
            });
            watcher.Start();
        }

        public static string[] StopWatching()
        {
            isWatching = false;
            watcher.Join();
            return System.Linq.Enumerable.ToArray(seen);
        }

        public static string PointerAndFocus()
        {
            Point point;
            GetCursorPos(out point);
            return point.X + "," + point.Y + " in window " + GetForegroundWindow();
        }

        public static bool Hits(IntPtr window, int x, int y)
        {
            return WindowFromPoint(new Point { X = x, Y = y }) == window;
        }
    }
}
'@

[Seam.Display]::UsePhysicalPixels()

function Get-PrimaryMonitorSize { [Seam.Display]::PrimarySize() }

function Set-Display([int] $Width, [int] $Height, [int] $Percent) {
    $null = [Seam.Display]::Resize($Width, $Height)
    $null = [Seam.Display]::SetScaleSteps(($Percent - 100) / 25)
    Wait-Until "display at ${Width}x$Height and $Percent%" {
        [Seam.Display]::UsePhysicalPixels()
        (Get-PrimaryMonitorSize) -eq "${Width}x$Height" -and [Seam.Display]::PrimaryDpi() -eq 96 * $Percent / 100
    }
}

function Show-Square([int] $Left, [int] $Top, [int] $Width, [int] $Height) {
    [Seam.Display]::UsePhysicalPixels()
    $form = [Windows.Forms.Form]::new()
    $form.AutoScaleMode = 'None'
    $form.FormBorderStyle = 'None'
    $form.StartPosition = 'Manual'
    $form.ShowInTaskbar = $false
    $form.TopMost = $true
    $form.BackColor = [Drawing.Color]::FromArgb(18, 171, 52)
    $form.Show()
    $form.SetBounds($Left, $Top, $Width, $Height)
    $form.Refresh()
    [Windows.Forms.Application]::DoEvents()
    Start-Sleep -Milliseconds 500
    [Windows.Forms.Application]::DoEvents()
    $form
}

function Test-PointHits([Windows.Forms.Form] $Form, [int] $X, [int] $Y) {
    [Seam.Display]::Hits($Form.Handle, $X, $Y)
}
