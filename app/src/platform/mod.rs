pub mod bar;
pub mod geometry;
pub mod hotkeys;
pub mod overlay;

pub use bar::*;
pub use geometry::*;
pub use hotkeys::*;
pub use overlay::*;

use crate::model::*;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ffi::{c_void, OsString},
    os::windows::ffi::OsStringExt,
    mem::{size_of, zeroed},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{Com::*, LibraryLoader::GetModuleHandleW, Registry::*, Threading::*},
        UI::{Accessibility::*, Controls::{Dialogs::*, WM_MOUSELEAVE}, HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2}, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};

pub(crate) fn wide(value: &str) -> Vec<u16> { value.encode_utf16().chain(Some(0)).collect() }
pub(crate) fn hwnd(id: WindowId) -> HWND { id as HWND }
pub(super) fn id(window: HWND) -> WindowId { window as WindowId }
pub(super) fn rect(bounds: Bounds) -> RECT {
    RECT { left: bounds.x, top: bounds.y, right: bounds.right(), bottom: bounds.bottom() }
}
pub(super) fn bounds(rect: RECT) -> Bounds {
    Bounds { x: rect.left, y: rect.top, width: rect.right - rect.left, height: rect.bottom - rect.top, ..Bounds::default() }
}
pub fn window_title(window: WindowId) -> Option<String> {
    let mut text = [0u16; 1024];
    let length = unsafe { GetWindowTextW(hwnd(window), text.as_mut_ptr(), text.len() as i32) };
    (length > 0).then(|| String::from_utf16_lossy(&text[..length as usize]))
}
pub fn cursor() -> (i32, i32) {
    let mut point = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut point); }
    (point.x, point.y)
}
pub enum FileDialog { Executable, ImportSettings, ExportSettings }

pub fn choose_file(kind: FileDialog) -> Result<Option<PathBuf>, String> {
    let (title, filter, extension, name, save) = match kind {
        FileDialog::Executable => ("Choose an application", "Windows applications (*.exe)\0*.exe\0", "exe", "", false),
        FileDialog::ImportSettings => ("Import Window Weave settings", "JSON backups (*.json)\0*.json\0", "json", "", false),
        FileDialog::ExportSettings => ("Export Window Weave settings", "JSON backups (*.json)\0*.json\0", "json", "", true),
    };
    let (title, filter, extension) = (wide(title), wide(filter), wide(extension));
    let mut file = vec![0u16; 32_768];
    let default_name = save.then(crate::backup::suggested_name);
    let name = default_name.as_deref().unwrap_or(name);
    for (slot, unit) in file.iter_mut().zip(name.encode_utf16()) { *slot = unit; }
    unsafe {
        let mut dialog: OPENFILENAMEW = zeroed();
        dialog.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        dialog.hwndOwner = GetActiveWindow();
        dialog.lpstrTitle = title.as_ptr();
        dialog.lpstrFilter = filter.as_ptr();
        dialog.nFilterIndex = 1;
        dialog.lpstrFile = file.as_mut_ptr();
        dialog.nMaxFile = file.len() as u32;
        dialog.lpstrDefExt = extension.as_ptr();
        dialog.Flags = OFN_EXPLORER | OFN_ENABLESIZING | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST |
            if save { 0 } else { OFN_FILEMUSTEXIST };
        let success = if save { GetSaveFileNameW(&mut dialog) } else { GetOpenFileNameW(&mut dialog) };
        if success == 0 {
            let error = CommDlgExtendedError();
            return if error == 0 { Ok(None) } else { Err(format!("Windows could not open the file dialog (error {error}).")) };
        }
    }
    let length = file.iter().position(|unit| *unit == 0).unwrap_or(file.len());
    Ok(Some(PathBuf::from(OsString::from_wide(&file[..length]))))
}

pub fn has_start_menu_entry() -> bool {
    fn find(folder: &Path) -> bool {
        std::fs::read_dir(folder).into_iter().flatten().filter_map(Result::ok).any(|entry| {
            let Ok(kind) = entry.file_type() else { return false; };
            if kind.is_dir() { return find(&entry.path()); }
            matches!(entry.file_name().to_string_lossy().to_ascii_lowercase().as_str(), "window weave.lnk" | "window weave.exe")
        })
    }
    ["APPDATA", "PROGRAMDATA"].into_iter().filter_map(std::env::var_os).any(|base| {
        find(&PathBuf::from(base).join("Microsoft/Windows/Start Menu/Programs"))
    })
}

