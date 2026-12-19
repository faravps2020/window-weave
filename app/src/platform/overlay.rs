use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit { Tab(WindowId), Add, Close, Back, More, Menu }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub hit: Hit,
    pub width: i32,
    pub text: String,
    pub exe: String,
    pub color: [u8; 3],
    pub alpha: u8,
    pub selected: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BarView {
    pub group: GroupId,
    pub area: Bounds,
    pub full_height: i32,
    pub anchor: WindowId,
    pub selected: WindowId,
    pub chips: Vec<Chip>,
    pub topmost: bool,
    pub icons: bool,
    pub file_activate: bool,
}
impl BarView {
    pub(super) fn hit(&self, x: i32) -> Option<Hit> {
        if x < 0 { return None; }
        let mut right = 0;
        self.chips.iter().find_map(|chip| {
            right += chip.width;
            (x < right).then_some(chip.hit)
        })
    }
}
#[derive(Clone, Copy, Debug)]
pub enum Event {
    Select(WindowId), Rename(WindowId), Close(WindowId), MiddleClose(WindowId), Add(WindowId),
    Drop(WindowId, (i32, i32)), Scroll(WindowId, i32), Menu(WindowId),
    MoveSize(WindowId, bool), HoverAt(GroupId, (i32, i32)), LeaveHover(GroupId), DismissHover,
    Settings, Quit, Hotkey(usize),
}
const LAYOUT_MSG: u32 = WM_APP + 12;

pub(super) mod state {
    use super::*;
    use std::cell::{Cell, RefCell};
    pub type Drag = (HWND, WindowId, (i32, i32), bool);
    thread_local! {
        pub static VIEWS: RefCell<HashMap<usize,BarView>> = RefCell::new(HashMap::new());
        pub static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
        pub static CONTROL: Cell<HWND> = const { Cell::new(null_mut()) };
        pub static WAKE_PENDING: Cell<bool> = const { Cell::new(false) };
        pub static TRACKED: RefCell<HashSet<WindowId>> = RefCell::new(HashSet::new());
        pub static CHANGED: RefCell<HashSet<WindowId>> = RefCell::new(HashSet::new());
        pub static DRAG: RefCell<Option<Drag>> = const { RefCell::new(None) };
        pub static MENU_ACTIVE: Cell<bool> = const { Cell::new(false) };
        pub static MENU_CLOSED_AT: Cell<Option<Instant>> = const { Cell::new(None) };
        pub static TRAY_LABELS: RefCell<(String, String)> = RefCell::new(("Open Window Weave".into(), "Exit".into()));
    }
    pub fn wake() {
        let control = CONTROL.get();
        if !control.is_null() && !WAKE_PENDING.replace(true) {
            unsafe { PostMessageW(control, LAYOUT_MSG, 0, 0); }
        }
    }
    pub fn send(event: Event) {
        EVENTS.with_borrow_mut(|events| events.push(event));
        wake();
    }
    pub fn view(window: HWND) -> Option<BarView> { VIEWS.with_borrow(|views| views.get(&id(window)).cloned()) }
}
pub fn request_tick() { state::wake(); }
pub fn events() -> Vec<Event> { state::EVENTS.with_borrow_mut(std::mem::take) }

pub fn track_windows(windows: impl Iterator<Item = WindowId>) {
    state::TRACKED.with_borrow_mut(|tracked| {
        tracked.clear();
        tracked.extend(windows);
    });
}

pub fn changed_windows() -> HashSet<WindowId> {
    state::CHANGED.with_borrow_mut(std::mem::take)
}

