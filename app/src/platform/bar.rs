use super::*;

fn rgb([red, green, blue]: [u8; 3]) -> u32 { red as u32 | (green as u32) << 8 | (blue as u32) << 16 }
pub fn windows_accent() -> [u8; 3] {
    unsafe {
        let mut color = 0;
        let mut opaque = 0;
        if DwmGetColorizationColor(&mut color, &mut opaque) >= 0 {
            [(color >> 16) as u8, (color >> 8) as u8, color as u8]
        } else { [76, 167, 153] }
    }
}
pub fn app_color(exe: &str) -> [u8; 3] {
    let mut rgba = [0u8; 4];
    unsafe {
        let mut icon = null_mut();
        if exe.is_empty() || ExtractIconExW(wide(exe).as_ptr(), 0, null_mut(), &mut icon, 1) == 0 || icon.is_null() {
            return [60, 87, 97];
        }
        let dc = CreateCompatibleDC(null_mut());
        let mut bitmap_info: BITMAPINFO = zeroed();
        bitmap_info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bitmap_info.bmiHeader.biWidth = 16;
        bitmap_info.bmiHeader.biHeight = -16;
        bitmap_info.bmiHeader.biPlanes = 1;
        bitmap_info.bmiHeader.biBitCount = 32;
        let mut pixels = null_mut();
        let bitmap = CreateDIBSection(dc, &bitmap_info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
        if !bitmap.is_null() && !pixels.is_null() {
            let old = SelectObject(dc, bitmap);
            DrawIconEx(dc, 0, 0, icon, 16, 16, 0, null_mut(), DI_NORMAL);
            let mut buckets = [[0u32; 4]; 64];
            for color in std::slice::from_raw_parts(pixels.cast::<[u8; 4]>(), 256) {
                let [blue, green, red, _] = *color;
                if red.max(green).max(blue) < 30 { continue; }
                let index = ((red >> 6) as usize) * 16 + ((green >> 6) as usize) * 4 + (blue >> 6) as usize;
                let bucket = &mut buckets[index];
                bucket[0] += red as u32;
                bucket[1] += green as u32;
                bucket[2] += blue as u32;
                bucket[3] += 1;
            }
            if let Some(peak) = buckets.iter().max_by_key(|item| item[3]).filter(|item| item[3] > 0) {
                for index in 0..3 { rgba[index] = (peak[index] / peak[3]).clamp(36, 230) as u8; }
                rgba[3] = 255;
            }
            SelectObject(dc, old);
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        DestroyIcon(icon);
    }
    if rgba[3] == 0 { [60,87,97] } else { [rgba[0], rgba[1], rgba[2]] }
}
pub const VAZIRMATN: &[u8] = include_bytes!("../../assets/Vazirmatn-Regular.ttf");

fn rtl_script(letter: char) -> bool {
    matches!(letter, '\u{0590}'..='\u{08ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}')
}
pub fn has_rtl_text(text: &str) -> bool { text.chars().any(rtl_script) }
fn reading_flags(text: &str) -> u32 {
    if text.chars().find(|c| c.is_alphabetic()).is_some_and(rtl_script) {
        DT_RTLREADING | DT_RIGHT
    } else {
        DT_LEFT
    }
}
pub(super) unsafe fn title_font_with_quality(size: i32, bold: bool, rtl: bool, cleartype: bool) -> HFONT {
    if rtl {
        static REGISTER_FONT: std::sync::Once = std::sync::Once::new();
        REGISTER_FONT.call_once(|| {
            let mut count = 0;
            AddFontMemResourceEx(VAZIRMATN.as_ptr().cast(), VAZIRMATN.len() as u32, null(), &mut count);
        });
    }
    let family = wide(if rtl { "Vazirmatn" } else { "Segoe UI" });
    let quality = if cleartype { CLEARTYPE_NATURAL_QUALITY } else { ANTIALIASED_QUALITY as u32 };
    CreateFontW(-size, 0, 0, 0, if bold { FW_SEMIBOLD } else { FW_NORMAL } as i32, 0, 0, 0,
        DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32,
        quality, DEFAULT_PITCH as u32, family.as_ptr())
}
unsafe fn title_font(size: i32, bold: bool, rtl: bool) -> HFONT {
    title_font_with_quality(size, bold, rtl, false)
}

#[cfg(test)]
pub fn title_mask(text: &str, size: i32, bold: bool) -> Option<([usize; 2], Vec<u8>)> {
    title_mask_wrapped(text, size, bold, None)
}

pub fn title_mask_wrapped(text: &str, size: i32, bold: bool, max_width: Option<i32>) -> Option<([usize; 2], Vec<u8>)> {
    // Windows shapes Persian glyphs and orders mixed-direction runs for both the tab bar
    // and the settings panel, whose normal text layout only supports left-to-right text.
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() { return None; }
        let font = title_font(size, bold, true);
        let old_font = SelectObject(dc, font);
        let base_flags = if max_width.is_some() { DT_WORDBREAK } else { DT_SINGLELINE };
        let flags = base_flags | DT_NOPREFIX | reading_flags(text);
        let text = wide(text);
        let mut area: RECT = RECT {
            left: 0,
            top: 0,
            right: max_width.map(|w| w.max(40)).unwrap_or(0),
            bottom: 0,
        };
        DrawTextW(dc, text.as_ptr(), -1, &mut area, flags | DT_CALCRECT);
        let width = (area.right - area.left + 4).clamp(4, 4096);
        let height = (area.bottom - area.top + 2).max(size + 2);
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let output = if bitmap.is_null() || bits.is_null() {
            None
        } else {
            let original = SelectObject(dc, bitmap);
            let pixels = (width * height) as usize;
            std::ptr::write_bytes(bits.cast::<u8>(), 0, pixels * 4);
            SetTextColor(dc, rgb([255; 3]));
            SetBkMode(dc, TRANSPARENT as i32);
            let mut layout = RECT { left: 2, top: 1, right: width - 2, bottom: height - 1 };
            let draw_flags = if max_width.is_some() { flags } else { flags | DT_VCENTER | DT_END_ELLIPSIS };
            DrawTextW(dc, text.as_ptr(), -1, &mut layout, draw_flags);
            GdiFlush();
            let rgba = std::slice::from_raw_parts(bits.cast::<[u8; 4]>(), pixels)
                .iter().flat_map(|pixel| [255, 255, 255, pixel[0]]).collect();
            SelectObject(dc, original);
            Some(([width as usize, height as usize], rgba))
        };
        if !bitmap.is_null() { DeleteObject(bitmap); }
        SelectObject(dc, old_font);
        DeleteObject(font);
        DeleteDC(dc);
        output
    }
}

pub(super) fn update_bar(window: HWND, view: &BarView) {
    let old = state::view(window);
    unsafe {
        if view.anchor != 0 && !overlay_anchor_visible(view.anchor) {
            ShowWindow(window, SW_HIDE);
            return;
        }
        let visible = IsWindowVisible(window) != 0;
        let pixels_changed = old.as_ref().is_none_or(|old| old.anchor != view.anchor ||
            old.chips != view.chips || old.icons != view.icons ||
            old.area.width != view.area.width || old.area.height != view.area.height ||
            old.full_height != view.full_height);
        if pixels_changed && !paint_surface(window, view) {
            ShowWindow(window, SW_HIDE);
            return;
        }
        if old.as_ref() != Some(view) {
            state::VIEWS.with_borrow_mut(|views| views.insert(id(window), view.clone()));
        }
        let moved = !pixels_changed && old.as_ref().is_some_and(|old| old.area != view.area);
        let above = GetWindow(hwnd(view.anchor), GW_HWNDPREV);
        let anchor_topmost = view.anchor == 0 || topmost(view.anchor);
        let insert_after = if !above.is_null() && topmost(id(above)) == anchor_topmost && above != window {
            above
        } else if anchor_topmost {
            HWND_TOPMOST
        } else if topmost(id(window)) {
            HWND_NOTOPMOST
        } else {
            HWND_TOP
        };
        let reorder = (view.anchor != 0 && above != window) || topmost(id(window)) != anchor_topmost;
        if moved || reorder || !visible {
            let mut flags = SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOOWNERZORDER;
            if !moved { flags |= SWP_NOMOVE; }
            if !reorder { flags |= SWP_NOZORDER; }
            if !visible { flags |= SWP_SHOWWINDOW; }
            if SetWindowPos(window, insert_after, view.area.x, view.area.y, 0, 0, flags) == 0 {
                ShowWindow(window, SW_HIDE);
            }
        }
        if old.as_ref() != Some(view) || reorder || !visible {
            crate::diagnostics::bar("present", view, id(window), IsWindowVisible(window) != 0, reorder);
        }
    }
}

unsafe fn paint_surface(window: HWND, view: &BarView) -> bool {
    let _timing = crate::diagnostics::Timing::start(crate::diagnostics::Phase::BarPaint);
    let Bounds { x, y, width, height, .. } = view.area;
    let full_height = view.full_height.max(height).max(2);
    let dc = CreateCompatibleDC(null_mut());
    if dc.is_null() { return false; }
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = width;
    info.bmiHeader.biHeight = -full_height;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let mut bits = null_mut();
    let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bitmap.is_null() {
        DeleteDC(dc);
        return false;
    }
    let old_bitmap = SelectObject(dc, bitmap);
    std::ptr::write_bytes(bits.cast::<u8>(), 0, width as usize * full_height as usize * 4);
    draw_chips(dc, view, full_height);
    GdiFlush();
    // GDI draws the RGB channels. Shape mask + active underline + premultiplied BGRA alpha are applied below.
    let pixels = std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), width as usize * full_height as usize);
    let h = full_height as f32;
    let slant = (h * 0.22).clamp(4.0, 6.0);
    let is_tooltip = view.group == 0;
    let first_tab_idx = (!is_tooltip).then(|| view.chips.iter().position(|c| matches!(c.hit, Hit::Tab(_)))).flatten();
    let last_tab_idx = (!is_tooltip).then(|| view.chips.iter().rposition(|c| matches!(c.hit, Hit::Tab(_)))).flatten();
    for (row_idx, row) in pixels.chunks_exact_mut(width as usize).enumerate() {
        let fy_row = row_idx as f32;
        let mut left = 0usize;
        for (chip_idx, chip) in view.chips.iter().enumerate() {
            let w = chip.width.max(1);
            let right = (left + w as usize).min(row.len());
            let (fill, border, accent) = chip_palette(chip, is_tooltip);
            let is_tab = !is_tooltip && matches!(chip.hit, Hit::Tab(_));
            let is_first_tab = Some(chip_idx) == first_tab_idx;
            let is_last_tab = Some(chip_idx) == last_tab_idx;
            for (dx, pixel) in row[left..right].iter_mut().enumerate() {
                let fx = dx as f32 + 0.5;
                let fy = fy_row + 0.5;
                let fw = w as f32;
                let shape_alpha = if is_tooltip {
                    if row_idx == 0 || row_idx + 1 >= full_height as usize || dx == 0 || dx + 1 >= w as usize {
                        blend_pixel(pixel, border, 200);
                    }
                    255
                } else if is_tab {
                    let left_inset = if is_first_tab {
                        slant * (1.0 - (fy / h).clamp(0.0, 1.0))
                    } else {
                        0.0
                    };
                    let left_dist = fx - left_inset;
                    let right_dist = fw - fx;
                    let top_dist = fy;
                    let edge_cov = left_dist.clamp(0.0, 1.0)
                        .min(right_dist.clamp(0.0, 1.0))
                        .min(top_dist.clamp(0.0, 1.0));
                    if edge_cov > 0.0 {
                        let on_left = if is_first_tab { left_dist < 1.1 } else { dx == 0 };
                        let on_right = is_last_tab && dx + 1 >= w as usize;
                        let on_top = fy < 1.0;
                        let on_active_line = chip.selected && row_idx + 2 >= full_height as usize;
                        let on_inactive_bottom = !chip.selected && row_idx + 1 >= full_height as usize;
                        if on_active_line {
                            *pixel = [accent[2], accent[1], accent[0], 0];
                        } else if on_left || on_right || on_top || on_inactive_bottom {
                            blend_pixel(pixel, border, 200);
                        }
                    }
                    (edge_cov * 255.0).round() as u8
                } else {
                    let pad_x = 2.0f32;
                    let pad_y = 2.5f32;
                    if fw > pad_x * 2.0 + 4.0 && h > pad_y * 2.0 + 4.0 {
                        let rx = (fx - pad_x).min((fw - pad_x) - fx);
                        let ry = (fy - pad_y).min((h - pad_y) - fy);
                        let cov = rx.clamp(0.0, 1.0).min(ry.clamp(0.0, 1.0));
                        if cov > 0.0 && (rx < 1.05 || ry < 1.05) {
                            blend_pixel(pixel, border, 175);
                        } else if cov == 0.0 {
                            *pixel = [fill[2], fill[1], fill[0], 0];
                        }
                        (cov * 255.0).round() as u8
                    } else {
                        255
                    }
                };
                let final_alpha = ((u16::from(shape_alpha) * u16::from(chip.alpha) + 127) / 255) as u8;
                if final_alpha == 0 {
                    *pixel = [0, 0, 0, 0];
                } else if final_alpha < 255 {
                    for channel in &mut pixel[..3] {
                        *channel = ((u16::from(*channel) * u16::from(final_alpha) + 127) / 255) as u8;
                    }
                    pixel[3] = final_alpha;
                } else {
                    pixel[3] = 255;
                }
            }
            left = right;
        }
    }
    let point = POINT { x, y };
    let src_y = (full_height - height).max(0);
    let source = POINT { x: 0, y: src_y };
    let size = SIZE { cx: width, cy: height };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    let shown = UpdateLayeredWindow(window, null_mut(), &point, &size, dc, &source, 0, &blend, ULW_ALPHA) != 0;
    SelectObject(dc, old_bitmap);
    DeleteObject(bitmap);
    DeleteDC(dc);
    shown
}