pub fn pick_window() -> Result<Option<Window>, String> {
    const CANCEL: u32 = WM_APP + 1;
    unsafe extern "system" fn picker_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match message {
            WM_SETCURSOR => { SetCursor(LoadCursorW(null_mut(), IDC_CROSS)); 1 }
            WM_KILLFOCUS | WM_CLOSE => { PostMessageW(window, CANCEL, 0, 0); 0 }
            _ => DefWindowProcW(window, message, wparam, lparam),
        }
    }

    // Capture the click in a transparent window so it cannot activate a control in the target.
    let target = unsafe {
        let previous_focus = GetForegroundWindow();
        let owner = GetActiveWindow();
        let hide_owner = !owner.is_null() && IsWindowVisible(owner) != 0;
        register("WindowWeavePicker", Some(picker_proc));
        let picker = make_window("WindowWeavePicker", WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED, null_mut());
        if picker.is_null() { return Err("Windows could not start the window picker.".into()); }
        if SetLayeredWindowAttributes(picker, 0, 1, LWA_ALPHA) == 0 {
            DestroyWindow(picker);
            return Err("Windows could not start the window picker.".into());
        }
        if hide_owner { ShowWindow(owner, SW_HIDE); }
        SetWindowPos(picker, HWND_TOPMOST, GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN), SWP_SHOWWINDOW);
        SetForegroundWindow(picker);
        SetCursor(LoadCursorW(null_mut(), IDC_CROSS));
        let mut target = None;
        let mut message: MSG = zeroed();
        if GetForegroundWindow() == picker {
            loop {
                let received = GetMessageW(&mut message, null_mut(), 0, 0);
                if received <= 0 {
                    if received == 0 { PostQuitMessage(message.wParam as i32); }
                    break;
                }
                if message.hwnd == picker {
                    match message.message {
                        CANCEL | WM_RBUTTONUP => break,
                        WM_KEYDOWN if message.wParam == VK_ESCAPE as usize => break,
                        WM_LBUTTONUP => {
                            ShowWindow(picker, SW_HIDE);
                            let handle = WindowFromPoint(message.pt);
                            let root = GetAncestor(handle, GA_ROOT);
                            target = Some(state::view(root).map_or(root, |view| hwnd(view.selected)));
                            break;
                        }
                        _ => {}
                    }
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        DestroyWindow(picker);
        if hide_owner { ShowWindow(owner, SW_SHOWNA); }
        if IsWindow(previous_focus) != 0 { SetForegroundWindow(previous_focus); }
        target
    };
    target.map(|target| Inventory::new().read(target, &BTreeMap::new())
        .filter(|window| window.current)
        .ok_or_else(|| "Choose a visible application window.".to_owned())).transpose()
}

pub fn foreground() -> WindowId { unsafe { id(GetForegroundWindow()) } }

pub fn raise_alongside(window: WindowId, previous: WindowId) {
    if !alive(previous) || topmost(window) != topmost(previous) || above_in_stack(window, previous) { return; }
    unsafe {
        let before = GetWindow(hwnd(previous), GW_HWNDPREV);
        let insert_after = if before.is_null() || topmost(id(before)) != topmost(window) {
            HWND_TOP
        } else {
            before
        };
        SetWindowPos(hwnd(window), insert_after, 0, 0, 0, 0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}

pub fn above_in_stack(window: WindowId, previous: WindowId) -> bool {
    if window == previous || !alive(previous) { return true; }
    let mut next = hwnd(window);
    while !next.is_null() {
        if id(next) == previous { return true; }
        next = unsafe { GetWindow(next, GW_HWNDNEXT) };
    }
    false
}

pub fn transition_window(window: WindowId) -> Option<serde_json::Value> {
    if !alive(window) { return None; }
    unsafe {
        let handle = hwnd(window);
        let mut alpha = 0;
        let mut flags = 0;
        let layered_alpha = (GetLayeredWindowAttributes(handle, null_mut(), &mut alpha, &mut flags) != 0
            && flags & LWA_ALPHA != 0).then_some(alpha);
        Some(serde_json::json!({
            "hwnd": window, "visible": IsWindowVisible(handle) != 0, "alpha": layered_alpha,
            "previous_in_z_order": id(GetWindow(handle, GW_HWNDPREV)), "frame": frame(window),
            "outer": outer_frame(window),
        }))
    }
}
pub fn same_window(window: &Window) -> bool {
    let mut pid = 0;
    let thread = unsafe { GetWindowThreadProcessId(hwnd(window.id), &mut pid) };
    thread != 0 && thread == window.thread && pid == window.pid
}
pub fn alive(window: WindowId) -> bool { unsafe { IsWindow(hwnd(window)) != 0 } }
pub fn close(window: WindowId) -> bool { unsafe { PostMessageW(hwnd(window), WM_CLOSE, 0, 0) != 0 } }

fn process_integrity_rid(pid: u32) -> Option<u32> {
    use windows_sys::Win32::Security::{
        GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation,
        TokenIntegrityLevel, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    };
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() { return None; }
        let mut token = null_mut();
        let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
        CloseHandle(process);
        if opened == 0 { return None; }
        let mut needed = 0u32;
        GetTokenInformation(token, TokenIntegrityLevel, null_mut(), 0, &mut needed);
        if needed == 0 { CloseHandle(token); return None; }
        let mut buffer = vec![0u8; needed as usize];
        let fetched = GetTokenInformation(token, TokenIntegrityLevel, buffer.as_mut_ptr().cast(), needed, &mut needed);
        CloseHandle(token);
        if fetched == 0 { return None; }
        let label = &*(buffer.as_ptr() as *const TOKEN_MANDATORY_LABEL);
        let count = *GetSidSubAuthorityCount(label.Label.Sid);
        if count == 0 { return None; }
        Some(*GetSidSubAuthority(label.Label.Sid, (count - 1) as u32))
    }
}

pub fn is_elevated() -> bool {
    process_integrity_rid(unsafe { GetCurrentProcessId() }).is_some_and(|rid| rid >= 0x3000)
}

pub fn window_elevated(pid: u32) -> bool {
    if pid == 0 { return false; }
    let ours = process_integrity_rid(unsafe { GetCurrentProcessId() }).unwrap_or(0x2000);
    process_integrity_rid(pid).is_some_and(|theirs| theirs > ours)
}

pub fn restart_as_admin() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let verb = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let params = wide("--relaunch");
    let status = unsafe {
        ShellExecuteW(null_mut(), verb.as_ptr(), file.as_ptr(), params.as_ptr(), null(), SW_SHOWNORMAL) as isize
    };
    if status <= 32 {
        return Err(if status == 5 {
            "Administrator permission was cancelled.".into()
        } else {
            format!("Could not restart as Administrator (code {status}).")
        });
    }
    Ok(())
}

pub fn show_state(window: WindowId, maximized: Option<bool>) {
    unsafe {
        let handle = hwnd(window);
        let iconic = IsIconic(handle) != 0;
        let zoomed = IsZoomed(handle) != 0;
        let command = match maximized {
            Some(true) if iconic || !zoomed => SW_MAXIMIZE,
            Some(false) if iconic => SW_SHOWNOACTIVATE,
            Some(false) if zoomed => SW_RESTORE,
            _ if iconic => SW_RESTORE,
            _ => return,
        };
        ShowWindow(handle, command);
    }
}

unsafe fn activate_foreground(handle: HWND) -> bool {
    if SetForegroundWindow(handle) != 0 { return true; }
    let ours = GetCurrentThreadId();
    let front = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
    if front != 0 && front != ours && AttachThreadInput(ours, front, 1) != 0 {
        let activated = SetForegroundWindow(handle) != 0;
        AttachThreadInput(ours, front, 0);
        return activated;
    }
    false
}

pub fn select_after_close(window: WindowId) -> bool {
    let raised = select(window);
    if foreground() == window || !alive(window) { return raised; }
    unsafe { activate_foreground(hwnd(window)); }
    raised
}

pub fn select(window: WindowId) -> bool {
    let handle = hwnd(window);
    let was_iconic = unsafe { IsIconic(handle) != 0 };
    show_state(window, None);
    unsafe {
        if GetForegroundWindow() == handle {
            if was_iconic { refresh_gpu_surface(handle); }
            return true;
        }
        let raised = SetWindowPos(handle, HWND_TOP, 0, 0, 0, 0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER) != 0;
        let active = activate_foreground(handle);
        if was_iconic {
            refresh_gpu_surface(handle);
        }
        active || raised
    }
}

#[link(name = "ntdll")]
extern "system" {
    fn NtQueryInformationProcess(process: HANDLE, info: u32, out: *mut c_void, length: u32, returned: *mut u32) -> i32;
}
#[link(name = "ole32")]
extern "system" {
    fn PropVariantClear(value: *mut c_void) -> i32;
    fn OleInitialize(reserved: *mut c_void) -> i32;
    fn OleUninitialize();
    fn RegisterDragDrop(window: HWND, target: *mut c_void) -> i32;
    fn RevokeDragDrop(window: HWND) -> i32;
}
#[link(name = "shell32")]
extern "system" {
    fn SHGetPropertyStoreForWindow(window: HWND, iid: *const GUID, output: *mut *mut c_void) -> i32;
}

#[repr(C)]
struct UnicodeString { length: u16, _capacity: u16, buffer: *const u16 }
#[repr(C)]
struct PropertyKey { fmtid: GUID, pid: u32 }
#[repr(C, align(8))]
struct PropertyValue { kind: u16, reserved: [u16; 3], data: [usize; 2] }

#[derive(Clone, Default)]
struct Process {
    exe: String,
    command_line: Option<String>,
    started: u64,
}
impl Process {
    fn read(pid: u32) -> Self {
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() { return Self::default(); }
            let mut path = [0u16; 32768];
            let mut count = path.len() as u32;
            let exe = if QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut count) != 0 {
                String::from_utf16_lossy(&path[..count as usize])
            } else { String::new() };
            let mut needed = 0;
            NtQueryInformationProcess(handle, 60, null_mut(), 0, &mut needed);
            let command_line = if (size_of::<UnicodeString>() as u32..=128 * 1024).contains(&needed) {
                let mut buffer = vec![0usize; (needed as usize).div_ceil(size_of::<usize>())];
                let base = buffer.as_mut_ptr();
                let len = buffer.len() * size_of::<usize>();
                if NtQueryInformationProcess(handle, 60, base.cast(), needed, &mut needed) >= 0 {
                    let line = &*base.cast::<UnicodeString>();
                    let start = line.buffer as usize;
                    if start >= base as usize && start.saturating_add(line.length as usize) <= base as usize + len && start % 2 == 0 {
                        Some(String::from_utf16_lossy(std::slice::from_raw_parts(line.buffer, line.length as usize / 2)))
                    } else { None }
                } else { None }
            } else { None };
            let [mut created, mut exited, mut kernel, mut user] = [zeroed(); 4];
            let started = if GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) != 0 {
                (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime)
            } else { 0 };
            CloseHandle(handle);
            Self { exe, command_line, started }
        }
    }
}

