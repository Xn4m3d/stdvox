//! The few Windows calls the app needs. Nothing here hooks the keyboard or touches another program's memory.

use crate::placement::Rect;
use std::collections::HashMap;
use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, FILETIME, GENERIC_READ, GENERIC_WRITE, GetLastError, GlobalFree, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM,
    POINT, RECT, UNICODE_STRING,
};
use windows_sys::Win32::Globalization::{GetUserDefaultLocaleName, GetUserDefaultUILanguage};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, COLORONCOLOR, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC,
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ReleaseDC, SRCCOPY, SelectObject, SetStretchBltMode, StretchBlt,
};
use windows_sys::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel,
};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceExW, OPEN_EXISTING};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows_sys::Win32::System::Console::{
    AttachConsole, CONSOLE_SCREEN_BUFFER_INFO, COORD, FreeConsole, GetConsoleScreenBufferInfo, GetConsoleTitleW, GetConsoleWindow, INPUT_RECORD,
    INPUT_RECORD_0, KEY_EVENT, KEY_EVENT_RECORD, KEY_EVENT_RECORD_0, ReadConsoleOutputCharacterW, STD_ERROR_HANDLE, SetStdHandle, WriteConsoleInputW,
};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
use windows_sys::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_CHAR, MAPVK_VSC_TO_VK,
    MapVirtualKeyW, SendInput, VK_CONTROL, VK_LBUTTON, VK_LWIN, VK_MENU, VK_OEM_1, VK_OEM_2, VK_OEM_3, VK_OEM_4, VK_OEM_5, VK_OEM_6, VK_OEM_7,
    VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_RETURN, VK_RWIN, VK_SHIFT,
};
use windows_sys::Win32::UI::Shell::{ASSOCF_NONE, ASSOCSTR_FRIENDLYAPPNAME, AssocQueryStringW, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ES_READONLY, EnumWindows, GA_ROOTOWNER, GUITHREADINFO, GWL_EXSTYLE, GWL_STYLE, GetAncestor, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetGUIThreadInfo, GetWindowLongW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, MB_ICONERROR, MB_OK,
    MessageBoxW, SMTO_ABORTIFHUNG, SW_RESTORE, SW_SHOWNORMAL, SendMessageTimeoutW, SetForegroundWindow, SetWindowDisplayAffinity, ShowWindow,
    SwitchToThisWindow, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

/// What the user is looking at.
#[derive(Clone, Copy, PartialEq)]
pub struct Foreground {
    pub window: isize,
    pub fullscreen: bool,
    pub terminal: bool,
}

pub fn foreground() -> Option<Foreground> {
    // SAFETY: no argument; a null answer is checked.
    let window = unsafe { GetForegroundWindow() };
    if window.is_null() {
        return None;
    }
    Some(Foreground {
        window: window as isize,
        fullscreen: program_frame(window).is_some_and(|frame| Some(frame) == screen_of(window)),
        terminal: is_terminal(window as isize),
    })
}

/// One that says which of its tabs is in front. The others are known by what runs inside.
pub fn is_terminal(window: isize) -> bool {
    ["CASCADIA_HOSTING_WINDOW_CLASS", "ConsoleWindowClass"].contains(&class_of(window).as_str())
}

/// Another terminal: a line break is Enter there too.
pub fn is_other_terminal(window: isize) -> bool {
    const PROGRAMS: [&str; 12] = [
        "mintty.exe",
        "wezterm-gui.exe",
        "alacritty.exe",
        "putty.exe",
        "kitty.exe",
        "ConEmu.exe",
        "ConEmu64.exe",
        "MobaXterm.exe",
        "Tabby.exe",
        "Hyper.exe",
        "warp.exe",
        "rio.exe",
    ];
    let owner = process_of(window);
    all_processes()
        .iter()
        .any(|(pid, _, name)| *pid == owner && PROGRAMS.iter().any(|p| p.eq_ignore_ascii_case(name)))
}

/// Title of a window. For a terminal, the one of its active tab.
pub fn title(window: isize) -> String {
    let mut title = [0u16; 512];
    // SAFETY: the length given is the one of the buffer.
    let len = unsafe { GetWindowTextW(window as HWND, title.as_mut_ptr(), title.len() as i32) }.max(0) as usize;
    String::from_utf16_lossy(&title[..len])
}

/// For each screen, whether a full-screen program covers it, even if the user has just clicked elsewhere.
pub fn taken(screens: &[Rect]) -> Vec<bool> {
    unsafe extern "system" fn collect(window: HWND, frames: LPARAM) -> i32 {
        if let Some(frame) = program_frame(window) {
            // SAFETY: `frames` is the vector passed to EnumWindows below, which outlives the enumeration.
            unsafe { (*(frames as *mut Vec<Rect>)).push(frame) };
        }
        1
    }
    // Front to back.
    let mut frames: Vec<Rect> = Vec::new();
    // SAFETY: the callback only runs during this call.
    unsafe { EnumWindows(Some(collect), &raw mut frames as LPARAM) };
    screens.iter().map(|screen| covered(*screen, &frames)).collect()
}

/// The first window, from the front, that fills most of the screen decides: a maximised browser may hide a game.
fn covered(screen: Rect, frames: &[Rect]) -> bool {
    let area = |r: &Rect| {
        let w = (r.x + r.w).min(screen.x + screen.w) - r.x.max(screen.x);
        let h = (r.y + r.h).min(screen.y + screen.h) - r.y.max(screen.y);
        i64::from(w.max(0)) * i64::from(h.max(0))
    };
    frames.iter().find(|f| area(f) * 10 >= area(&screen) * 8).is_some_and(|f| *f == screen)
}

pub fn class_of(window: isize) -> String {
    class_name(window as HWND)
}

fn class_name(window: HWND) -> String {
    let mut class = [0u16; 64];
    // SAFETY: the length given is the one of the buffer.
    let len = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) }.max(0) as usize;
    String::from_utf16_lossy(&class[..len])
}

