use super::*;

fn visual_rect(window: HWND) -> Option<Bounds> {
    unsafe {
        let outer = outer_frame(id(window))?;
        if IsIconic(window) != 0 { return Some(outer); }
        let mut frame: RECT = zeroed();
        let status = DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS as u32, (&mut frame as *mut RECT).cast(), size_of::<RECT>() as u32);
        if status < 0 { return Some(outer); }
        let frame = bounds(frame);
        let dpi = GetDpiForWindow(window).max(96);
        let inset = (GetSystemMetricsForDpi(SM_CXFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)) * 2;
        let coherent = frame.usable() && frame.x >= outer.x - 1 && frame.y >= outer.y - 1 &&
            frame.right() <= outer.right() + 1 && frame.bottom() <= outer.bottom() + 1 &&
            [frame.x - outer.x, frame.y - outer.y, outer.right() - frame.right(), outer.bottom() - frame.bottom()]
                .into_iter().all(|edge| edge <= inset);
        if coherent { Some(frame) } else { Some(outer) }
    }
}
pub fn frame(window: WindowId) -> Option<Bounds> {
    let handle = hwnd(window);
    let mut frame = visual_rect(handle)?;
    unsafe {
        frame.maximized = IsZoomed(handle) != 0;
        frame.minimized = IsIconic(handle) != 0;
    }
    Some(frame)
}

pub fn chrome_fullscreen(window: WindowId) -> bool {
    chrome_fullscreen_style(unsafe { GetWindowLongPtrW(hwnd(window), GWL_STYLE) } as u32)
}

fn chrome_fullscreen_style(style: u32) -> bool { style & (WS_CAPTION | WS_THICKFRAME) == 0 }

fn application_fullscreen(chrome: bool, style: u32, frame: Bounds, monitor: Bounds) -> bool {
    if frame.minimized || frame.x > monitor.x + 1 || frame.right() < monitor.right() - 1 ||
        frame.bottom() < monitor.bottom() - 1 {
        return false;
    }
    // Chrome can keep WS_MAXIMIZE in F11, including below a reserved row.
    if chrome { return chrome_fullscreen_style(style); }
    !frame.maximized && frame.y <= monitor.y + 1 && chrome_fullscreen_style(style)
}

#[cfg(test)]
#[test]
fn distinguishes_native_maximize_from_internal_fullscreen() {
    let monitor = Bounds { width: 1920, height: 1080, ..Bounds::default() };
    let maximized = Bounds { maximized: true, ..monitor };
    assert!(!application_fullscreen(false, WS_OVERLAPPEDWINDOW, maximized, monitor));
    assert!(!application_fullscreen(false, WS_POPUP, maximized, monitor));
    assert!(application_fullscreen(false, WS_POPUP, monitor, monitor));
    assert!(application_fullscreen(true, WS_POPUP, Bounds { y: 26, height: 1054, ..maximized }, monitor));
}

pub fn refresh_geometry(window: &mut Window) -> bool {
    let handle = hwnd(window.id);
    let Some(frame) = frame(window.id) else { return false; };
    unsafe {
        let Some(monitor) = monitor_info(MonitorFromWindow(handle, MONITOR_DEFAULTTONEAREST)) else { return false; };
        let Some(placement) = placement(handle) else { return false; };
        let style = GetWindowLongPtrW(handle, GWL_STYLE) as u32;
        window.frame = frame;
        window.monitor = bounds(monitor.rcMonitor);
        window.work = bounds(monitor.rcWork);
        window.normal = bounds(placement.rcNormalPosition);
        let (x, y) = workspace_offset(handle, &monitor);
        window.normal.x += x;
        window.normal.y += y;
        let dpi = GetDpiForWindow(handle);
        window.dpi = if dpi == 0 { 96 } else { dpi };
        window.visible = !frame.minimized && IsWindowVisible(handle) != 0;
        window.fullscreen = application_fullscreen(window.chrome(), style, frame, window.monitor);
        true
    }
}

