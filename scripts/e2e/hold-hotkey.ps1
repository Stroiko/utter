# Holds Utter's dictation hotkey like a person would: Ctrl down, Left Win down, wait, release both.
# The keys are sent with SendInput, so only an Utter started in test mode (UTTER_TEST_AUDIO set)
# reacts to them; a normal Utter ignores injected key presses.
#
# -ExpectTitle: refuse to press anything unless the foreground window's title contains this text.
# If another window is in front, one attempt is made to bring the expected window forward; if
# that doesn't work the script exits with code 3 without sending a single key, so a paste can
# never land in whatever window the person has focused.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File hold-hotkey.ps1 [-Milliseconds 900] [-ExpectTitle <text>]
# Exit codes: 0 pressed and released; 3 wrong foreground window; 4 Windows refused the input.

param(
    [int]$Milliseconds = 900,
    [string]$ExpectTitle = ''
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
    public const ushort VK_LWIN = 0x5B;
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
        input.u.ki = new KEYBDINPUT { wVk = vk, wScan = (ushort)MapVirtualKey(vk, 0), dwFlags = flags };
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

if ($ExpectTitle) {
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

$ok = [UtterE2eKeys]::Press([UtterE2eKeys]::VK_LCONTROL)
Start-Sleep -Milliseconds 40
$ok = [UtterE2eKeys]::Press([UtterE2eKeys]::VK_LWIN) -and $ok
try {
    Start-Sleep -Milliseconds $Milliseconds
    $ok = [UtterE2eKeys]::Tap([UtterE2eKeys]::VK_MASK) -and $ok
}
finally {
    # Always release, even if something above failed, so no key is left held down.
    $ok = [UtterE2eKeys]::Release([UtterE2eKeys]::VK_LWIN) -and $ok
    $ok = [UtterE2eKeys]::Release([UtterE2eKeys]::VK_LCONTROL) -and $ok
}

if (-not $ok) {
    [Console]::Error.WriteLine('Windows refused some of the key presses (is an elevated window in front?).')
    exit 4
}