fn to_rect(r: RECT) -> Rect {
    Rect {
        x: r.left,
        y: r.top,
        w: r.right - r.left,
        h: r.bottom - r.top,
    }
}

fn screen_of(window: HWND) -> Option<Rect> {
    // SAFETY: plain queries; a stale handle makes them return 0, which is checked.
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        (GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut info) != 0).then(|| to_rect(info.rcMonitor))
    }
}

/// Frame of a visible program window. Leaves out what covers a screen without being a program: the desktop, the Start
/// menu, and the invisible layers of NVIDIA or Discord.
fn program_frame(window: HWND) -> Option<Rect> {
    const LAYERS: u32 = WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW;
    const SHELL: [&str; 6] = [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "Windows.UI.Core.CoreWindow",
        "XamlExplorerHostIslandWindow",
    ];
    // SAFETY: plain queries on a window handle, writing to locals of the size given.
    let frame = unsafe {
        if IsWindowVisible(window) == 0 || IsIconic(window) != 0 || GetWindowLongW(window, GWL_EXSTYLE) as u32 & LAYERS != 0 {
            return None;
        }
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), size_of::<u32>() as u32);
        let mut frame: RECT = std::mem::zeroed();
        if cloaked != 0 || GetWindowRect(window, &mut frame) == 0 {
            return None;
        }
        to_rect(frame)
    };
    (!SHELL.contains(&class_name(window).as_str())).then_some(frame)
}

pub fn process_name(pid: u32) -> Option<String> {
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    // SAFETY: `len` holds the size of the buffer, and the handle is closed on every path.
    let ok = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        ok
    };
    (ok != 0).then(|| {
        String::from_utf16_lossy(&path[..len as usize])
            .rsplit('\\')
            .next()
            .unwrap_or("")
            .to_owned()
    })
}

/// The console another process runs in. Reads its visible screen and types into it, without giving it the focus.
pub struct Console {
    input: HANDLE,
    output: HANDLE,
}