pub(super) unsafe extern "system" fn window_event(
    _: HWINEVENTHOOK, event: u32, window: HWND, object: i32, child: i32, _: u32, _: u32,
) {
    if !matches!(event, EVENT_SYSTEM_FOREGROUND | EVENT_SYSTEM_MINIMIZESTART | EVENT_SYSTEM_MINIMIZEEND |
        EVENT_SYSTEM_MOVESIZESTART | EVENT_SYSTEM_MOVESIZEEND | EVENT_OBJECT_DESTROY | EVENT_OBJECT_STATECHANGE |
        EVENT_OBJECT_LOCATIONCHANGE | EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE |
        EVENT_OBJECT_CLOAKED | EVENT_OBJECT_UNCLOAKED) || object != OBJID_WINDOW || child != 0 {
        return;
    }
    let window = id(window);
    if event == EVENT_SYSTEM_FOREGROUND { state::wake(); }
    if state::TRACKED.with_borrow(|tracked| tracked.contains(&window)) {
        if matches!(event, EVENT_SYSTEM_MOVESIZESTART | EVENT_SYSTEM_MOVESIZEEND) {
            state::send(Event::MoveSize(window, event == EVENT_SYSTEM_MOVESIZESTART));
        }
        state::CHANGED.with_borrow_mut(|changed| changed.insert(window));
        state::wake();
    }
}
pub fn poll_tab_drag() {
    let point = cursor();
    let finished = state::DRAG.with_borrow_mut(|drag| {
        let Some((_, _, start, moved)) = drag.as_mut() else { return None; };
        *moved |= (point.0 - start.0).abs() + (point.1 - start.1).abs() >= 7;
        // A non-activating bar can lose mouse capture when the pointer leaves the bar.
        (unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON)) } >= 0).then(|| drag.take()).flatten()
    });
    if let Some((host, tab, _, moved)) = finished {
        unsafe { if GetCapture() == host { ReleaseCapture(); } }
        state::send(if moved { Event::Drop(tab, point) } else { Event::Select(tab) });
    }
}
pub fn cancel_tab_drag(tab: WindowId) {
    let cancelled = state::DRAG.with_borrow_mut(|drag| {
        if drag.is_some_and(|drag| drag.1 == tab) { drag.take() } else { None }
    });
    if let Some((host, ..)) = cancelled {
        unsafe { if GetCapture() == host { ReleaseCapture(); } }
    }
}

pub fn dragged() -> Option<WindowId> { state::DRAG.with_borrow(|drag| drag.filter(|d| d.3).map(|d| d.1)) }
pub(super) const TRAY_MSG: u32 = WM_APP + 7;

