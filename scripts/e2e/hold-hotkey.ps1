# Holds one of Utter's shortcuts like a person would: each key down in order, wait, release in
# reverse. -Keys names them, e.g. "Ctrl+Win" (the default), "Ctrl+Alt", "Ctrl+Win+Space",
# "Alt+Shift+Z", "F8". The keys are sent with SendInput and tagged (dwExtraInfo) as a test
# script's, so only an Utter started in test mode (UTTER_TEST_AUDIO set) reacts to them; a normal
# Utter ignores injected key presses.
#
# -ExpectTitle: refuse to press anything unless the foreground window's title contains this text.
# If another window is in front, one attempt is made to bring the expected window forward; if
# that doesn't work the script exits with code 3 without sending a single key, so a paste can
# never land in whatever window the person has focused.
#
# -ProcessId: with -ExpectTitle, the window must also belong to this process, and it is matched by
# window, not by title alone. Utter's listening pill and copy card are also titled "Utter", so
# this is how a script puts Utter's main window (the biggest one) in front.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File hold-hotkey.ps1 [-Keys Ctrl+Win] [-Milliseconds 900] [-ExpectTitle <text> [-ProcessId <pid>]]
# Exit codes: 0 pressed and released; 2 a key name isn't known; 3 wrong foreground window (before
# the first key, or another window came forward before the last key went down);
# 4 Windows refused the input.

param(
    [string]$Keys = 'Ctrl+Win',
    [int]$Milliseconds = 900,
    [string]$ExpectTitle = '',
    [int]$ProcessId = 0
)

