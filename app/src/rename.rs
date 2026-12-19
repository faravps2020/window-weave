use crate::{model::Window, platform as win};
use std::{mem::size_of, ptr::{null, null_mut}};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::LibraryLoader::{GetModuleHandleW, LoadLibraryW},
    UI::{
        Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED},
        Input::KeyboardAndMouse::*,
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

const INPUT: i32 = 100;
const PAGE: COLORREF = color(16, 24, 28);
const PANEL: COLORREF = color(24, 37, 42);
const INK: COLORREF = color(233, 244, 243);
const MUTED: COLORREF = color(148, 175, 180);
const MINT: COLORREF = color(141, 233, 208);
const LINE: COLORREF = color(74, 108, 115);
const BUTTON: COLORREF = color(37, 54, 60);

const fn color(r: u32, g: u32, b: u32) -> COLORREF { r | (g << 8) | (b << 16) }
// Rich Edit messages from the Windows SDK (Richedit.h).
const EM_SETSEL: u32 = 0x00B1;
const EM_EXLIMITTEXT: u32 = WM_USER + 53;
const EM_SETEVENTMASK: u32 = WM_USER + 69;
const EM_SETBKGNDCOLOR: u32 = WM_USER + 67;
const EM_SETCHARFORMAT: u32 = WM_USER + 68;
const CFM_COLOR: u32 = 0x40000000;
const EM_SETTEXTMODE: u32 = WM_USER + 89;
const EM_SETBIDIOPTIONS: u32 = WM_USER + 200;
const TM_PLAINTEXT: usize = 1;
const TM_MULTILEVELUNDO: usize = 8;
const ENM_CHANGE: isize = 1;
const CONTEXT_READING_AND_ALIGNMENT: u16 = 0x0008 | 0x0010;

#[repr(C)]
struct BidiOptions {
    size: u32,
    mask: u16,
    effects: u16,
}
#[repr(C)]
struct CharFormat {
    size: u32,
    mask: u32,
    effects: u32,
    height: i32,
    offset: i32,
    text_color: COLORREF,
    charset: u8,
    pitch: u8,
    face: [u16; 32],
}

const CLASS: &str = "WindowWeaveRename";

pub enum Result {
    Editing,
    Saved(String),
    Cancelled,
}

pub struct Editor {
    dialog: HWND,
    input: HWND,
    font: HFONT,
    library: HMODULE,
}

impl Editor {
    pub fn open(target: &Window, current: &str, owner: HWND) -> Option<Self> {
        unsafe {
            let library = LoadLibraryW(win::wide("Msftedit.dll").as_ptr());
            if library.is_null() { return None; }
            let mut editor = Self { dialog: null_mut(), input: null_mut(), font: null_mut(), library };
            win::register(CLASS, Some(dialog_proc));
            let scale = |dip| dip * target.dpi as i32 / 96;
            let work = target.work;
            let width = scale(420).min(work.width);
            let height = scale(180).min(work.height);
            let x = (target.frame.x + (target.frame.width - width) / 2).clamp(work.x, work.right() - width);
            let y = (target.frame.y + (target.frame.height - height) / 2).clamp(work.y, work.bottom() - height);
            let module = GetModuleHandleW(null());
            editor.dialog = CreateWindowExW(WS_EX_TOOLWINDOW, win::wide(CLASS).as_ptr(),
                win::wide("Rename tab").as_ptr(), WS_POPUP | WS_CAPTION | WS_SYSMENU,
                x, y, width, height, owner, null_mut(), module, null());
            if editor.dialog.is_null() { return None; }
            for (attribute, value) in [
                (DWMWA_USE_IMMERSIVE_DARK_MODE, 1), (DWMWA_CAPTION_COLOR, PAGE),
                (DWMWA_BORDER_COLOR, LINE), (DWMWA_TEXT_COLOR, INK),
            ] {
                DwmSetWindowAttribute(editor.dialog, attribute as u32, (&value as *const COLORREF).cast(), size_of::<COLORREF>() as u32);
            }

            let mut client: RECT = std::mem::zeroed();
            GetClientRect(editor.dialog, &mut client);
            let content = client.right - scale(40);
            let child = |kind: &str, label: &str, style, ex, id, x, y, width, height| {
                CreateWindowExW(ex, win::wide(kind).as_ptr(), win::wide(label).as_ptr(),
                    WS_CHILD | WS_VISIBLE | style, x, scale(y), width, scale(height),
                    editor.dialog, id as usize as HMENU, module, null())
            };
            editor.input = child("RICHEDIT50W", "", ES_AUTOHSCROLL as u32 | WS_TABSTOP, 0,
                INPUT, scale(20), 20, content, 32);
            let hint = child("STATIC", "Clear the field to use the window title.", 0, 0, 0,
                scale(20), 60, content, 20);
            let save = child("BUTTON", "Save name", BS_OWNERDRAW as u32 | WS_TABSTOP, 0,
                IDOK, scale(20), 91, scale(106), 31);
            let cancel = child("BUTTON", "Cancel", BS_OWNERDRAW as u32 | WS_TABSTOP, 0,
                IDCANCEL, scale(136), 91, scale(88), 31);
            if [editor.input, hint, save, cancel].iter().any(|handle| handle.is_null()) { return None; }

            editor.font = CreateFontW(-scale(16), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0,
                win::wide("Segoe UI").as_ptr());
            for control in [editor.input, hint, save, cancel] {
                SendMessageW(control, WM_SETFONT, editor.font as WPARAM, 1);
            }
            for control in [editor.input, save, cancel] {
                if SetWindowSubclass(control, Some(control_proc), 1, 0) == 0 { return None; }
            }
            SendMessageW(editor.input, EM_SETTEXTMODE, (TM_PLAINTEXT | TM_MULTILEVELUNDO) as WPARAM, 0);
            SendMessageW(editor.input, EM_EXLIMITTEXT, 0, 4096);
            SendMessageW(editor.input, EM_SETEVENTMASK, 0, ENM_CHANGE as LPARAM);
            SendMessageW(editor.input, EM_SETBKGNDCOLOR, 0, BUTTON as LPARAM);
            let format = CharFormat { size: size_of::<CharFormat>() as u32, mask: CFM_COLOR,
                effects: 0, height: 0, offset: 0, text_color: INK, charset: 0, pitch: 0, face: [0; 32] };
            SendMessageW(editor.input, EM_SETCHARFORMAT, 0, (&format as *const CharFormat) as LPARAM);
            set_direction(editor.input);
            SetWindowTextW(editor.input, win::wide(current).as_ptr());
            SendMessageW(editor.input, EM_SETSEL, 0, -1);
            editor.focus();
            Some(editor)
        }
    }