fn command_args(command: &str) -> Vec<String> {
    if command.is_empty() { return Vec::new(); }
    unsafe {
        let mut count = 0;
        let arguments = CommandLineToArgvW(wide(command).as_ptr(), &mut count);
        if arguments.is_null() { return Vec::new(); }
        let values = (1..count as usize).map(|index| read_ptr(*arguments.add(index))).collect();
        LocalFree(arguments.cast());
        values
    }
}
unsafe fn read_ptr(value: *const u16) -> String {
    if value.is_null() { return String::new(); }
    let length = (0..32768).find(|length| *value.add(*length) == 0).unwrap_or(32768);
    String::from_utf16_lossy(std::slice::from_raw_parts(value, length))
}
fn switch_value<'a>(arguments: &'a [String], switch: &str) -> Option<&'a str> {
    arguments.iter().enumerate().find_map(|(index, arg)| {
        if let Some((key, value)) = arg.split_once('=') { return (key == switch).then_some(value); }
        if arg == switch { return arguments.get(index + 1).map(String::as_str); }
        None
    })
}
fn argument_text(command: &str) -> String {
    let mut quoted = false;
    for (index, letter) in command.char_indices() {
        if letter == '"' { quoted = !quoted; }
        if !quoted && letter.is_whitespace() { return command[index..].trim_start().to_owned(); }
    }
    String::new()
}
pub(super) const fn guid(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> GUID { GUID { data1, data2, data3, data4 } }
pub(super) unsafe fn com_method(object: *mut c_void, index: usize) -> *const c_void {
    *(*object.cast::<*const *const c_void>()).add(index)
}
unsafe fn release(object: *mut c_void) {
    if !object.is_null() {
        let method: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(com_method(object, 2));
        method(object);
    }
}
fn application_id(window: HWND) -> String {
    const IID: GUID = guid(0x886d8eeb, 0x8cf2, 0x4446, [0x8d,0x02,0xcd,0xba,0x1d,0xbd,0xcf,0x99]);
    const KEY: PropertyKey = PropertyKey { fmtid: guid(0x9f4c2855,0x9f79,0x4b39,[0xa8,0xd0,0xe1,0xd4,0x2d,0xe1,0xd5,0xf3]), pid: 5 };
    unsafe {
        let mut store = null_mut();
        if SHGetPropertyStoreForWindow(window, &IID, &mut store) < 0 || store.is_null() { return String::new(); }
        let get_value: unsafe extern "system" fn(*mut c_void, *const PropertyKey, *mut PropertyValue) -> i32 =
            std::mem::transmute(com_method(store, 5));
        let mut value: PropertyValue = zeroed();
        let label = if get_value(store, &KEY, &mut value) >= 0 && matches!(value.kind, 8 | 31) {
            read_ptr(value.data[0] as *const u16)
        } else { String::new() };
        PropVariantClear((&mut value as *mut PropertyValue).cast());
        release(store);
        label
    }
}
// AppsFolder includes Store apps and installed web apps without starting any of them.
pub fn installed_shell_apps() -> Vec<(String, String)> {
    const ITEM: GUID = guid(0x43826d1e, 0xe718, 0x42ee, [0xbc,0x55,0xa1,0xe2,0x61,0xc3,0x7b,0xfe]);
    const ITEM2: GUID = guid(0x7e9fb0d3, 0x919f, 0x4307, [0xab,0x2e,0x9b,0x18,0x60,0x31,0x0c,0x93]);
    const ENUM_ITEMS: GUID = guid(0x94f60519, 0x2850, 0x4924, [0xaa,0x5a,0xd1,0x5e,0x84,0x86,0x80,0x39]);
    const ENUMERATOR: GUID = guid(0x70629033, 0xe363, 0x4a28, [0xa5,0x67,0x0d,0xb7,0x80,0x06,0xe6,0xd7]);
    const APP_ID: PropertyKey = PropertyKey { fmtid: guid(0x9f4c2855,0x9f79,0x4b39,[0xa8,0xd0,0xe1,0xd4,0x2d,0xe1,0xd5,0xf3]), pid: 5 };

    unsafe fn enumerate() -> Vec<(String, String)> {
        let mut folder = null_mut();
        if SHCreateItemFromParsingName(wide("shell:AppsFolder").as_ptr(), null_mut(), &ITEM, &mut folder) < 0 || folder.is_null() {
            return Vec::new();
        }
        let bind: unsafe extern "system" fn(*mut c_void, *mut c_void, *const GUID, *const GUID, *mut *mut c_void) -> i32 =
            std::mem::transmute(com_method(folder, 3));
        let mut list = null_mut();
        let bound = bind(folder, null_mut(), &ENUM_ITEMS, &ENUMERATOR, &mut list);
        release(folder);
        if bound < 0 || list.is_null() { return Vec::new(); }

        let next: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void, *mut u32) -> i32 =
            std::mem::transmute(com_method(list, 3));
        let mut apps = Vec::new();
        loop {
            let mut item = null_mut();
            if next(list, 1, &mut item, null_mut()) != 0 || item.is_null() { break; }
            let display_name: unsafe extern "system" fn(*mut c_void, i32, *mut *mut u16) -> i32 =
                std::mem::transmute(com_method(item, 5));
            let query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32 =
                std::mem::transmute(com_method(item, 0));
            let mut label = null_mut();
            let mut properties = null_mut();
            if display_name(item, SIGDN_NORMALDISPLAY, &mut label) >= 0 && !label.is_null() {
                let mut app_id = null_mut();
                if query(item, &ITEM2, &mut properties) >= 0 && !properties.is_null() {
                    let get_string: unsafe extern "system" fn(*mut c_void, *const PropertyKey, *mut *mut u16) -> i32 =
                        std::mem::transmute(com_method(properties, 17));
                    get_string(properties, &APP_ID, &mut app_id);
                }
                apps.push((read_ptr(label), read_ptr(app_id)));
                CoTaskMemFree(app_id.cast());
            }
            CoTaskMemFree(label.cast());
            release(properties);
            release(item);
        }
        release(list);
        apps
    }

    unsafe {
        if OleInitialize(null_mut()) < 0 { return Vec::new(); }
        let apps = enumerate();
        OleUninitialize();
        apps
    }
}