fn blend_pixel(pixel: &mut [u8; 4], rgb_val: [u8; 3], amount: u16) {
    let inv = 255 - amount;
    pixel[0] = ((u16::from(pixel[0]) * inv + u16::from(rgb_val[2]) * amount + 127) / 255) as u8;
    pixel[1] = ((u16::from(pixel[1]) * inv + u16::from(rgb_val[1]) * amount + 127) / 255) as u8;
    pixel[2] = ((u16::from(pixel[2]) * inv + u16::from(rgb_val[0]) * amount + 127) / 255) as u8;
}

fn mix_rgb(a: [u8; 3], b: [u8; 3], b_weight: u16) -> [u8; 3] {
    let a_weight = 255 - b_weight;
    [
        ((u16::from(a[0]) * a_weight + u16::from(b[0]) * b_weight + 127) / 255) as u8,
        ((u16::from(a[1]) * a_weight + u16::from(b[1]) * b_weight + 127) / 255) as u8,
        ((u16::from(a[2]) * a_weight + u16::from(b[2]) * b_weight + 127) / 255) as u8,
    ]
}

pub(super) fn rgb_luma(color: [u8; 3]) -> u32 {
    (u32::from(color[0]) * 299 + u32::from(color[1]) * 587 + u32::from(color[2]) * 114) / 1000
}