    pub fn focus(&self) {
        unsafe {
            ShowWindow(self.dialog, SW_SHOW);
            SetForegroundWindow(self.dialog);
            SetFocus(self.input);
        }
    }

    pub fn result(&self) -> Result {
        unsafe {
            if IsWindow(self.dialog) == 0 { return Result::Cancelled; }
            match GetWindowLongPtrW(self.dialog, GWLP_USERDATA) as i32 {
                IDOK => {
                    let mut text = vec![0; GetWindowTextLengthW(self.input) as usize + 1];
                    let length = GetWindowTextW(self.input, text.as_mut_ptr(), text.len() as i32);
                    Result::Saved(String::from_utf16_lossy(&text[..length as usize]))
                }
                IDCANCEL => Result::Cancelled,
                _ => Result::Editing,
            }
        }
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        unsafe {
            if !self.dialog.is_null() { DestroyWindow(self.dialog); }
            if !self.font.is_null() { DeleteObject(self.font); }
            FreeLibrary(self.library);
        }
    }
}

unsafe fn set_direction(input: HWND) {
    let options = BidiOptions {
        size: size_of::<BidiOptions>() as u32,
        mask: CONTEXT_READING_AND_ALIGNMENT,
        effects: CONTEXT_READING_AND_ALIGNMENT,
    };
    SendMessageW(input, EM_SETBIDIOPTIONS, 0, (&options as *const BidiOptions) as LPARAM);
}

unsafe extern "system" fn dialog_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match (message, wparam as u16 as i32, (wparam >> 16) as u32) {
        (WM_ERASEBKGND, _, _) => {
            let dc = wparam as HDC;
            let mut area: RECT = std::mem::zeroed();
            GetClientRect(window, &mut area);
            SetDCBrushColor(dc, PANEL);
            FillRect(dc, &area, GetStockObject(DC_BRUSH));
            1
        }
        (WM_CTLCOLORSTATIC, _, _) => {
            let dc = wparam as HDC;
            SetTextColor(dc, MUTED);
            SetBkColor(dc, PANEL);
            SetDCBrushColor(dc, PANEL);
            GetStockObject(DC_BRUSH) as LRESULT
        }
        (WM_DRAWITEM, IDOK | IDCANCEL, _) if lparam != 0 => {
            draw_button(&*(lparam as *const DRAWITEMSTRUCT));
            1
        }
        (WM_COMMAND, INPUT, EN_CHANGE) => {
            set_direction(lparam as HWND);
            0
        }
        (WM_COMMAND, IDOK | IDCANCEL, 0) | (WM_CLOSE, _, _) => {
            let command = if message == WM_CLOSE { IDCANCEL } else { wparam as u16 as i32 };
            SetWindowLongPtrW(window, GWLP_USERDATA, command as isize);
            ShowWindow(window, SW_HIDE);
            0
        }
        _ => DefWindowProcW(window, message, wparam, lparam),
    }
}