pub fn registered_executable(exe: &str) -> Vec<PathBuf> {
    let key = wide(&format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{exe}"));
    let mut paths = Vec::new();
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for view in [RRF_SUBKEY_WOW6464KEY, RRF_SUBKEY_WOW6432KEY] {
            let mut buffer = vec![0u16; 32768];
            let mut bytes = (buffer.len() * size_of::<u16>()) as u32;
            let status = unsafe {
                RegGetValueW(root, key.as_ptr(), null(), RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | view,
                    null_mut(), buffer.as_mut_ptr().cast(), &mut bytes)
            };
            if status == ERROR_SUCCESS {
                let value = unsafe { read_ptr(buffer.as_ptr()) };
                let path = PathBuf::from(value.trim().trim_matches('"'));
                if path.is_absolute() && path.is_file() { paths.push(path); }
            }
        }
    }
    paths
}

fn desktop_manager() -> *mut c_void {
    const CLSID: GUID = guid(0xaa509086,0x5ca9,0x4c25,[0x8f,0x95,0x58,0x9d,0x3c,0x07,0xb4,0x8a]);
    const IID: GUID = guid(0xa5cd92ff,0x29be,0x454c,[0x8d,0x04,0xd8,0x28,0x79,0xfb,0x3f,0x1b]);
    let mut object = null_mut();
    unsafe { CoCreateInstance(&CLSID, null_mut(), CLSCTX_INPROC_SERVER, &IID, &mut object); }
    object
}
fn desktop_info(manager: *mut c_void, window: HWND) -> (Desktop, bool) {
    if manager.is_null() { return ([0;16], true); }
    unsafe {
        let get_current: unsafe extern "system" fn(*mut c_void, HWND, *mut i32) -> i32 =
            std::mem::transmute(com_method(manager, 3));
        let get_desktop: unsafe extern "system" fn(*mut c_void, HWND, *mut Desktop) -> i32 =
            std::mem::transmute(com_method(manager, 4));
        let mut current = 1;
        let mut desktop = [0;16];
        get_current(manager, window, &mut current);
        get_desktop(manager, window, &mut desktop);
        (desktop, current != 0)
    }
}