impl Console {
    pub fn attach(pid: u32) -> Option<Self> {
        let open = |name: &str| {
            let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
            let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
            // SAFETY: the name is null-terminated and outlives the call.
            unsafe {
                CreateFileW(
                    name.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    share,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    std::ptr::null_mut(),
                )
            }
        };
        // SAFETY: no pointer involved.
        unsafe {
            FreeConsole();
            if AttachConsole(pid) == 0 {
                return None;
            }
        }
        let console = Self {
            input: open("CONIN$"),
            output: open("CONOUT$"),
        };
        (console.input != INVALID_HANDLE_VALUE && console.output != INVALID_HANDLE_VALUE).then_some(console)
    }

    /// Visible lines, and the cursor as (column, line).
    pub fn screen(&self) -> Option<(Vec<String>, (usize, usize))> {
        // SAFETY: the buffer is as long as the length given with it.
        unsafe {
            let mut info: CONSOLE_SCREEN_BUFFER_INFO = std::mem::zeroed();
            if GetConsoleScreenBufferInfo(self.output, &mut info) == 0 {
                return None;
            }
            let mut buffer = vec![0u16; usize::try_from(info.dwSize.X).ok()?];
            let mut lines = Vec::new();
            for y in info.srWindow.Top..=info.srWindow.Bottom {
                let mut read = 0;
                if ReadConsoleOutputCharacterW(self.output, buffer.as_mut_ptr(), buffer.len() as u32, COORD { X: 0, Y: y }, &mut read) == 0 {
                    return None;
                }
                lines.push(String::from_utf16_lossy(&buffer[..read as usize]).trim_end().to_owned());
            }
            let cursor = info.dwCursorPosition;
            Some((
                lines,
                (
                    usize::try_from(cursor.X).ok()?,
                    usize::try_from(cursor.Y - info.srWindow.Top).unwrap_or(usize::MAX),
                ),
            ))
        }
    }

    pub fn write(&self, text: &str) -> bool {
        let key = |unit: u16, down: i32| INPUT_RECORD {
            EventType: KEY_EVENT as u16,
            Event: INPUT_RECORD_0 {
                KeyEvent: KEY_EVENT_RECORD {
                    bKeyDown: down,
                    wRepeatCount: 1,
                    wVirtualKeyCode: if unit == 13 { 13 } else { 0 },
                    wVirtualScanCode: if unit == 13 { 28 } else { 0 },
                    uChar: KEY_EVENT_RECORD_0 { UnicodeChar: unit },
                    dwControlKeyState: 0,
                },
            },
        };
        let records: Vec<INPUT_RECORD> = text.encode_utf16().flat_map(|u| [key(u, 1), key(u, 0)]).collect();
        let mut rest = &records[..];
        while !rest.is_empty() {
            let mut written = 0;
            let batch = &rest[..rest.len().min(512)];
            // SAFETY: the pointer and count describe the slice.
            if unsafe { WriteConsoleInputW(self.input, batch.as_ptr(), batch.len() as u32, &mut written) } == 0 || written == 0 {
                return false;
            }
            rest = &rest[written as usize..];
        }
        true
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        // SAFETY: both handles belong to this value.
        unsafe {
            CloseHandle(self.input);
            CloseHandle(self.output);
            FreeConsole();
        }
    }
}

/// The keys that change place with the keyboard, by the name the shortcuts give them.
const PRINTED: [(u16, &str); 11] = [
    (VK_OEM_1, "Semicolon"),
    (VK_OEM_PLUS, "Equal"),
    (VK_OEM_COMMA, "Comma"),
    (VK_OEM_MINUS, "Minus"),
    (VK_OEM_PERIOD, "Period"),
    (VK_OEM_2, "Slash"),
    (VK_OEM_3, "Backquote"),
    (VK_OEM_4, "BracketLeft"),
    (VK_OEM_5, "Backslash"),
    (VK_OEM_6, "BracketRight"),
    (VK_OEM_7, "Quote"),
];

/// Name of the key left of the 1, whatever is printed on it.
pub fn corner_key() -> &'static str {
    // SAFETY: translates a number.
    let key = unsafe { MapVirtualKeyW(0x29, MAPVK_VSC_TO_VK) };
    PRINTED.iter().find(|(k, _)| u32::from(*k) == key).map_or("Backquote", |(_, name)| name)
}