#[repr(C)]
struct DropTarget {
    table: *const DropVtable,
    references: u32,
    host: HWND,
    file: bool,
    over: Option<(WindowId, Instant)>,
    fired: bool,
}
#[repr(C)]
struct DropVtable {
    query: unsafe extern "system" fn(*mut DropTarget, *const GUID, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut DropTarget) -> u32,
    release: unsafe extern "system" fn(*mut DropTarget) -> u32,
    enter: unsafe extern "system" fn(*mut DropTarget, *mut c_void, u32, POINT, *mut u32) -> i32,
    over: unsafe extern "system" fn(*mut DropTarget, u32, POINT, *mut u32) -> i32,
    leave: unsafe extern "system" fn(*mut DropTarget) -> i32,
    drop: unsafe extern "system" fn(*mut DropTarget, *mut c_void, u32, POINT, *mut u32) -> i32,
}
static DROP_VTABLE: DropVtable = DropVtable {
    query: drop_query, add_ref: drop_add, release: drop_release, enter: drop_enter,
    over: drop_over, leave: drop_leave, drop: drop_finish,
};
unsafe extern "system" fn drop_query(this: *mut DropTarget, iid: *const GUID, out: *mut *mut c_void) -> i32 {
    const IUNKNOWN: GUID = guid(0,0,0,[0xc0,0,0,0,0,0,0,0x46]);
    const IDROP_TARGET: GUID = guid(0x122,0,0,[0xc0,0,0,0,0,0,0,0x46]);
    if out.is_null() { return 0x80004003u32 as i32; }
    *out = null_mut();
    if !iid.is_null() && [IUNKNOWN, IDROP_TARGET].iter().any(|known|
        known.data1 == (*iid).data1 && known.data2 == (*iid).data2 && known.data3 == (*iid).data3 && known.data4 == (*iid).data4) {
        *out = this.cast();
        drop_add(this);
        return 0;
    }
    0x80004002u32 as i32
}
unsafe extern "system" fn drop_add(this: *mut DropTarget) -> u32 {
    (*this).references += 1;
    (*this).references
}
unsafe extern "system" fn drop_release(this: *mut DropTarget) -> u32 {
    (*this).references -= 1;
    let references = (*this).references;
    if references == 0 { drop(Box::from_raw(this)); }
    references
}
unsafe extern "system" fn drop_enter(this: *mut DropTarget, data: *mut c_void, keys: u32, point: POINT, effect: *mut u32) -> i32 {
    (*this).file = false;
    (*this).over = None;
    if !data.is_null() {
        let query: unsafe extern "system" fn(*mut c_void, *const FORMATETC) -> i32 = std::mem::transmute(com_method(data, 5));
        let format = FORMATETC { cfFormat: 15, ptd: null_mut(), dwAspect: 1, lindex: -1, tymed: 1 };
        (*this).file = query(data, &format) == 0;
    }
    drop_over(this, keys, point, effect)
}
unsafe extern "system" fn drop_over(this: *mut DropTarget, _keys: u32, point: POINT, effect: *mut u32) -> i32 {
    if !effect.is_null() { *effect = 0; }
    if !(*this).file { return 0; }
    let hit = state::view((*this).host).filter(|view| view.file_activate)
        .and_then(|view| view.hit(point.x - view.area.x));
    match hit {
        Some(Hit::Tab(window)) => {
            if let Some((last, since)) = (*this).over {
                if last == window {
                    if !(*this).fired && since.elapsed() >= Duration::from_millis(500) {
                        (*this).fired = true;
                        state::send(Event::Select(window));
                    }
                    return 0;
                }
            }
            (*this).over = Some((window, Instant::now()));
            (*this).fired = false;
        }
        _ => { (*this).over = None; }
    }
    0
}
unsafe extern "system" fn drop_leave(this: *mut DropTarget) -> i32 { (*this).over = None; 0 }
unsafe extern "system" fn drop_finish(this: *mut DropTarget, _data: *mut c_void, _keys: u32, _point: POINT, effect: *mut u32) -> i32 {
    if !effect.is_null() { *effect = 0; }
    drop_leave(this)
}

pub struct Overlays {
    windows: HashMap<GroupId, HWND>,
    control: HWND,
    hooks: [HWINEVENTHOOK; 4],
    floating: HWND,
    tip: HWND,
    thumbnail: Option<(WindowId, isize)>,
    configured_hotkeys: Option<(bool, Vec<String>)>,
    pub(super) registered_hotkeys: Vec<Option<(u32, u32)>>,
    shortcut_issues: Vec<Option<ShortcutIssue>>,
    tray: bool,
    tray_data: NOTIFYICONDATAW,
}
impl Overlays {
    pub fn new() -> Self {
        unsafe {
            register("WindowWeaveTab", Some(tab_proc));
            register("WindowWeaveControl", Some(control_proc));
            let control = make_window("WindowWeaveControl", 0, null_mut());
            state::CONTROL.set(control);
            let hook = |first, last| SetWinEventHook(first, last, null_mut(), Some(window_event), 0, 0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            let hooks = [hook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND),
                hook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
                hook(EVENT_OBJECT_STATECHANGE, EVENT_OBJECT_LOCATIONCHANGE),
                hook(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED)];
            let floating = make_window("WindowWeaveControl", WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT, null_mut());
            let tip = make_window("WindowWeaveTab", WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT, null_mut());
            let mut tray_data: NOTIFYICONDATAW = zeroed();
            tray_data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            tray_data.hWnd = control;
            tray_data.uID = 1;
            tray_data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            tray_data.uCallbackMessage = TRAY_MSG;
            let dpi = GetDpiForSystem();
            tray_data.hIcon = LoadImageW(
                GetModuleHandleW(null()), wide("WINDOW_WEAVE_ICON").as_ptr(), IMAGE_ICON,
                GetSystemMetricsForDpi(SM_CXSMICON, dpi),
                GetSystemMetricsForDpi(SM_CYSMICON, dpi), 0,
            );
            let tip_text = wide("Window Weave");
            tray_data.szTip[..tip_text.len()].copy_from_slice(&tip_text);
            Self { windows: HashMap::new(), control, hooks, floating, tip, thumbnail: None,
                configured_hotkeys: None, registered_hotkeys: vec![None; SHORTCUTS.len()],
                shortcut_issues: vec![None; SHORTCUTS.len()], tray: false, tray_data }
        }
    }
    pub fn dialog_owner(&self) -> HWND { self.control }
    pub fn tray_labels(&self, open: &str, exit: &str) {
        state::TRAY_LABELS.with_borrow_mut(|labels| {
            if labels.0 != open { labels.0 = open.to_owned(); }
            if labels.1 != exit { labels.1 = exit.to_owned(); }
        });
    }
    pub fn tray(&mut self, show: bool) {
        if show == self.tray { return; }
        unsafe {
            let success = Shell_NotifyIconW(if show { NIM_ADD } else { NIM_DELETE }, &self.tray_data);
            self.tray = show && success != 0;
        }
    }
    pub fn shortcut_issue(&self, index: usize) -> Option<ShortcutIssue> {
        self.shortcut_issues[index]
    }