pub struct Inventory {
    manager: *mut c_void,
    processes: HashMap<u32, Process>,
    metadata: HashMap<WindowId, (u32, Instant, String, Vec<Profile>)>,
    default_data: PathBuf,
    ole: bool,
}
impl Inventory {
    pub fn new() -> Self {
        let ole = unsafe { OleInitialize(null_mut()) >= 0 };
        let default_data = default_chrome_data();
        Self { manager: desktop_manager(), processes: HashMap::new(), metadata: HashMap::new(), default_data, ole }
    }
    pub fn scan(&mut self, aliases: &BTreeMap<String, Profile>) -> Vec<Window> {
        let mut handles: Vec<HWND> = Vec::new();
        unsafe { EnumWindows(Some(collect), (&mut handles as *mut Vec<HWND>) as LPARAM); }
        let mut windows = Vec::new();
        for handle in handles {
            if let Some(window) = self.read(handle, aliases) { windows.push(window); }
        }
        self.metadata.retain(|key, _| windows.iter().any(|window| window.id == *key));
        self.processes.retain(|pid, _| windows.iter().any(|window| window.pid == *pid));
        windows
    }
    fn read(&mut self, handle: HWND, aliases: &BTreeMap<String, Profile>) -> Option<Window> {
        unsafe {
            if IsWindowVisible(handle) == 0 { return None; }
            let mut pid = 0;
            let thread = GetWindowThreadProcessId(handle, &mut pid);
            if pid == 0 || pid == std::process::id() { return None; }
            let title = window_title(id(handle))?;
            let mut text = [0u16; 1024];
            let length = GetClassNameW(handle, text.as_mut_ptr(), text.len() as i32).max(0);
            let class = String::from_utf16_lossy(&text[..length as usize]);
            if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "DV2ControlHost") { return None; }
            let style = GetWindowLongPtrW(handle, GWL_STYLE) as u32;
            let ex = GetWindowLongPtrW(handle, GWL_EXSTYLE) as u32;
            let owner = GetWindow(handle, GW_OWNER);
            let mut cloak = 0u32;
            DwmGetWindowAttribute(handle, DWMWA_CLOAKED as u32, (&mut cloak as *mut u32).cast(), size_of::<u32>() as u32);
            let (desktop, desktop_current) = desktop_info(self.manager, handle);
            let process = self.processes.entry(pid).or_insert_with(|| Process::read(pid));
            let command_line = process.command_line.as_deref().unwrap_or("");
            let arguments = argument_text(command_line);
            let mut window = Window {
                id: id(handle), pid, thread, process_started: process.started, title, exe: process.exe.clone(), arguments, args_known: process.command_line.is_some(),
                class, current: desktop_current && cloak == 0, desktop,
                eligible: (owner.is_null() && ex & (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) == 0 || ex & WS_EX_APPWINDOW != 0)
                    && style & WS_CHILD == 0,
                ..Window::default()
            };
            if !refresh_geometry(&mut window) { return None; }
            window.visible &= cloak == 0;
            window.eligible &= [window.frame, window.normal].into_iter()
                .any(|size| size.usable() && size.width >= 100 && size.height >= 60);
            if window.chrome() {
                window.launch_args = command_args(command_line);
                let data = switch_value(&window.launch_args, "--user-data-dir").map(PathBuf::from)
                    .unwrap_or_else(|| self.default_data.clone());
                if data.is_absolute() {
                    let now = Instant::now();
                    let cache = self.metadata.entry(window.id).or_insert_with(|| (0, now, String::new(), Vec::new()));
                    if cache.0 != pid || now.duration_since(cache.1) >= Duration::from_secs(2) {
                        *cache = (pid, now, application_id(handle), chrome_profiles(&data));
                    }
                    window.app_id = cache.2.clone();
                    window.profile_choices = cache.3.clone();
                    window.browser_data = data;
                    window.profile = chrome_profile_from_id(&window.browser_data, &self.default_data, &window.app_id, &window.profile_choices);
                    if window.profile.is_none() {
                        if let Some(profile) = aliases.get(&shell_key(&window)) { window.profile = Some(profile.clone()); }
                    }
                }
            } else {
                window.launch_args = command_args(command_line);
                let cache = self.metadata.entry(window.id)
                    .or_insert_with(|| (pid, Instant::now(), application_id(handle), Vec::new()));
                if cache.0 != pid {
                    *cache = (pid, Instant::now(), application_id(handle), Vec::new());
                }
                window.app_id = cache.2.clone();
            }
            Some(window)
        }
    }
}
impl Drop for Inventory {
    fn drop(&mut self) { unsafe { release(self.manager); if self.ole { OleUninitialize(); } } }
}
unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
    (&mut *(list as *mut Vec<HWND>)).push(window);
    1
}
fn default_chrome_data() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join("Google/Chrome/User Data")
}
pub fn default_chrome_profiles() -> Vec<Profile> { chrome_profiles(&default_chrome_data()) }