/// What this keyboard has on those keys.
pub fn printed() -> Vec<(&'static str, String)> {
    let on = |key: u16| {
        // SAFETY: translates a number. The high bit tells a dead key.
        char::from_u32(unsafe { MapVirtualKeyW(u32::from(key), MAPVK_VK_TO_CHAR) } & 0xFFFF).filter(|c| !c.is_control())
    };
    PRINTED.iter().filter_map(|(key, name)| Some((*name, on(*key)?.to_string()))).collect()
}

/// Window and title of the terminal a process runs in. Windows Terminal owns the hidden window of each of its consoles.
pub fn terminal_of(pid: u32) -> Option<(isize, String)> {
    let mut title = [0u16; 512];
    // SAFETY: the length given is the one of the buffer; null windows are checked.
    unsafe {
        FreeConsole();
        if AttachConsole(pid) == 0 {
            return None;
        }
        let len = GetConsoleTitleW(title.as_mut_ptr(), title.len() as u32) as usize;
        let window = GetAncestor(GetConsoleWindow(), GA_ROOTOWNER);
        FreeConsole();
        (!window.is_null() && IsWindowVisible(window) != 0).then(|| (window as isize, String::from_utf16_lossy(&title[..len.min(title.len())])))
    }
}

/// Allowed by Windows because the user has just clicked in this app.
pub fn bring_to_front(window: isize) -> bool {
    let window = window as HWND;
    // SAFETY: a stale handle makes these calls fail, nothing else.
    unsafe {
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        }
        // Windows may refuse the first call: the click was received by the web view, which is another process.
        if SetForegroundWindow(window) == 0 {
            SwitchToThisWindow(window, 1);
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        GetForegroundWindow() == window
    }
}

pub fn processes(name: &str) -> Vec<u32> {
    let named = |(pid, _, program): (u32, u32, String)| program.eq_ignore_ascii_case(name).then_some(pid);
    all_processes().into_iter().filter_map(named).collect()
}

/// The process that started each one, 0 for the Explorer, which starts everything and holds nothing.
pub fn parents() -> HashMap<u32, u32> {
    let all = all_processes();
    let explorers: Vec<u32> = all.iter().filter(|p| p.2.eq_ignore_ascii_case("explorer.exe")).map(|p| p.0).collect();
    all.into_iter().map(|p| (p.0, if explorers.contains(&p.1) { 0 } else { p.1 })).collect()
}

/// Whether this process was started by that one, directly or not. `None` when one of those between them has ended, as
/// happens in Git Bash: nothing links them any more.
pub fn runs_inside(pid: u32, owner: u32, parents: &HashMap<u32, u32>) -> Option<bool> {
    let mut at = pid;
    for _ in 0..32 {
        let parent = *parents.get(&at)?;
        if parent == 0 || parent == at {
            return Some(false);
        }
        // Windows gives the numbers of ended processes to new ones: a parent is always older than its child.
        if !parents.contains_key(&parent) || started(parent) > started(at) {
            return None;
        }
        if parent == owner {
            return Some(true);
        }
        at = parent;
    }
    Some(false)
}

/// When a process started, 0 when Windows does not say.
fn started(pid: u32) -> u64 {
    // SAFETY: the handle is closed, and the four times are filled or left at zero.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return 0;
        }
        let mut times: [FILETIME; 4] = std::mem::zeroed();
        let [from, to, kernel, user] = &mut times;
        GetProcessTimes(process, from, to, kernel, user);
        CloseHandle(process);
        u64::from(times[0].dwHighDateTime) << 32 | u64::from(times[0].dwLowDateTime)
    }
}