    pub fn refresh_shortcuts(&mut self) { self.configured_hotkeys = None; }

    pub fn shortcuts(&mut self, enabled: bool, shortcuts: &[String]) {
        if self.configured_hotkeys.as_ref().is_some_and(|(was_enabled, previous)| {
            *was_enabled == enabled && previous == shortcuts
        }) { return; }
        self.configured_hotkeys = Some((enabled, shortcuts.to_vec()));
        self.shortcut_issues.fill(None);
        let mut wanted = vec![None; SHORTCUTS.len()];
        for (index, shortcut) in shortcuts.iter().take(SHORTCUTS.len()).enumerate() {
            if shortcut.trim().is_empty() { continue; }
            wanted[index] = parse_shortcut(shortcut);
            if wanted[index].is_none() { self.shortcut_issues[index] = Some(ShortcutIssue::Invalid); }
        }

        // An unchanged registration keeps its combination if an edited row duplicates it.
        let mut owners: HashMap<_, _> = self.registered_hotkeys.iter().zip(&wanted).enumerate()
            .filter_map(|(index, (registered, desired))| registered.filter(|key| Some(*key) == *desired).map(|key| (key, index)))
            .collect();
        for (index, combination) in wanted.iter_mut().enumerate() {
            if let Some(key) = *combination {
                let owner = *owners.entry(key).or_insert(index);
                if owner != index {
                    self.shortcut_issues[index] = Some(ShortcutIssue::Duplicate(owner));
                    *combination = None;
                }
            }
            if !enabled { *combination = None; }
        }

        for (index, (registered, desired)) in self.registered_hotkeys.iter_mut().zip(&wanted).enumerate() {
            if registered.is_some() && registered != desired {
                unsafe { UnregisterHotKey(self.control, index as i32 + 1); }
                *registered = None;
            }
        }
        for (index, (registered, desired)) in self.registered_hotkeys.iter_mut().zip(wanted).enumerate() {
            if let Some((modifiers, key)) = desired.filter(|_| registered.is_none()) {
                unsafe {
                    if self.control.is_null() {
                        self.shortcut_issues[index] = Some(ShortcutIssue::Windows(ERROR_INVALID_WINDOW_HANDLE));
                    } else if RegisterHotKey(self.control, index as i32 + 1, modifiers | MOD_NOREPEAT, key) != 0 {
                        *registered = desired;
                    } else {
                        self.shortcut_issues[index] = Some(ShortcutIssue::Windows(GetLastError()));
                    }
                }
            }
        }
    }