$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class UtterE2eKeys
{
    [StructLayout(LayoutKind.Sequential)]
    public struct MOUSEINPUT { public int dx; public int dy; public uint mouseData; public uint dwFlags; public uint time; public IntPtr dwExtraInfo; }

    [StructLayout(LayoutKind.Sequential)]
    public struct KEYBDINPUT { public ushort wVk; public ushort wScan; public uint dwFlags; public uint time; public IntPtr dwExtraInfo; }

    // The union is as big as its largest member (MOUSEINPUT), so Marshal.SizeOf(INPUT) matches
    // the native sizeof(INPUT) that SendInput checks.
    [StructLayout(LayoutKind.Explicit)]
    public struct InputUnion { [FieldOffset(0)] public MOUSEINPUT mi; [FieldOffset(0)] public KEYBDINPUT ki; }

    [StructLayout(LayoutKind.Sequential)]
    public struct INPUT { public uint type; public InputUnion u; }

    public const uint INPUT_KEYBOARD = 1;
    public const uint KEYEVENTF_EXTENDEDKEY = 0x0001;
    public const uint KEYEVENTF_KEYUP = 0x0002;
    public const ushort VK_LCONTROL = 0xA2;
    public const ushort VK_LSHIFT = 0xA0;
    public const ushort VK_LMENU = 0xA4;
    public const ushort VK_LWIN = 0x5B;
    // "UTTR": marks a key press as this script's (TEST_KEY_TAG in src-tauri/src/hotkey/mod.rs).
    // The mask key is sent without it, so Utter ignores that one like any other program's keys.
    public static readonly IntPtr TEST_KEY_TAG = new IntPtr(0x55545452);
    // Unassigned virtual-key code: tapped while Win is held so releasing Win can't open Start
    // (the same mask key Utter itself sends).
    public const ushort VK_MASK = 0xE8;

    [DllImport("user32.dll", SetLastError = true)]
    static extern uint SendInput(uint nInputs, INPUT[] pInputs, int cbSize);
    [DllImport("user32.dll")]
    static extern uint MapVirtualKey(uint uCode, uint uMapType);
    [DllImport("user32.dll")]
    public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int count);
    [DllImport("user32.dll")]
    static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")]
    static extern bool IsIconic(IntPtr hWnd);
    [DllImport("user32.dll")]
    static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
    [DllImport("user32.dll")]
    static extern bool BringWindowToTop(IntPtr hWnd);
    [DllImport("user32.dll")]
    static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")]
    static extern uint GetWindowThreadProcessId(IntPtr hWnd, IntPtr processId);
    [DllImport("user32.dll")]
    static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint processId);
    [StructLayout(LayoutKind.Sequential)]
    struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")]
    static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
    [DllImport("kernel32.dll")]
    static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")]
    static extern bool AttachThreadInput(uint idAttach, uint idAttachTo, bool fAttach);
    delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")]
    static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);

    public static int InputSize() { return Marshal.SizeOf(typeof(INPUT)); }

    public static string TitleOf(IntPtr hWnd)
    {
        var sb = new StringBuilder(512);
        GetWindowText(hWnd, sb, sb.Capacity);
        return sb.ToString();
    }

    public static string ForegroundTitle() { return TitleOf(GetForegroundWindow()); }

    /// <summary>A visible top-level window whose title contains the text, or zero.</summary>
    public static IntPtr FindWindowContaining(string text)
    {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, l) =>
        {
            if (IsWindowVisible(h) && TitleOf(h).Contains(text)) { found = h; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }

    /// <summary>The biggest visible top-level window of the process whose title contains the text, or zero.</summary>
    public static IntPtr FindWindowOf(uint processId, string text)
    {
        IntPtr found = IntPtr.Zero;
        long best = -1;
        EnumWindows((h, l) =>
        {
            uint pid;
            GetWindowThreadProcessId(h, out pid);
            RECT r;
            if (pid == processId && IsWindowVisible(h) && TitleOf(h).Contains(text) && GetWindowRect(h, out r))
            {
                long area = (long)(r.Right - r.Left) * (r.Bottom - r.Top);
                if (area > best) { best = area; found = h; }
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }

    /// <summary>One attempt to make the window the foreground window.</summary>
    public static void Activate(IntPtr hWnd)
    {
        uint me = GetCurrentThreadId();
        uint fg = GetWindowThreadProcessId(GetForegroundWindow(), IntPtr.Zero);
        bool attached = fg != 0 && fg != me && AttachThreadInput(me, fg, true);
        try
        {
            if (IsIconic(hWnd)) ShowWindow(hWnd, 9); // SW_RESTORE
            BringWindowToTop(hWnd);
            SetForegroundWindow(hWnd);
        }
        finally
        {
            if (attached) AttachThreadInput(me, fg, false);
        }
    }

    static INPUT Key(ushort vk, bool up)
    {
        uint flags = up ? KEYEVENTF_KEYUP : 0;
        if (vk == VK_LWIN) flags |= KEYEVENTF_EXTENDEDKEY;
        var input = new INPUT { type = INPUT_KEYBOARD };
        input.u.ki = new KEYBDINPUT
        {
            wVk = vk, wScan = (ushort)MapVirtualKey(vk, 0), dwFlags = flags,
            dwExtraInfo = vk == VK_MASK ? IntPtr.Zero : TEST_KEY_TAG,
        };
        return input;
    }

    /// <summary>Sends key events; false if Windows didn't take all of them.</summary>
    public static bool Send(params INPUT[] inputs)
    {
        return SendInput((uint)inputs.Length, inputs, InputSize()) == inputs.Length;
    }

    public static bool Press(ushort vk) { return Send(Key(vk, false)); }
    public static bool Release(ushort vk) { return Send(Key(vk, true)); }
    public static bool Tap(ushort vk) { return Send(Key(vk, false), Key(vk, true)); }
}
'@

# Key names to virtual-key codes, in the order given.
$vks = @()
foreach ($name in ($Keys -split '\+' | ForEach-Object { $_.Trim() } | Where-Object { $_ })) {
    $vk = switch -Regex ($name) {
        '^(ctrl|control)$' { [UtterE2eKeys]::VK_LCONTROL; break }
        '^win$'            { [UtterE2eKeys]::VK_LWIN; break }
        '^alt$'            { [UtterE2eKeys]::VK_LMENU; break }
        '^shift$'          { [UtterE2eKeys]::VK_LSHIFT; break }
        '^space$'          { 0x20; break }
        '^esc(ape)?$'      { 0x1B; break }
        '^f([1-9]|1[0-9]|2[0-4])$' { 0x6F + [int]$name.Substring(1); break }
        '^[a-z0-9]$'       { [int][char]$name.ToUpperInvariant(); break }
        default            { $null }
    }
    if ($null -eq $vk) {
        [Console]::Error.WriteLine("Unknown key name `"$name`" in -Keys `"$Keys`".")
        exit 2
    }
    $vks += [uint16]$vk
}
if ($vks.Count -eq 0) {
    [Console]::Error.WriteLine('-Keys names no keys.')
    exit 2
}
# Releasing Win alone opens Start, and Alt alone moves focus to a menu bar: tap the mask key first.
$needsMask = ($vks -contains [UtterE2eKeys]::VK_LWIN) -or ($vks -contains [UtterE2eKeys]::VK_LMENU)

if ($ExpectTitle -and $ProcessId) {
    $window = [UtterE2eKeys]::FindWindowOf([uint32]$ProcessId, $ExpectTitle)
    if ($window -ne [IntPtr]::Zero -and [UtterE2eKeys]::GetForegroundWindow() -ne $window) {
        [UtterE2eKeys]::Activate($window)
        Start-Sleep -Milliseconds 300
    }
    if ($window -eq [IntPtr]::Zero -or [UtterE2eKeys]::GetForegroundWindow() -ne $window) {
        $title = [UtterE2eKeys]::ForegroundTitle()
        [Console]::Error.WriteLine("Not pressing the keys: the foreground window is `"$title`", not process $ProcessId's `"$ExpectTitle`" window.")
        exit 3
    }
}
elseif ($ExpectTitle) {
    if (-not [UtterE2eKeys]::ForegroundTitle().Contains($ExpectTitle)) {
        $window = [UtterE2eKeys]::FindWindowContaining($ExpectTitle)
        if ($window -ne [IntPtr]::Zero) {
            [UtterE2eKeys]::Activate($window)
            Start-Sleep -Milliseconds 300
        }
    }
    $title = [UtterE2eKeys]::ForegroundTitle()
    if (-not $title.Contains($ExpectTitle)) {
        [Console]::Error.WriteLine("Not pressing the hotkey: the foreground window is `"$title`", not the test window (`"$ExpectTitle`").")
        exit 3
    }
}

# The window the keys are meant for. It is checked again before every key goes down: Utter takes
# the window in front when the last key lands as the place to paste, so a window that comes
# forward between two keys must stop the press.
$expected = if ($ExpectTitle) { [UtterE2eKeys]::GetForegroundWindow() } else { [IntPtr]::Zero }
$ok = $true
$moved = $false
$down = @()
try {
    foreach ($vk in $vks) {
        if ($expected -ne [IntPtr]::Zero -and [UtterE2eKeys]::GetForegroundWindow() -ne $expected) {
            $moved = $true
            break
        }
        $ok = [UtterE2eKeys]::Press($vk) -and $ok
        $down += $vk
        Start-Sleep -Milliseconds 40
    }
    if (-not $moved) { Start-Sleep -Milliseconds $Milliseconds }
    if ($needsMask -and $down.Count) { $ok = [UtterE2eKeys]::Tap([UtterE2eKeys]::VK_MASK) -and $ok }
}
finally {
    # Always release, even if something above failed, so no key is left held down.
    [array]::Reverse($down)
    foreach ($vk in $down) {
        # Windows can refuse a key-up (an elevated window in front): try again rather than leave it held.
        $released = $false
        for ($try = 0; $try -lt 10 -and -not $released; $try++) {
            if ($try) { Start-Sleep -Milliseconds 100 }
            $released = [UtterE2eKeys]::Release($vk)
        }
        if (-not $released) {
            [Console]::Error.WriteLine(("A key (code 0x{0:X2}) may still be held down: press and let go of it by hand." -f $vk))
        }
        $ok = $released -and $ok
    }
}

if ($moved) {
    $title = [UtterE2eKeys]::ForegroundTitle()
    [Console]::Error.WriteLine("Stopped pressing: `"$title`" came to the front part-way through. The shortcut was not completed.")
    exit 3
}

if (-not $ok) {
    [Console]::Error.WriteLine('Windows refused some of the key presses (is an elevated window in front?).')
    exit 4
}
