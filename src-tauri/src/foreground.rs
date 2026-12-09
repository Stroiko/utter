//! The app the user is typing into.

use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId};

/// File name of the foreground window's process, e.g. `"Code.exe"`.
pub fn foreground_process_name() -> Option<String> {
    process_name_of(unsafe { GetForegroundWindow() }.0 as isize)
}

/// Id of the process that owns window `hwnd` (an HWND as an integer).
pub fn process_id_of(hwnd: isize) -> Option<u32> {
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);
    if hwnd.is_invalid() {
        return None;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

/// File name of the process that owns window `hwnd` (an HWND as an integer).
pub fn process_name_of(hwnd: isize) -> Option<String> {
    process_name_of_pid(process_id_of(hwnd)?)
}

/// File name of process `pid`, e.g. `"Notepad.exe"`.
pub fn process_name_of_pid(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        ok.ok()?;
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit('\\').next().map(str::to_string)
    }
}

/// Title of window `hwnd` (an HWND as an integer), e.g. "Inbox - Gmail - Google Chrome".
pub fn window_title(hwnd: isize) -> Option<String> {
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);
    if hwnd.is_invalid() {
        return None;
    }
    let mut buf = [0u16; 512];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    (len > 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
}