    pub fn sync(&mut self, views: &[BarView]) {
        self.windows.retain(|group, window| {
            if views.iter().any(|view| view.group == *group) && alive(id(*window)) { return true; }
            if state::DRAG.with_borrow(|drag| drag.is_some_and(|d| d.0 == *window)) {
                unsafe { ShowWindow(*window, SW_HIDE); }
                return true;
            }
            if let Some(view) = state::view(*window) {
                crate::diagnostics::bar("removed", &view, id(*window), false, false);
            }
            drop_overlay(*window);
            false
        });
        for view in views {
            if view.area.width < 1 || view.area.height < 1 { continue; }
            let window = *self.windows.entry(view.group).or_insert_with(create_overlay);
            if window.is_null() {
                self.windows.remove(&view.group);
            } else {
                update_bar(window, view);
            }
        }
    }

    pub fn bar_at(&self, group: GroupId, point: (i32, i32)) -> bool {
        self.windows.get(&group).is_some_and(|&bar| unsafe {
            WindowFromPoint(POINT { x: point.0, y: point.1 }) == bar
        })
    }

    pub fn preview(&mut self, source: Option<WindowId>, area: Bounds, alpha: u8) {
        unsafe {
            if self.thumbnail.is_some_and(|(id, _)| Some(id) != source) {
                ShowWindow(self.floating, SW_HIDE);
                if let Some((_, token)) = self.thumbnail.take() { DwmUnregisterThumbnail(token); }
            }
            let Some(source) = source else { return; };
            if self.thumbnail.is_none() {
                let mut thumbnail = 0;
                if DwmRegisterThumbnail(self.floating, hwnd(source), &mut thumbnail) < 0 { return; }
                self.thumbnail = Some((source, thumbnail));
            }
            let Some((_, token)) = self.thumbnail else { return; };
            let mut source_size: SIZE = zeroed();
            if DwmQueryThumbnailSourceSize(token, &mut source_size) < 0 || source_size.cx == 0 || source_size.cy == 0 { return; }
            let height = (area.width * source_size.cy / source_size.cx).clamp(1, area.height.max(1));
            let width = (height * source_size.cx / source_size.cy).clamp(1, area.width.max(1));
            SetLayeredWindowAttributes(self.floating, 0, alpha, LWA_ALPHA);
            SetWindowPos(self.floating, HWND_TOPMOST, area.x, area.y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            let mut properties: DWM_THUMBNAIL_PROPERTIES = zeroed();
            properties.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY;
            properties.rcDestination = RECT { left: 0, top: 0, right: width, bottom: height };
            properties.opacity = 255;
            properties.fVisible = 1;
            DwmUpdateThumbnailProperties(token, &properties);
        }
    }
}
impl Drop for Overlays {
    fn drop(&mut self) {
        self.tray(false);
        self.shortcuts(false, &[]);
        self.preview(None, Bounds::default(), 0);
        for (_, window) in self.windows.drain() { drop_overlay(window); }
        drop_overlay(self.tip);
        if state::CONTROL.get() == self.control {
            state::CONTROL.set(null_mut());
            state::WAKE_PENDING.set(false);
            track_windows(std::iter::empty());
            changed_windows();
        }
        unsafe {
            if !self.tray_data.hIcon.is_null() { DestroyIcon(self.tray_data.hIcon); }
            for hook in self.hooks {
                if !hook.is_null() { UnhookWinEvent(hook); }
            }
            DestroyWindow(self.floating);
            DestroyWindow(self.control);
        }
    }
}

pub(crate) unsafe fn register(class: &str, procedure: WNDPROC) {
    let name = wide(class);
    let mut item: WNDCLASSW = zeroed();
    item.style = CS_DBLCLKS;
    item.hInstance = GetModuleHandleW(null());
    item.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    item.lpfnWndProc = procedure;
    item.lpszClassName = name.as_ptr();
    RegisterClassW(&item);
}
pub(super) unsafe fn make_window(class: &str, ex: u32, owner: HWND) -> HWND {
    CreateWindowExW(ex, wide(class).as_ptr(), wide(class).as_ptr(), WS_POPUP,
        0, 0, 1, 1, owner, null_mut(), GetModuleHandleW(null()), null())
}
fn create_overlay() -> HWND {
    unsafe {
        let window = make_window("WindowWeaveTab", WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED, null_mut());
        if !window.is_null() {
            let drop = Box::into_raw(Box::new(DropTarget { table: &DROP_VTABLE, references: 1, host: window, file: false, over: None, fired: false }));
            RegisterDragDrop(window, drop.cast());
            drop_release(drop);
        }
        window
    }
}
fn drop_overlay(window: HWND) {
    if window.is_null() { return; }
    state::VIEWS.with_borrow_mut(|views| views.remove(&id(window)));
    unsafe { RevokeDragDrop(window); DestroyWindow(window); }
}

unsafe extern "system" fn control_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        LAYOUT_MSG => {
            state::WAKE_PENDING.set(false);
            timer_tick(window, 0, 0, 0);
            0
        }
        WM_HOTKEY => { state::send(Event::Hotkey(wparam.saturating_sub(1))); 0 }
        TRAY_MSG if lparam as u32 == WM_LBUTTONUP => { state::send(Event::Settings); 0 }
        TRAY_MSG if lparam as u32 == WM_RBUTTONUP => {
            SetForegroundWindow(window);
            let point = cursor();
            let menu = CreatePopupMenu();
            let (open_label, exit_label) = state::TRAY_LABELS.with_borrow(Clone::clone);
            AppendMenuW(menu, MF_STRING, 1, wide(&open_label).as_ptr());
            AppendMenuW(menu, MF_STRING, 2, wide(&exit_label).as_ptr());
            let command = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, point.0, point.1, 0, window, null());
            PostMessageW(window, WM_NULL, 0, 0);
            DestroyMenu(menu);
            match command { 1 => state::send(Event::Settings), 2 => state::send(Event::Quit), _ => {} }
            0
        }
        _ => DefWindowProcW(window, message, wparam, lparam),
    }
}
unsafe extern "system" fn tab_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let x = lparam as i16 as i32;
    match message {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_ERASEBKGND => 1,
        WM_PAINT => { ValidateRect(window, null()); 0 }
        WM_LBUTTONDOWN => {
            state::send(Event::DismissHover);
            if let Some(Hit::Tab(tab)) = state::view(window).and_then(|view| view.hit(x)) {
                state::DRAG.with_borrow_mut(|drag| *drag = Some((window, tab, cursor(), false)));
                SetCapture(window);
            }
            0
        }
        WM_MOUSEMOVE => {
            let mut tracking = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0,
            };
            TrackMouseEvent(&mut tracking);
            if let Some(view) = state::view(window) {
                let mut point = POINT { x, y: (lparam >> 16) as i16 as i32 };
                if ClientToScreen(window, &mut point) != 0 {
                    state::send(Event::HoverAt(view.group, (point.x, point.y)));
                }
            }
            state::DRAG.with_borrow_mut(|drag| {
                if let Some((host, _, start, moved)) = drag.as_mut() {
                    if *host == window {
                        let point = cursor();
                        *moved |= (point.0 - start.0).abs() + (point.1 - start.1).abs() >= 7;
                    }
                }
            });
            0
        }
        WM_MOUSELEAVE => {
            if let Some(view) = state::view(window) { state::send(Event::LeaveHover(view.group)); }
            0
        }
        WM_CANCELMODE => {
            state::send(Event::DismissHover);
            state::DRAG.with_borrow_mut(|drag| {
                if drag.is_some_and(|d| d.0 == window) { *drag = None; }
            });
            DefWindowProcW(window, message, wparam, lparam)
        }
        WM_LBUTTONUP => {
            let press = state::DRAG.with_borrow_mut(Option::take);
            if let Some((_, tab, start, moved)) = press {
                ReleaseCapture();
                let point = cursor();
                let moved = moved || (point.0 - start.0).abs() + (point.1 - start.1).abs() >= 7;
                state::send(if moved { Event::Drop(tab, point) } else { Event::Select(tab) });
            } else if let Some(view) = state::view(window) {
                match view.hit(x) {
                    Some(Hit::Add) => {
                        state::MENU_CLOSED_AT.set(None);
                        state::send(Event::Add(view.selected));
                    }
                    Some(Hit::Close) => {
                        state::MENU_CLOSED_AT.set(None);
                        state::send(Event::Close(view.selected));
                    }
                    Some(Hit::Menu) => {
                        let just_dismissed = state::MENU_CLOSED_AT.get()
                            .is_some_and(|at| at.elapsed() < Duration::from_millis(350));
                        if !state::MENU_ACTIVE.get() && !just_dismissed {
                            state::send(Event::Menu(view.selected));
                        } else {
                            state::MENU_CLOSED_AT.set(None);
                        }
                    }
                    Some(Hit::Back) => {
                        state::MENU_CLOSED_AT.set(None);
                        state::send(Event::Scroll(view.anchor, -1));
                    }
                    Some(Hit::More) => {
                        state::MENU_CLOSED_AT.set(None);
                        state::send(Event::Scroll(view.anchor, 1));
                    }
                    _ => {}
                }
            }
            0
        }
        WM_LBUTTONDBLCLK | WM_MBUTTONUP | WM_RBUTTONUP => {
            state::send(Event::DismissHover);
            if let Some(view) = state::view(window) {
                match (message, view.hit(x)) {
                    (WM_LBUTTONDBLCLK, Some(Hit::Tab(tab))) => state::send(Event::Rename(tab)),
                    (WM_MBUTTONUP, Some(Hit::Tab(tab))) => state::send(Event::MiddleClose(tab)),
                    (WM_RBUTTONUP, Some(Hit::Tab(tab))) => state::send(Event::Menu(tab)),
                    (WM_RBUTTONUP, _) => state::send(Event::Menu(view.selected)),
                    _ => {}
                }
            }
            0
        }
        WM_MOUSEWHEEL => {
            if let Some(view) = state::view(window) {
                let delta = ((wparam >> 16) as i16).signum() as i32;
                state::send(Event::Scroll(view.anchor, -delta));
            }
            0
        }
        _ => DefWindowProcW(window, message, wparam, lparam),
    }
}