/// Its number, the one of the process that started it, and its name.
fn all_processes() -> Vec<(u32, u32, String)> {
    let mut found = Vec::new();
    // SAFETY: the structure carries its size, and the handle is closed.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return found;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry);
        while more != 0 {
            let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            found.push((entry.th32ProcessID, entry.th32ParentProcessID, name));
            more = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    found
}

pub fn command_line(pid: u32) -> Option<String> {
    // A UNICODE_STRING followed by its characters; u64 keeps it aligned.
    let mut buffer = vec![0u64; 8192];
    let mut used = 0;
    // SAFETY: the size given is the one of the buffer, and the string it describes is checked to be inside it.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let size = (buffer.len() * 8) as u32;
        let status = NtQueryInformationProcess(process, ProcessCommandLineInformation, buffer.as_mut_ptr().cast(), size, &mut used);
        CloseHandle(process);
        if status < 0 {
            return None;
        }
        let text = &*buffer.as_ptr().cast::<UNICODE_STRING>();
        let offset = (text.Buffer as usize).checked_sub(buffer.as_ptr() as usize)?;
        if offset + usize::from(text.Length) > buffer.len() * 8 {
            return None;
        }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(
            text.Buffer,
            usize::from(text.Length) / 2,
        )))
    }
}

/// Position of the mouse, unless the left button is held: dragging a window past the edge is not a request.
pub fn free_cursor() -> Option<(i32, i32)> {
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: writes to a local.
    unsafe { (GetAsyncKeyState(i32::from(VK_LBUTTON)) >= 0 && GetCursorPos(&mut at) != 0).then_some((at.x, at.y)) }
}

/// Keeps a window out of every screen capture, so that `behind` really sees what is behind it, or puts it back.
pub fn hide_from_captures(window: isize, hide: bool) -> bool {
    // SAFETY: a stale handle makes the call fail, nothing else.
    unsafe { SetWindowDisplayAffinity(window as HWND, if hide { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) != 0 }
}

/// Picture of a part of the screen at half size: width, height, then BGRA rows from the top.
pub fn behind(area: Rect) -> Option<Vec<u8>> {
    let (w, h) = (area.w / 2, area.h / 2);
    let mut picture = Vec::new();
    picture.extend((w as u32).to_le_bytes());
    picture.extend((h as u32).to_le_bytes());
    // SAFETY: every object is released, and the pixels are copied while the bitmap that owns them is alive.
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let memory = CreateCompatibleDC(screen);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        // Negative: rows from the top.
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut pixels = std::ptr::null_mut();
        let bitmap = CreateDIBSection(memory, &info, DIB_RGB_COLORS, &mut pixels, std::ptr::null_mut(), 0);
        let mut ok = false;
        if !bitmap.is_null() && !pixels.is_null() {
            let previous = SelectObject(memory, bitmap);
            SetStretchBltMode(memory, COLORONCOLOR);
            ok = StretchBlt(memory, 0, 0, w, h, screen, area.x, area.y, area.w, area.h, SRCCOPY) != 0;
            GdiFlush();
            if ok {
                picture.extend_from_slice(std::slice::from_raw_parts(pixels.cast::<u8>(), (w * h * 4) as usize));
            }
            SelectObject(memory, previous);
        }
        DeleteObject(bitmap);
        DeleteDC(memory);
        ReleaseDC(std::ptr::null_mut(), screen);
        ok.then_some(picture)
    }
}

fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Whether Windows itself is shown in French.
pub fn shows_french() -> bool {
    // SAFETY: reads a number.
    unsafe { GetUserDefaultUILanguage() & 0x3ff == 0x0c }
}

/// The language of the user according to the regional settings, like "fr", which may not be the one of the menus.
pub fn language() -> String {
    let mut name = [0u16; 85];
    // SAFETY: the pointer and length describe the array.
    let len = unsafe { GetUserDefaultLocaleName(name.as_mut_ptr(), name.len() as i32) };
    let name = String::from_utf16_lossy(&name[..(len.max(1) - 1) as usize]);
    name.split('-').next().filter(|l| !l.is_empty()).unwrap_or("en").to_owned()
}

/// Whether a library of Windows or of a driver is there.
/// The process a window belongs to; 0 when it is gone.
pub fn process_of(window: isize) -> u32 {
    let mut pid = 0;
    // SAFETY: a stale window gives 0.
    unsafe { GetWindowThreadProcessId(window as HWND, &mut pid) };
    pid
}