pub(super) unsafe fn monitor_info(handle: HMONITOR) -> Option<MONITORINFO> {
    let mut monitor: MONITORINFO = zeroed();
    monitor.cbSize = size_of::<MONITORINFO>() as u32;
    (GetMonitorInfoW(handle, &mut monitor) != 0).then_some(monitor)
}

pub(super) unsafe fn placement(handle: HWND) -> Option<WINDOWPLACEMENT> {
    let mut placement: WINDOWPLACEMENT = zeroed();
    placement.length = size_of::<WINDOWPLACEMENT>() as u32;
    (GetWindowPlacement(handle, &mut placement) != 0).then_some(placement)
}

unsafe fn workspace_offset(handle: HWND, monitor: &MONITORINFO) -> (i32, i32) {
    if GetWindowLongPtrW(handle, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 {
        (0, 0)
    } else {
        (monitor.rcWork.left - monitor.rcMonitor.left, monitor.rcWork.top - monitor.rcMonitor.top)
    }
}

pub fn outer_frame(window: WindowId) -> Option<Bounds> {
    let mut outer: RECT = unsafe { zeroed() };
    (unsafe { GetWindowRect(hwnd(window), &mut outer) } != 0).then(|| bounds(outer))
}

unsafe fn outer_for_visual(window: WindowId, target: Bounds) -> Bounds {
    let Some(outer) = outer_frame(window) else { return target; };
    let Some(frame) = frame(window).filter(|frame| !frame.minimized && frame.usable()) else { return target; };
    let left = (frame.x - outer.x).clamp(0, 40);
    let top = (frame.y - outer.y).clamp(0, 40);
    let right = (outer.right() - frame.right()).clamp(0, 40);
    let bottom = (outer.bottom() - frame.bottom()).clamp(0, 40);
    Bounds { x: target.x - left, y: target.y - top, width: target.width + left + right,
        height: target.height + top + bottom, ..Bounds::default() }
}

pub fn uses_custom_gpu_frame(window: &Window) -> bool {
    window.class.starts_with("Chrome_WidgetWin_")
        || matches!(
            window.class.as_str(),
            "ApplicationFrameWindow" | "WinUIDesktopWin32WindowClass" | "Tauri Window"
        )
}

/// Schedules an asynchronous repaint after restoring a minimized or maximized window
/// without sending SWP_FRAMECHANGED or synchronous RDW_UPDATENOW | RDW_ALLCHILDREN across
/// processes, which on Windows 10 x64 causes Chrome's parent HWND brush to cover its DComp child.
pub(super) unsafe fn refresh_gpu_surface(handle: HWND) {
    if IsWindow(handle) == 0 || IsIconic(handle) != 0 { return; }
    InvalidateRect(handle, null(), 0);
}

pub fn move_visual(window: WindowId, visible: Bounds) -> bool {
    resize_visual(window, visible, None)
}

pub fn move_visual_async(window: WindowId, visible: Bounds) -> bool {
    if !visible.usable() || !has_monitor(visible) || minimized(window) { return false; }
    unsafe {
        let handle = hwnd(window);
        if IsIconic(handle) != 0 || IsZoomed(handle) != 0 { return false; }
        let outer = outer_for_visual(window, visible);
        if outer_frame(window) == Some(outer) { return true; }
        SetWindowPos(handle, null_mut(), outer.x, outer.y, outer.width, outer.height,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS) != 0
    }
}

pub fn place_open_row_restored(window: WindowId, visible: Bounds) -> bool {
    if !visible.usable() || !has_monitor(visible) || minimized(window) { return false; }
    unsafe {
        let handle = hwnd(window);
        let was_zoomed = IsZoomed(handle) != 0;
        if was_zoomed {
            if let Some(mut wp) = placement(handle) {
                let outer = outer_for_visual(window, visible);
                let area = rect(outer);
                if let Some(monitor) = monitor_info(MonitorFromRect(&area, MONITOR_DEFAULTTONEAREST)) {
                    let (x, y) = workspace_offset(handle, &monitor);
                    wp.rcNormalPosition = rect(Bounds { x: outer.x - x, y: outer.y - y, ..outer });
                    wp.flags = 0;
                    wp.showCmd = SW_SHOWNOACTIVATE as u32;
                    SetWindowPlacement(handle, &wp);
                }
            }
        }
        let moved = move_visual(window, visible);
        if was_zoomed {
            refresh_gpu_surface(handle);
        }
        moved
    }
}

pub fn restore_maximized_reservation(window: WindowId, normal: Option<Bounds>) -> bool {
    unsafe {
        let handle = hwnd(window);
        let Some(mut wp) = placement(handle) else { return false; };
        if let Some(normal) = normal.filter(|bounds| bounds.usable()) {
            wp.rcNormalPosition = rect(normal);
        }
        wp.flags = WPF_RESTORETOMAXIMIZED;
        wp.showCmd = if IsIconic(handle) != 0 { SW_SHOWMINNOACTIVE } else { SW_MAXIMIZE } as u32;
        SetWindowPlacement(handle, &wp) != 0
    }
}

pub fn move_for_open_row(window: WindowId, visible: Bounds, maximized: bool, chrome_fullscreen: Option<bool>) -> bool {
    resize_visual(window, visible, Some((maximized, chrome_fullscreen)))
}

pub fn normal_position(window: WindowId) -> Option<Bounds> {
    unsafe { placement(hwnd(window)).map(|placement| bounds(placement.rcNormalPosition)) }
}

pub fn restore_normal_position(window: WindowId, normal: Bounds) {
    if !normal.usable() { return; }
    unsafe {
        let handle = hwnd(window);
        if let Some(mut placement) = placement(handle).filter(|p| bounds(p.rcNormalPosition) != normal) {
            placement.rcNormalPosition = rect(normal);
            SetWindowPlacement(handle, &placement);
        }
    }
}

pub fn normal_position_for_visual(window: WindowId, target: Bounds) -> Option<Bounds> {
    unsafe {
        let outer = outer_for_visual(window, target);
        let monitor = monitor_info(MonitorFromRect(&rect(outer), MONITOR_DEFAULTTONEAREST))?;
        let (x, y) = workspace_offset(hwnd(window), &monitor);
        Some(Bounds { x: outer.x - x, y: outer.y - y, ..outer })
    }
}

pub fn work_for_bounds(area: Bounds) -> Option<Bounds> {
    unsafe { monitor_info(MonitorFromRect(&rect(area), MONITOR_DEFAULTTONULL)).map(|info| bounds(info.rcWork)) }
}

pub fn monitor_for_bounds(area: Bounds) -> Option<Bounds> {
    unsafe { monitor_info(MonitorFromRect(&rect(area), MONITOR_DEFAULTTONEAREST)).map(|info| bounds(info.rcMonitor)) }
}

fn resize_visual(window: WindowId, visible: Bounds, open_row_state: Option<(bool, Option<bool>)>) -> bool {
    if !visible.usable() || !has_monitor(visible) || minimized(window) { return false; }
    unsafe {
        let handle = hwnd(window);
        let mut correction = (0, 0);
        for _ in 0..2 {
            let mut outer = outer_for_visual(window, visible);
            outer.x += correction.0;
            outer.y += correction.1;
            let mut flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER;
            if IsIconic(handle) != 0 { return false; }
            if let Some((maximized, fullscreen)) = open_row_state {
                // Restore Down can change the style while these rectangles are being read.
                let style = GetWindowLongPtrW(handle, GWL_STYLE) as u32;
                if style & WS_MINIMIZE != 0 || (style & WS_MAXIMIZE != 0) != maximized ||
                    fullscreen.is_some_and(|fullscreen| chrome_fullscreen_style(style) != fullscreen) {
                    return false;
                }
                if maximized || fullscreen == Some(true) { flags |= SWP_NOSENDCHANGING; }
            }
            if outer_frame(window) == Some(outer) { return true; }
            if SetWindowPos(handle, null_mut(), outer.x, outer.y, outer.width, outer.height, flags) == 0 {
                return false;
            }
            if open_row_state.is_none_or(|(maximized, fullscreen)| !maximized && fullscreen != Some(true)) {
                // Some windows adjust the requested outer origin in WM_WINDOWPOSCHANGING.
                if let Some(actual) = outer_frame(window).filter(|actual| {
                    actual.width == outer.width && actual.height == outer.height &&
                        actual.x.abs_diff(outer.x) <= 4 && actual.y.abs_diff(outer.y) <= 4
                }) {
                    correction = (outer.x - actual.x, outer.y - actual.y);
                }
            }
            // Moving to another DPI can change the border during SetWindowPos.
        }
        frame(window).is_some_and(|frame| frame.same_rect(visible, 1))
    }
}

pub(super) struct Region(pub(super) HRGN);
impl Region {
    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Option<Self> {
        let handle = unsafe { CreateRectRgn(left, top, right, bottom) };
        (!handle.is_null()).then_some(Self(handle))
    }
    pub(super) fn window(window: HWND) -> Option<Self> {
        let region = Self::rect(0, 0, 0, 0)?;
        (unsafe { GetWindowRgn(window, region.0) } != 0).then_some(region)
    }
    fn apply(self, window: HWND) -> bool {
        if unsafe { SetWindowRgn(window, self.0, 1) } == 0 { return false; }
        std::mem::forget(self); // Windows owns the region after a successful call.
        true
    }
}
impl Drop for Region {
    fn drop(&mut self) { unsafe { DeleteObject(self.0); } }
}

// Only trim the top resize border that would otherwise show in the reserved row.
pub struct RowClip {
    original: Option<Region>,
    applied: Region,
    size: (i32, i32),
    top: i32,
}

impl RowClip {
    pub fn update(slot: &mut Option<Self>, window: WindowId, row: Option<Bounds>) {
        let handle = hwnd(window);
        let clip = row.zip(outer_frame(window)).and_then(|(row, outer)| {
            let top = row.bottom() - outer.y;
            let visible = frame(window)?;
            (outer.usable() && !visible.minimized && top > 0 && top < outer.height &&
                row.bottom() <= visible.y + 1 && outer.y < row.bottom() && outer.bottom() > row.y)
                .then_some(((outer.width, outer.height), top))
        });
        Self::set(slot, handle, clip);
    }

    pub fn before_maximize(slot: &mut Option<Self>, window: &Window, row_height: i32) {
        let dpi = window.dpi;
        let inset = unsafe { GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) };
        let outer = outer_frame(window.id).unwrap_or(window.normal);
        let size = (outer.width.max(window.work.width + 2 * inset), outer.height.max(window.work.height + 2 * inset));
        let top = row_height + inset;
        if top < size.1 && size.0 > 0 { Self::set(slot, hwnd(window.id), Some((size, top))); }
    }

    fn set(slot: &mut Option<Self>, handle: HWND, clip: Option<((i32, i32), i32)>) {
        if clip.is_none() && slot.is_none() { return; }
        let current = Region::window(handle);
        let installed = slot.as_ref().is_some_and(|previous| previous.is_applied(current.as_ref()));
        let Some((size, top)) = clip else {
            if let Some(previous) = slot.as_ref() {
                if !installed || previous.restore(handle) { *slot = None; }
            }
            return;
        };
        if installed && slot.as_ref().is_some_and(|previous| previous.size == size && previous.top == top) {
            return;
        }
        let original = if installed { slot.as_ref().and_then(|previous| previous.original.as_ref()) } else { current.as_ref() };
        let (Some(applied), Some(copy)) = (Region::rect(0, top, size.0, size.1), Region::rect(0, 0, 0, 0)) else { return; };
        unsafe {
            if let Some(original) = original {
                let result = CombineRgn(applied.0, applied.0, original.0, RGN_AND);
                if result == ERROR || result == NULLREGION as i32 {
                    if installed && slot.as_ref().is_some_and(|previous| previous.restore(handle)) { *slot = None; }
                    return;
                }
            }
            if CombineRgn(copy.0, applied.0, null_mut(), RGN_COPY) == ERROR { return; }
        }
        if copy.apply(handle) {
            let original = if installed { slot.take().and_then(|previous| previous.original) } else { current };
            *slot = Some(Self { original, applied, size, top });
        } else if installed && slot.as_ref().is_some_and(|previous| previous.restore(handle)) {
            *slot = None;
        }
    }

    fn is_applied(&self, current: Option<&Region>) -> bool {
        current.is_some_and(|region| unsafe { EqualRgn(region.0, self.applied.0) != 0 })
    }

    fn restore(&self, window: HWND) -> bool {
        if let Some(original) = &self.original {
            let Some(copy) = Region::rect(0, 0, 0, 0) else { return false; };
            if unsafe { CombineRgn(copy.0, original.0, null_mut(), RGN_COPY) } == ERROR { return false; }
            copy.apply(window)
        } else {
            unsafe { SetWindowRgn(window, null_mut(), 1) != 0 }
        }
    }
}