pub(super) fn chip_palette(chip: &Chip, is_tooltip: bool) -> ([u8; 3], [u8; 3], [u8; 3]) {
    if is_tooltip {
        return (chip.color, [120, 148, 156], [137, 241, 214]);
    }
    if !matches!(chip.hit, Hit::Tab(_)) {
        return ([29, 41, 47], [68, 92, 100], [137, 241, 214]);
    }
    let fill = if chip.selected {
        mix_rgb([36, 49, 55], chip.color, 52)
    } else {
        mix_rgb([21, 30, 35], chip.color, 26)
    };
    let border = if chip.selected {
        mix_rgb(fill, [142, 178, 186], 85)
    } else {
        mix_rgb(fill, [70, 92, 100], 95)
    };
    let accent = [137, 241, 214];
    (fill, border, accent)
}

unsafe fn draw_chips(dc: HDC, view: &BarView, full_height: i32) {
    let height = full_height;
    let font_size = (height * 54 / 100).max(11);
    let font = title_font_with_quality(font_size, false, false, true);
    let old_font = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    let mut x = 0;
    let slant = (height * 22 / 100).clamp(4, 6);
    let is_tooltip = view.group == 0;
    let first_tab_idx = (!is_tooltip).then(|| view.chips.iter().position(|c| matches!(c.hit, Hit::Tab(_)))).flatten();
    for (chip_idx, chip) in view.chips.iter().enumerate() {
        let (fill, _, _) = chip_palette(chip, is_tooltip);
        let area = RECT { left: x, top: 0, right: x + chip.width, bottom: height };
        let background = CreateSolidBrush(rgb(fill));
        FillRect(dc, &area, background);
        DeleteObject(background);

        let is_tab = !is_tooltip && matches!(chip.hit, Hit::Tab(_));
        let is_first_tab = Some(chip_idx) == first_tab_idx;
        let left_pad = if is_first_tab { slant + 5 } else { 7 };
        let mut label = if is_tab {
            RECT { left: x + left_pad, right: (area.right - 5).max(x + left_pad + 4), ..area }
        } else if is_tooltip {
            RECT { left: x + 6, right: (area.right - 6).max(x + 8), ..area }
        } else {
            area
        };
        if is_tab && view.icons && !chip.exe.is_empty() && chip.width > height * 2 {
            let mut icon = null_mut();
            if ExtractIconExW(wide(&chip.exe).as_ptr(), 0, null_mut(), &mut icon, 1) > 0 && !icon.is_null() {
                let size = (height - 8).clamp(13, 16);
                let icon_x = x + if is_first_tab { slant + 4 } else { 5 };
                DrawIconEx(dc, icon_x, (height - size) / 2, icon, size, size, 0, null_mut(), DI_NORMAL);
                DestroyIcon(icon);
                label.left += size + 4;
            }
        }
        let text_color = if rgb_luma(fill) >= 145 {
            [24, 29, 34]
        } else if chip.selected {
            [242, 250, 248]
        } else {
            [196, 214, 216]
        };
        SetTextColor(dc, rgb(text_color));
        let align = if is_tab || is_tooltip {
            DT_LEFT
        } else {
            DT_CENTER
        };
        DrawTextW(dc, wide(&chip.text).as_ptr(), -1, &mut label,
            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX | align);
        x += chip.width;
    }
    SelectObject(dc, old_font);
    DeleteObject(font);
}

pub fn overlay_hit(view: &BarView, point: (i32,i32)) -> Option<Hit> {
    view.area.contains(point).then(|| view.hit(point.0 - view.area.x)).flatten()
}

