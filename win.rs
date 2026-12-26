//! Petits accès à Windows partagés : fenêtres ouvertes et programmes derrière.

use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, WPARAM},
        Graphics::Dwm::{
            DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
            DwmSetWindowAttribute,
        },
        System::Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
        },
        UI::WindowsAndMessaging::{
            EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
        },
    },
    core::{BOOL, PWSTR},
};

pub struct Window {
    pub handle: HWND,
    pub pid: u32,
    /// Nom du programme en minuscules, par exemple `spotify.exe`.
    pub exe: String,
}

/// Fenêtres visibles, avec le programme qui les a ouvertes.
pub fn windows() -> Vec<Window> {
    extern "system" fn collect(w: HWND, out: LPARAM) -> BOOL {
        unsafe {
            if IsWindowVisible(w).as_bool() {
                (*(out.0 as *mut Vec<HWND>)).push(w);
            }
        }
        true.into()
    }
    let mut all: Vec<HWND> = vec![];
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&raw mut all as isize));
    }
    let info = |handle| {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(handle, Some(&mut pid)) };
        Some(Window { handle, pid, exe: exe_name(pid)? })
    };
    all.into_iter().filter_map(info).collect()
}

pub fn exe_name(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h);
        ok.ok()?;
        Some(String::from_utf16_lossy(&buf[..n as usize]).rsplit('\\').next()?.to_lowercase())
    }
}

/// Ferme une fenêtre comme le ferait sa croix, et attend la fin du programme.
pub fn close(w: &Window) {
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, w.pid);
        let _ = PostMessageW(Some(w.handle), WM_CLOSE, WPARAM(0), LPARAM(0));
        if let Ok(h) = h {
            if WaitForSingleObject(h, 6000).0 != 0 {
                let _ = TerminateProcess(h, 1);
                WaitForSingleObject(h, 2000);
            }
            let _ = CloseHandle(h);
        }
    }
}

/// Lueur dessine ses coins : ceux de Windows 11, et son filet, feraient double emploi.
/// Sans effet avant Windows 11.
pub fn plain_corners(handle: isize) {
    let w = HWND(handle as *mut _);
    let (straight, no_line) = (DWMWCP_DONOTROUND, DWMWA_COLOR_NONE);
    unsafe {
        let _ = DwmSetWindowAttribute(w, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const straight).cast(), 4);
        let _ = DwmSetWindowAttribute(w, DWMWA_BORDER_COLOR, (&raw const no_line).cast(), 4);
    }
}