pub fn shell_key(window: &Window) -> String {
    if window.app_id.is_empty() { return String::new(); }
    format!("{}|{}|{}", normalized_path(&window.exe), normalized_path(&window.browser_data.to_string_lossy()), window.app_id.to_lowercase())
}


pub fn start_with_windows(enabled: bool) -> Result<(), String> {
    let path = std::env::current_exe().map_err(|error| error.to_string())?;
    let value = wide(&format!("\"{}\" --background", path.display()));
    let key_path = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let name = wide("Window Weave");
    unsafe {
        let mut key = null_mut();
        let status = if enabled {
            RegCreateKeyExW(HKEY_CURRENT_USER, key_path.as_ptr(), 0, null(), REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE, null(), &mut key, null_mut())
        } else {
            RegOpenKeyExW(HKEY_CURRENT_USER, key_path.as_ptr(), 0, KEY_SET_VALUE, &mut key)
        };
        if !enabled && status == ERROR_FILE_NOT_FOUND { return Ok(()); }
        if status != 0 { return Err(format!("Windows startup settings could not be opened ({status}).")); }
        let status = if enabled {
            RegSetValueExW(key, name.as_ptr(), 0, REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32)
        } else { RegDeleteValueW(key, name.as_ptr()) };
        RegCloseKey(key);
        if status == 0 || !enabled && status == ERROR_FILE_NOT_FOUND { Ok(()) } else { Err(format!("Windows startup could not be changed ({status}).")) }
    }
}