pub enum MenuItem<'a> {
    Action { id: u32, label: &'a str, checked: bool, enabled: bool },
    Submenu { label: &'a str, items: Vec<MenuItem<'a>> },
    Separator,
}

pub fn native_menu(items: &[MenuItem<'_>], point: (i32, i32)) -> u32 {
    unsafe fn append(menu: HMENU, items: &[MenuItem<'_>]) {
        for item in items {
            match item {
                MenuItem::Separator => { AppendMenuW(menu, MF_SEPARATOR, 0, null()); }
                MenuItem::Action { id, label, checked, enabled } => {
                    let mut flags = MF_STRING;
                    if *checked { flags |= MF_CHECKED; }
                    if !*enabled { flags |= MF_GRAYED; }
                    AppendMenuW(menu, flags, *id as usize, wide(label).as_ptr());
                }
                MenuItem::Submenu { label, items } => {
                    let submenu = CreatePopupMenu();
                    if !submenu.is_null() {
                        append(submenu, items);
                        AppendMenuW(menu, MF_POPUP, submenu as usize, wide(label).as_ptr());
                    }
                }
            }
        }
    }
    unsafe {
        let menu = CreatePopupMenu();
        append(menu, items);
        let clicked = WindowFromPoint(POINT { x: point.0, y: point.1 });
        let control = state::CONTROL.get();
        let owner = if owned(id(clicked)) {
            clicked
        } else if !control.is_null() {
            control
        } else {
            GetForegroundWindow()
        };
        if !owner.is_null() {
            SetForegroundWindow(owner);
        }
        state::MENU_ACTIVE.set(true);
        let result = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, point.0, point.1, 0, owner, null());
        state::MENU_ACTIVE.set(false);
        if !owner.is_null() {
            PostMessageW(owner, WM_NULL, 0, 0);
        }
        DestroyMenu(menu);
        state::MENU_CLOSED_AT.set((result == 0).then(Instant::now));
        result as u32
    }
}


pub fn owned(window: WindowId) -> bool {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(hwnd(window), &mut process); }
    process == std::process::id()
}
pub fn has_monitor(area: Bounds) -> bool {
    unsafe { !MonitorFromRect(&rect(area), MONITOR_DEFAULTTONULL).is_null() }
}
impl Overlays {
    pub fn tooltip(&mut self, text: Option<&str>, point: (i32,i32)) {
        unsafe {
            let Some(text) = text else {
                if IsWindowVisible(self.tip) != 0 { ShowWindow(self.tip, SW_HIDE); }
                return;
            };
            let mut screen: MONITORINFO = zeroed();
            screen.cbSize = size_of::<MONITORINFO>() as u32;
            let monitor = MonitorFromPoint(POINT { x: point.0, y: point.1 }, MONITOR_DEFAULTTONEAREST);
            if GetMonitorInfoW(monitor, &mut screen) == 0 { return; }
            let width = (text.chars().count() as i32 * 7 + 20).clamp(48, (screen.rcWork.right - screen.rcWork.left).max(48));
            let x = point.0.clamp(screen.rcWork.left, (screen.rcWork.right - width).max(screen.rcWork.left));
            let y = point.1.clamp(screen.rcWork.top, (screen.rcWork.bottom - 24).max(screen.rcWork.top));
            let area = Bounds { x, y, width, height: 24, ..Bounds::default() };
            let view = BarView { group: 0, area, full_height: area.height, anchor: 0, selected: 0, topmost: true, icons: false, file_activate: false,
                chips: vec![Chip { hit: Hit::Menu, width, text: text.to_owned(), exe: String::new(),
                    color: [44,62,69], alpha: 255, selected: true }] };
            update_bar(self.tip, &view);
        }
    }
}