/// Whether Windows protects this process from this app: it runs as administrator, and this app does not.
pub fn is_above(pid: u32) -> bool {
    // SAFETY: the handles are closed, and the buffer is as large as it says and aligned for what it holds.
    unsafe {
        let level = |process: HANDLE| -> Result<u32, u32> {
            let mut token = std::ptr::null_mut();
            if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
                return Err(GetLastError());
            }
            let mut label = [0u64; 16];
            let mut len = 0;
            let ok = GetTokenInformation(
                token,
                TokenIntegrityLevel,
                label.as_mut_ptr().cast(),
                size_of_val(&label) as u32,
                &mut len,
            );
            CloseHandle(token);
            if ok == 0 {
                return Err(0);
            }
            let sid = (*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
            let count = u32::from(*GetSidSubAuthorityCount(sid));
            Ok(*GetSidSubAuthority(sid, count.saturating_sub(1)))
        };
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            // One that has ended is not above.
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let theirs = level(process);
        CloseHandle(process);
        match (theirs, level(GetCurrentProcess())) {
            (Ok(theirs), Ok(ours)) => theirs > ours,
            (Err(e), _) => e == ERROR_ACCESS_DENIED,
            _ => false,
        }
    }
}

/// Whether an app of this PC opens the links that start with this.
pub fn opens_links(scheme: &str) -> bool {
    let (scheme, mut name, mut len) = (wide(scheme), [0u16; 260], 260);
    // SAFETY: the text ends with a zero, and the length is the one of the buffer.
    unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_FRIENDLYAPPNAME,
            scheme.as_ptr(),
            std::ptr::null(),
            name.as_mut_ptr(),
            &mut len,
        ) == 0
            && len > 1
    }
}

pub fn open_link(link: &str) -> bool {
    let (open, link) = (wide("open"), wide(link));
    // SAFETY: the texts end with a zero. Above 32 means that it worked.
    unsafe {
        let _ = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        ShellExecuteW(
            std::ptr::null_mut(),
            open.as_ptr(),
            link.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        ) as isize
            > 32
    }
}

/// If this process crashes, Windows shows nothing.
pub fn die_quietly() {
    // SAFETY: no pointer.
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
}

pub fn has_library(name: &str) -> bool {
    let name = wide(name);
    // SAFETY: the name ends with a zero, and only the system folder is searched.
    !unsafe { LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) }.is_null()
}

/// For what goes wrong before the app has anything to show.
pub fn message(text: &str) {
    let (text, title) = (wide(text), wide("Saywhere"));
    // SAFETY: both texts end with a zero and live until the box is closed.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR) };
}

/// Bytes the user can still write on the disk of this folder.
pub fn free_space(folder: &std::path::Path) -> Option<u64> {
    let mut free = 0;
    // SAFETY: a null-terminated path and one number to fill.
    let done = unsafe { GetDiskFreeSpaceExW(wide(folder).as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (done != 0).then_some(free)
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// The name of the product: the uninstaller removes the value that bears it.
const RUN_NAME: &str = "Saywhere";

fn startup_command() -> Option<String> {
    Some(format!("\"{}\"", std::env::current_exe().ok()?.display()))
}

/// Whether Windows starts this very program when the user logs in.
pub fn startup() -> bool {
    let mut value = [0u16; 1024];
    let mut size = size_of_val(&value) as u32;
    // SAFETY: null-terminated names, and a buffer given with its size in bytes.
    let done = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN).as_ptr(),
            wide(RUN_NAME).as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            value.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let end = value.iter().position(|c| *c == 0).unwrap_or(value.len());
    done == 0 && startup_command().is_some_and(|c| c == String::from_utf16_lossy(&value[..end]))
}

pub fn set_startup(on: bool) -> Option<()> {
    if on {
        let command = wide(startup_command()?);
        // SAFETY: null-terminated names, and a value given with its size in bytes.
        let done = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                wide(RUN).as_ptr(),
                wide(RUN_NAME).as_ptr(),
                REG_SZ,
                command.as_ptr().cast(),
                size_of_val(command.as_slice()) as u32,
            )
        };
        return (done == 0).then_some(());
    }
    // SAFETY: null-terminated names. A value that is not there is what is wanted.
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide(RUN_NAME).as_ptr()) };
    (!startup()).then_some(())
}