pub fn launch(window: &Window) -> Result<(), String> {
    if window.exe.is_empty() { return Err("This window’s application path is unavailable.".into()); }
    // This is a user-initiated launch, including console applications.
    let mut command = std::process::Command::new(&window.exe);
    if window.chrome() {
        let profile = window.profile.as_ref().ok_or("Choose this Chrome window’s profile first.")?;
        command.arg(format!("--user-data-dir={}", profile.data)).arg(format!("--profile-directory={}", profile.directory))
            .args(["--new-window", "about:blank"]);
    } else if window.app().eq_ignore_ascii_case("explorer.exe") {
        command.arg("/n");
    }
    command.spawn().map(|_| ()).map_err(|error| error.to_string())
}

pub struct Instance(HANDLE);
impl Instance {
    pub fn acquire(file: &Path, reveal: bool) -> Option<Self> {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        normalized_path(&file.to_string_lossy()).hash(&mut hash);
        let name = wide(&format!("Local\\WindowWeave-{:x}", hash.finish()));
        unsafe {
            let handle = CreateMutexW(null(), 0, name.as_ptr());
            if handle.is_null() { return None; }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(handle);
                if reveal {
                    let window = FindWindowW(wide("WindowWeaveControl").as_ptr(), wide("WindowWeaveControl").as_ptr());
                    if !window.is_null() { PostMessageW(window, TRAY_MSG, 0, WM_LBUTTONUP as LPARAM); }
                }
                return None;
            }
            Some(Self(handle))
        }
    }
}
impl Drop for Instance { fn drop(&mut self) { unsafe { CloseHandle(self.0); } } }