#[cfg(test)]
pub fn test_move_size(window: WindowId, started: bool) {
    let event = if started { EVENT_SYSTEM_MOVESIZESTART } else { EVENT_SYSTEM_MOVESIZEEND };
    unsafe { window_event(null_mut(), event, hwnd(window), OBJID_WINDOW, 0, 0, 0); }
}

#[cfg(test)]
impl Overlays {
    pub fn test_bar_id(&self, group: GroupId) -> Option<WindowId> {
        self.windows.get(&group).copied().map(id)
    }

    pub fn test_hover_overlays(&self) -> (Option<WindowId>, bool) {
        unsafe {
            let preview = self.thumbnail.filter(|_| IsWindowVisible(self.floating) != 0).map(|(id, _)| id);
            (preview, IsWindowVisible(self.tip) != 0)
        }
    }

    pub fn test_hover_message(&self, group: GroupId, point: Option<(i32, i32)>) {
        state::send(match point {
            Some(point) => Event::HoverAt(group, point),
            None => Event::LeaveHover(group),
        });
    }

    pub fn test_double_click(&self, group: GroupId, point: (i32, i32)) {
        unsafe {
            let handle = self.windows[&group];
            let mut local = POINT { x: point.0, y: point.1 };
            ScreenToClient(handle, &mut local);
            let position = ((local.y as u16 as u32) << 16 | local.x as u16 as u32) as LPARAM;
            for message in [WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK, WM_LBUTTONUP] {
                SendMessageW(handle, message, 0, position);
            }
        }
    }
    pub fn test_click_group_tab(&self, group: GroupId, point: (i32, i32)) {
        unsafe {
            let handle = self.windows[&group];
            let mut local = POINT { x: point.0, y: point.1 };
            ScreenToClient(handle, &mut local);
            let position = ((local.y as u16 as u32) << 16 | local.x as u16 as u32) as LPARAM;
            SendMessageW(handle, WM_LBUTTONDOWN, 0, position);
            SendMessageW(handle, WM_LBUTTONUP, 0, position);
        }
    }
}