/// A program without a console has nowhere to write: what it reports goes to this file.
pub fn log_to(file: std::fs::File) {
    use std::os::windows::io::IntoRawHandle;
    // SAFETY: the handle is given away and stays open until the end of the program.
    unsafe { SetStdHandle(STD_ERROR_HANDLE, file.into_raw_handle()) };
}

/// Waits until the user has let go of the modifier keys: held, they would turn the text into shortcuts.
pub fn keys_let_go() -> bool {
    let held = || {
        // SAFETY: reads the state of a key.
        [VK_MENU, VK_CONTROL, VK_SHIFT, VK_LWIN, VK_RWIN]
            .iter()
            .any(|k| unsafe { GetAsyncKeyState(i32::from(*k)) } < 0)
    };
    let started = std::time::Instant::now();
    while held() {
        if started.elapsed().as_secs() >= 3 {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    true
}

/// The text area of the Windows 11 Notepad that has the cursor. Keys that come fast get mixed up in it: it repeats
/// some letters and loses others, whichever program sends them.
fn notepad_area(window: isize) -> Option<HWND> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        // SAFETY: numbers and null handles.
        ..unsafe { std::mem::zeroed() }
    };
    // SAFETY: the structure gives its own size; no process number is asked for.
    let known = unsafe { GetGUIThreadInfo(GetWindowThreadProcessId(window as HWND, std::ptr::null_mut()), &mut info) } != 0;
    let area = info.hwndFocus;
    (known && !area.is_null() && class_name(area) == "RichEditD2DPT").then_some(area)
}

/// Puts the text where the cursor is, in one go, as a paste would. Undo works.
fn insert(area: HWND, text: &str) -> bool {
    const EM_REPLACESEL: u32 = 0x00C2;
    // This message would write even where the user cannot.
    // SAFETY: reads a number.
    if unsafe { GetWindowLongW(area, GWL_STYLE) } & ES_READONLY != 0 {
        return false;
    }
    let text = wide(text.replace('\n', "\r"));
    // SAFETY: Windows copies the text, which ends with a zero, for the other program.
    unsafe {
        SendMessageTimeoutW(
            area,
            EM_REPLACESEL,
            1,
            text.as_ptr() as LPARAM,
            SMTO_ABORTIFHUNG,
            3000,
            std::ptr::null_mut(),
        ) != 0
    }
}

/// Types into a window, only while it stays the active one and `ready` agrees.
pub fn type_in_window(window: isize, text: &str, ready: impl Fn() -> bool) -> bool {
    if !keys_let_go() {
        return false;
    }
    if let Some(area) = notepad_area(window) {
        return foreground().is_some_and(|f| f.window == window) && ready() && insert(area, text);
    }
    let key = |code: u16, unit: u16, flags: u32| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: code,
                wScan: unit,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let send = |part: &[INPUT]| {
        foreground().is_some_and(|f| f.window == window)
            && ready()
            // SAFETY: the pointer, count and size describe the slice.
            && unsafe { SendInput(part.len() as u32, part.as_ptr(), size_of::<INPUT>() as i32) } == part.len() as u32
    };
    // Enter alone sends the message in most chats. In one piece: Shift must not stay down.
    let new_line = [
        key(VK_SHIFT, 0, 0),
        key(VK_RETURN, 0, 0),
        key(VK_RETURN, 0, KEYEVENTF_KEYUP),
        key(VK_SHIFT, 0, KEYEVENTF_KEYUP),
    ];
    text.split('\n').enumerate().all(|(i, line)| {
        let typed = |u| [key(0, u, KEYEVENTF_UNICODE), key(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)];
        let inputs: Vec<INPUT> = line.encode_utf16().flat_map(typed).collect();
        (i == 0 || send(&new_line)) && inputs.chunks(64).all(send)
    })
}