unsafe fn draw_button(item: &DRAWITEMSTRUCT) {
    let primary = item.CtlID == IDOK as u32;
    let pressed = item.itemState & ODS_SELECTED != 0;
    let focused = item.itemState & ODS_FOCUS != 0;
    let brush = GetStockObject(DC_BRUSH);
    SetDCBrushColor(item.hDC, if pressed { LINE } else if primary { MINT } else { BUTTON });
    FillRect(item.hDC, &item.rcItem, brush);
    SetDCBrushColor(item.hDC, if focused { INK } else { LINE });
    FrameRect(item.hDC, &item.rcItem, brush);
    SetBkMode(item.hDC, TRANSPARENT as i32);
    SetTextColor(item.hDC, if primary && !pressed { PAGE } else { INK });
    let mut text = [0u16; 32];
    let len = GetWindowTextW(item.hwndItem, text.as_mut_ptr(), text.len() as i32);
    let mut area = item.rcItem;
    DrawTextW(item.hDC, text.as_ptr(), len, &mut area, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
}

unsafe extern "system" fn control_proc(
    window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
) -> LRESULT {
    let key = wparam as u16;
    if message == WM_KEYDOWN {
        let parent = GetParent(window);
        match key {
            VK_RETURN | VK_ESCAPE => {
                let command = if key == VK_ESCAPE { IDCANCEL }
                    else if GetDlgCtrlID(window) == IDCANCEL { IDCANCEL } else { IDOK };
                PostMessageW(parent, WM_COMMAND, command as WPARAM, 0);
                return 0;
            }
            VK_TAB => {
                let controls = [INPUT, IDOK, IDCANCEL];
                let index = controls.iter().position(|&id| id == GetDlgCtrlID(window)).unwrap_or(0);
                let offset = if GetKeyState(VK_SHIFT as i32) < 0 { 2 } else { 1 };
                SetFocus(GetDlgItem(parent, controls[(index + offset) % controls.len()]));
                return 0;
            }
            _ => {}
        }
    }
    if message == WM_CHAR && matches!(key, VK_RETURN | VK_ESCAPE | VK_TAB) { return 0; }
    DefSubclassProc(window, message, wparam, lparam)
}

#[cfg(test)]
impl Editor {
    pub fn test_type(&self, value: &str) {
        unsafe {
            SendMessageW(self.input, EM_SETSEL, 0, -1);
            SendMessageW(self.input, WM_CHAR, VK_BACK as WPARAM, 0);
            for unit in value.encode_utf16() {
                SendMessageW(self.input, WM_CHAR, unit as WPARAM, 0);
            }
        }
    }

    pub fn test_text(&self) -> String {
        unsafe {
            let mut text = vec![0; GetWindowTextLengthW(self.input) as usize + 1];
            let length = GetWindowTextW(self.input, text.as_mut_ptr(), text.len() as i32);
            String::from_utf16_lossy(&text[..length as usize])
        }
    }

    pub fn test_move_and_replace(&self, value: &str) {
        unsafe {
            SendMessageW(self.input, WM_KEYDOWN, VK_LEFT.into(), 0);
            SendMessageW(self.input, WM_KEYDOWN, VK_RIGHT.into(), 0);
            SendMessageW(self.input, WM_USER + 88, 0, 0); // EM_STOPGROUPTYPING
            SendMessageW(self.input, EM_SETSEL, 0, 1);
            SendMessageW(self.input, WM_KEYDOWN, VK_BACK.into(), 0);
            let rest: String = value.chars().skip(1).collect();
            assert_eq!(self.test_text(), rest);
            SendMessageW(self.input, EM_SETSEL, 0, 0);
            let first = value.encode_utf16().next().unwrap();
            SendMessageW(self.input, WM_CHAR, first as WPARAM, 0);
        }
    }

    pub fn test_key(&self, key: u16) {
        unsafe { SendMessageW(self.input, WM_KEYDOWN, key.into(), 0); }
    }

    pub fn test_button(&self, save: bool) {
        unsafe { SendMessageW(GetDlgItem(self.dialog, if save { IDOK } else { IDCANCEL }), BM_CLICK, 0, 0); }
    }
}