thread_local! {
    static TICK: std::cell::RefCell<Option<std::rc::Rc<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
    static TICK_RUNNING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static TIMER_ID: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
unsafe extern "system" fn timer_tick(_: HWND, _: u32, _: usize, _: u32) {
    if TICK_RUNNING.replace(true) { return; }
    let callback = TICK.with_borrow(Clone::clone);
    if let Some(callback) = callback { callback(); }
    TICK_RUNNING.set(false);
}
pub fn run_ticks(callback: impl Fn() + 'static) {
    stop_ticks();
    TICK.with_borrow_mut(|slot| *slot = Some(std::rc::Rc::new(callback)));
    TIMER_ID.set(unsafe { SetTimer(null_mut(), 0, 42, Some(timer_tick)) });
}
pub fn stop_ticks() {
    let timer = TIMER_ID.replace(0);
    if timer != 0 { unsafe { KillTimer(null_mut(), timer); } }
    TICK.with_borrow_mut(|slot| *slot = None);
}
pub fn initialize_dpi() {
    // The tray can create Win32 windows before winit starts.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); }
}

pub fn wait_for_settings(ready: impl Fn() -> bool) -> bool {
    unsafe {
        let mut message: MSG = zeroed();
        while !ready() {
            if GetMessageW(&mut message, null_mut(), 0, 0) <= 0 { return false; }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    true
}

pub fn reveal_settings() {
    unsafe {
        let window = FindWindowW(null(), wide("Window Weave").as_ptr());
        if !window.is_null() && owned(id(window)) {
            ShowWindow(window, SW_RESTORE);
            SetForegroundWindow(window);
        }
    }
}

#[cfg(test)]
pub fn test_pump() {
    unsafe {
        let mut message: MSG = zeroed();
        while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
#[cfg(test)]
pub fn test_set_caption(window: WindowId, title: &str) {
    let title = wide(title);
    unsafe {
        let mut result = 0;
        SendMessageTimeoutW(hwnd(window), WM_SETTEXT, 0, title.as_ptr() as LPARAM,
            SMTO_ABORTIFHUNG, 2000, &mut result);
    }
}

#[cfg(test)]
pub fn test_row_target(area: Bounds) -> WindowId {
    unsafe {
        register("WindowWeaveClickFixture", Some(DefWindowProcW));
        let window = CreateWindowExW(WS_EX_TOOLWINDOW, wide("WindowWeaveClickFixture").as_ptr(), wide("Open row click target").as_ptr(),
            WS_POPUP | WS_VISIBLE, area.x + area.width / 2, area.y, area.width / 2, area.height / 3,
            null_mut(), null_mut(), GetModuleHandleW(null()), null());
        assert!(!window.is_null());
        id(window)
    }
}

#[cfg(test)]
pub fn test_window_at(point: (i32, i32)) -> WindowId {
    unsafe { id(GetAncestor(WindowFromPoint(POINT { x: point.0, y: point.1 }), GA_ROOT)) }
}

#[cfg(test)]
pub fn test_is_masked(window: WindowId) -> bool {
    unsafe {
        let handle = hwnd(window);
        let style = GetWindowLongPtrW(handle, GWL_EXSTYLE) as u32;
        let (mut alpha, mut flags) = (255, 0);
        if style & (WS_EX_LAYERED | WS_EX_TRANSPARENT) == WS_EX_LAYERED | WS_EX_TRANSPARENT &&
            GetLayeredWindowAttributes(handle, null_mut(), &mut alpha, &mut flags) != 0 &&
            flags & LWA_ALPHA != 0 && alpha == 0
        {
            return true;
        }
        Region::window(handle).is_some_and(|region| GetRgnBox(region.0, &mut zeroed()) == NULLREGION)
    }
}


#[cfg(test)]
pub fn test_window_command(window: WindowId, command: u32) {
    assert_ne!(unsafe { PostMessageW(hwnd(window), WM_SYSCOMMAND, command as WPARAM, 0) }, 0);
}

#[cfg(test)]
pub fn test_f11(window: WindowId) {
    if foreground() == window {
        test_key(VK_F11 as u8, false);
    } else {
        let key = VK_F11 as u32;
        let down = 1 | unsafe { MapVirtualKeyW(key, MAPVK_VK_TO_VSC) } << 16;
        unsafe {
            assert_ne!(PostMessageW(hwnd(window), WM_KEYDOWN, key as WPARAM, down as LPARAM), 0);
            assert_ne!(PostMessageW(hwnd(window), WM_KEYUP, key as WPARAM, (down | 0xc0000000) as LPARAM), 0);
        }
    }
}

#[cfg(test)]
pub fn test_tab_at(point: (i32,i32)) -> bool {
    unsafe {
        let handle = WindowFromPoint(POINT { x: point.0, y: point.1 });
        let mut class = [0; 80];
        let length = GetClassNameW(handle, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        String::from_utf16_lossy(&class[..length]) == "WindowWeaveTab"
    }
}
#[cfg(test)]
pub fn test_click(point: (i32,i32)) {
    unsafe {
        SetCursorPos(point.0,point.1);
        mouse_event(MOUSEEVENTF_LEFTDOWN,0,0,0,0);
        mouse_event(MOUSEEVENTF_LEFTUP,0,0,0,0);
    }
}
#[cfg(test)]
pub fn test_key(key: u8, ctrl: bool) {
    unsafe {
        let control = VK_CONTROL as u8;
        if ctrl {
            keybd_event(control, 0, 0, 0);
        }
        keybd_event(key, 0, 0, 0);
        keybd_event(key, 0, KEYEVENTF_KEYUP, 0);
        if ctrl {
            keybd_event(control, 0, KEYEVENTF_KEYUP, 0);
        }
    }
}


#[cfg(test)]


#[cfg(test)]
pub fn test_fixture_fullscreen(window: WindowId) {
    unsafe {
        let handle = hwnd(window);
        ShowWindow(handle, SW_RESTORE);
        let monitor = monitor_info(MonitorFromWindow(handle, MONITOR_DEFAULTTONEAREST)).unwrap().rcMonitor;
        SetWindowLongPtrW(handle, GWL_STYLE, (WS_POPUP | WS_VISIBLE) as isize);
        assert_ne!(SetWindowPos(handle, null_mut(), monitor.left, monitor.top,
            monitor.right - monitor.left, monitor.bottom - monitor.top,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_NOSENDCHANGING), 0);
    }
}

#[cfg(test)]
pub fn test_layout_fixture(title: &str, bias: i32) {
    unsafe extern "system" fn fixture_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if message == WM_WINDOWPOSCHANGING {
            let position = &mut *(lparam as *mut WINDOWPOS);
            if position.flags & SWP_NOMOVE == 0 {
                // Mimic an application whose native sizing policy adjusts an incoming coordinate.
                position.y += GetWindowLongPtrW(window, GWLP_USERDATA) as i32;
            }
        } else if message == WM_DESTROY {
            PostQuitMessage(0);
            return 0;
        }
        DefWindowProcW(window, message, wparam, lparam)
    }
    unsafe {
        let class = "WindowWeaveLayoutFixture";
        register(class, Some(fixture_proc));
        let window = CreateWindowExW(0, wide(class).as_ptr(), wide(title).as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE, 80 + bias * 32, 120 + bias * 35, 620, 420,
            null_mut(), null_mut(), GetModuleHandleW(null()), null());
        assert!(!window.is_null());
        SetWindowLongPtrW(window, GWLP_USERDATA, (bias % 2) as isize);
        let mut message: MSG = zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