/// What was dictated stays on this PC: Windows must not keep it in its clipboard history, nor send it to other devices.
/// The third name is for the other clipboard tools that respect it.
///
/// # Safety
/// The clipboard is open, and belongs to this app.
unsafe fn keep_private() {
    for name in [
        "CanIncludeInClipboardHistory",
        "CanUploadToCloudClipboard",
        "ExcludeClipboardContentFromMonitorProcessing",
    ] {
        let name = wide(name);
        // SAFETY: the name ends with a zero; a block filled with zeros says no. It belongs to Windows once given.
        unsafe {
            let no = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, size_of::<u32>());
            if !no.is_null() && SetClipboardData(RegisterClipboardFormatW(name.as_ptr()), no).is_null() {
                GlobalFree(no);
            }
        }
    }
}

/// Puts a text in the clipboard, as Ctrl + C would.
pub fn copy(owner: isize, text: &str) -> bool {
    const CF_UNICODETEXT: u32 = 13;
    let text = wide(text.replace('\n', "\r\n"));
    // Another program may hold it for an instant.
    // SAFETY: a stale window makes the call fail.
    let open = (0..10).any(|_| unsafe { OpenClipboard(owner as HWND) } != 0 || {
        std::thread::sleep(std::time::Duration::from_millis(10));
        false
    });
    if !open {
        return false;
    }
    // SAFETY: the block is large enough for the text and its final zero. It belongs to Windows once given, to us before.
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, size_of_val(text.as_slice()));
        let memory = if block.is_null() { std::ptr::null_mut() } else { GlobalLock(block) };
        let mut done = false;
        if !memory.is_null() {
            std::ptr::copy_nonoverlapping(text.as_ptr(), memory.cast(), text.len());
            GlobalUnlock(block);
            done = EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT, block).is_null();
            keep_private();
        }
        if !done && !block.is_null() {
            GlobalFree(block);
        }
        CloseClipboard();
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        x: 0,
        y: 0,
        w: 2560,
        h: 1440,
    };
    const OTHER: Rect = Rect {
        x: 2560,
        y: 0,
        w: 2560,
        h: 1440,
    };
    const MAXIMISED: Rect = Rect {
        x: -8,
        y: -8,
        w: 2576,
        h: 1408,
    };
    const SMALL: Rect = Rect {
        x: 600,
        y: 300,
        w: 900,
        h: 700,
    };

    /// `SAYWHERE_WINDOW` is the number of an empty window in front, whose content is read afterwards.
    #[test]
    #[ignore = "types into a real window"]
    fn types_into_a_real_window() {
        let window = std::env::var("SAYWHERE_WINDOW").unwrap().parse().unwrap();
        assert!(type_in_window(window, &std::env::var("SAYWHERE_TEXT").unwrap(), || true));
    }

    #[test]
    fn a_full_screen_program_takes_its_screen_only() {
        assert!(covered(SCREEN, &[SMALL, SCREEN]), "a small window above a game changes nothing");
        assert!(!covered(OTHER, &[SMALL, SCREEN]));
        assert!(!covered(SCREEN, &[MAXIMISED, SCREEN]), "the game is hidden");
        assert!(!covered(SCREEN, &[MAXIMISED, SMALL]) && !covered(SCREEN, &[]));
    }

    #[test]
    fn a_process_runs_inside_those_that_started_it() {
        let parents = parents();
        let me = std::process::id();
        let mother = parents[&me];
        assert_eq!(runs_inside(me, mother, &parents), Some(true));
        assert!(runs_inside(mother, me, &parents) != Some(true) && runs_inside(me, me, &parents) != Some(true));
        let broken = HashMap::from([(me, 4_000_000_001)]);
        assert_eq!(runs_inside(me, mother, &broken), None, "the one between them has ended");
    }

    /// `SAYWHERE_WINDOW=<handle>`, from a program that is not an administrator, over the window of one.
    #[test]
    #[ignore = "looks at a real window"]
    fn sees_what_windows_protects() {
        let window = std::env::var("SAYWHERE_WINDOW").unwrap().parse().unwrap();
        let key = unsafe { GetAsyncKeyState(i32::from(VK_SHIFT)) } < 0;
        println!(
            "above: {}, itself: {}, shift seen down: {key}",
            is_above(process_of(window)),
            is_above(std::process::id())
        );
    }
}