pub fn place(window: WindowId, target: Bounds, allow_activation: bool) -> bool {
    if !target.usable() || !has_monitor(target) { return false; }
    let Some(current) = frame(window) else { return false; };
    if !current.maximized && !current.minimized && !target.maximized && !target.minimized {
        return move_visual(window, target);
    }
    // A background join must not restore or maximize a member into the foreground.
    if !allow_activation && foreground() != window { return false; }
    unsafe {
        let handle = hwnd(window);
        if current.minimized && !target.minimized {
            ShowWindow(handle, if target.maximized { SW_SHOWMAXIMIZED } else { SW_SHOWNOACTIVATE });
            let placed = if target.maximized { true } else { move_visual(window, target) };
            refresh_gpu_surface(handle);
            return placed;
        }
        let Some(mut placement) = placement(handle) else { return false; };
        let outer = if target.maximized || target.minimized { target } else { outer_for_visual(window, target) };
        let area = rect(outer);
        let Some(monitor) = monitor_info(MonitorFromRect(&area, MONITOR_DEFAULTTONEAREST)) else { return false; };
        let (x, y) = workspace_offset(handle, &monitor);
        let normal = rect(Bounds { x: outer.x - x, y: outer.y - y, ..outer });
        let old = bounds(placement.rcNormalPosition);
        let restore_maximized = if current.minimized { placement.flags & WPF_RESTORETOMAXIMIZED != 0 } else { current.maximized };
        if current.minimized == target.minimized && restore_maximized == target.maximized && old == bounds(normal) { return false; }
        placement.rcNormalPosition = normal;
        placement.flags = if target.minimized && target.maximized { WPF_RESTORETOMAXIMIZED } else { 0 };
        placement.showCmd = if target.minimized { SW_SHOWMINNOACTIVE } else if target.maximized { SW_MAXIMIZE } else { SW_SHOWNOACTIVATE } as u32;
        let ok = SetWindowPlacement(handle, &placement) != 0;
        if ok && !target.minimized && (current.minimized || current.maximized != target.maximized) {
            refresh_gpu_surface(handle);
        }
        ok
    }
}
pub fn still_visible(window: WindowId) -> bool { unsafe { IsWindowVisible(hwnd(window)) != 0 } }
pub fn overlay_anchor_visible(window: WindowId) -> bool {
    unsafe {
        let handle = hwnd(window);
        let mut cloak = 0u32;
        IsWindowVisible(handle) != 0 && IsIconic(handle) == 0 &&
            (DwmGetWindowAttribute(handle, DWMWA_CLOAKED as u32, (&mut cloak as *mut u32).cast(),
                size_of::<u32>() as u32) < 0 || cloak == 0)
    }
}
pub fn topmost(window: WindowId) -> bool {
    unsafe { GetWindowLongPtrW(hwnd(window), GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 }
}
pub fn minimized(window: WindowId) -> bool { unsafe { IsIconic(hwnd(window)) != 0 } }
pub fn minimize(window: WindowId) -> bool { unsafe { ShowWindowAsync(hwnd(window), SW_SHOWMINNOACTIVE) != 0 } }
pub fn lower(window: WindowId) {
    if window == foreground() || topmost(window) { return; }
    unsafe { SetWindowPos(hwnd(window), HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER); }
}
