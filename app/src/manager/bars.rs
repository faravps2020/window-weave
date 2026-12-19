use super::*;

impl Manager {
    pub(super) fn dismiss_hover(&mut self) {
        self.hover = None;
        self.hover_blocked_at = self.hover_point.take().map(|(_, point)| point)
            .or(self.hover_blocked_at).or_else(|| Some(win::cursor()));
        self.platform.preview(None, Bounds::default(), 0);
        self.platform.tooltip(None, (0, 0));
    }

    pub(super) fn update_bars(&mut self, _root_visible: bool, dragging: Option<WindowId>) {
        let _timing = diagnostics::Timing::start(diagnostics::Phase::Bars);
        let focus = win::foreground();
        let pointer = win::cursor();
        if self.hover_focus != focus {
            self.hover_focus = focus;
            self.dismiss_hover();
        }
        let mut bars = Vec::new();
        let foreground_group = self.entries.get(&focus).map(|entry| entry.group);
        for (&group_id, group) in &self.groups {
            let Some(entry) = self.entries.get(&group.current) else { continue; };
            let window = &entry.window;
            if !self.shows_tabs(group) || !window.current || !window.visible || !win::same_window(window) ||
                !win::overlay_anchor_visible(window.id) { continue; }
            let height = bar_height(window.dpi);
            let reserved = self.reserved.get(&window.id).filter(|record| record.applied);
            let moving = self.moving.contains(&window.id);
            let open_row = if moving {
                open_row_bounds(window, Some(window.frame), false)
                    .and_then(|(_, row, _, _)| (row.bottom() == window.frame.y).then_some(row))
            } else {
                reserved.filter(|record| window.frame.same_rect(record.target, 1))
                    .map(|record| Bounds { y: record.target.y - height, height, ..record.target })
            };
            let mode = match self.tab_bar_mode(group) {
                Mode::Reserved if open_row.is_none() => Mode::Overlay,
                mode => mode,
            };
            let edge = window.frame.y - height < window.monitor.y;
            let adjacent = self.settings.behavior.adjacent && self.entries.values().any(|other| other.group != entry.group &&
                other.window.current && other.window.visible &&
                (other.window.frame.bottom() - window.frame.y).abs() <= 14 &&
                other.window.frame.x < window.frame.right() && other.window.frame.right() > window.frame.x);
            let area = match (mode, open_row) {
                (Mode::Overlay, _) if window.fullscreen || window.frame.maximized || edge => Bounds {
                    x: window.monitor.x, y: window.monitor.y, width: window.monitor.width, height, ..Bounds::default()
                },
                (Mode::Reserved, Some(row)) => Bounds {
                    width: (row.width - (72 * window.dpi as i32 / 96)).max(1), ..row
                },
                _ => Bounds { x: window.frame.x.max(window.monitor.x), y: (window.frame.y - height).max(window.monitor.y),
                    width: window.frame.width.min(window.monitor.right() - window.frame.x.max(window.monitor.x)), height, ..Bounds::default() }
            };
            let mut chips = Vec::new();
            let appearance = &self.settings.appearance;
            let scale = |dip: i32| dip * window.dpi as i32 / 96;
            let button_width = scale(20);
            let overflow_minimum = scale(85);
            let mixed = group.tabs.iter().filter_map(|id| self.entries.get(id))
                .any(|other| !other.window.exe.eq_ignore_ascii_case(&window.exe));
            let add = appearance.new_button && (!appearance.hide_mixed_add || !mixed) && (!appearance.hide_single_add || group.tabs.len() != 1);
            let mut available = area.width - button_width * (1 + add as i32 + appearance.close_button as i32);
            if available < 20 { continue; }
            if group.scroll > 0 {
                chips.push(button(Hit::Back, "‹", button_width));
                available -= button_width;
            }
            let mut count = 0;
            for &tab in group.tabs.iter().skip(group.scroll) {
                let Some(other) = self.entries.get(&tab) else { continue; };
                let text = truncate_tab_title(&self.title(tab), appearance.max_title_chars);
                let needed = scale((text.chars().count() as i32 * 7 + 28 + if appearance.icons { 20 } else { 0 })
                    .clamp(60, (appearance.max_width as i32).max(60)));
                let last = group.scroll + count + 1 == group.tabs.len();
                let room = available - if last { 0 } else { button_width };
                if room < overflow_minimum && count > 0 { break; }
                let width = needed.min(room.max(1));
                available -= width;
                count += 1;
                let color = match appearance.colors {
                    Colors::Neutral => [232,235,240], Colors::Custom => if tab == group.current { appearance.custom } else { appearance.custom_inactive }, Colors::System => win::windows_accent(),
                    Colors::PerApp => *self.colors.entry(other.window.exe.clone()).or_insert_with(|| win::app_color(&other.window.exe)),
                };
                chips.push(Chip { hit: Hit::Tab(tab), text, width, exe: other.window.exe.clone(), color, alpha: 255, selected: tab == group.current });
            }
            if group.scroll + count < group.tabs.len() { chips.push(button(Hit::More,"›",button_width)); }
            if add { chips.push(button(Hit::Add, "+", button_width)); }
            if appearance.close_button { chips.push(button(Hit::Close, "×", button_width)); }
            chips.push(button(Hit::Menu, "⋯", button_width));
            let total_width = chips.iter().map(|chip| chip.width).sum::<i32>();
            let aligned_x = match self.settings.alignment {
                TabAlignment::Left => area.x,
                TabAlignment::Center => area.x + (area.width - total_width).max(0) / 2,
                TabAlignment::Right => area.right() - total_width,
            };
            let mut actual = Bounds { x: aligned_x, width: total_width, ..area };
            let hide_single = mode == Mode::Adaptive && self.settings.behavior.hide_single && group.tabs.len() == 1;
            let hide_edge = mode == Mode::Adaptive && self.settings.behavior.hide_edge && edge && !adjacent &&
                (group.tabs.len() > 1 || !hide_single);
            let now = Instant::now();
            let peek_h = scale(4).max(3);
            let mut peek_collapsed = false;
            if hide_edge && dragging.is_none() {
                let (progress, last_step) = self.edge_reveal.entry(group_id).or_insert((0.0, now));
                let dt = now.duration_since(*last_step).as_secs_f32().min(0.1);
                *last_step = now;
                let current_h = peek_h + ((height - peek_h) as f32 * *progress).round() as i32;
                let trigger = Bounds { height: current_h.max(scale(8)), ..actual };
                let entered = trigger.contains(pointer);
                if entered {
                    *progress = (*progress + dt / 0.11).min(1.0);
                } else {
                    *progress = (*progress - dt / 0.14).max(0.0);
                }
                actual.height = peek_h + ((height - peek_h) as f32 * *progress).round() as i32;
                peek_collapsed = *progress < 0.05 && !entered;
            } else {
                self.edge_reveal.remove(&group_id);
                if hide_single && dragging.is_none() {
                    let trigger = Bounds { height: height + scale(4), ..actual };
                    if !trigger.contains(pointer) {
                        self.show_since.remove(&group_id);
                        continue;
                    }
                    self.show_since.entry(group_id).or_insert(now);
                }
            }
            let over = actual.contains(pointer);
            let active = foreground_group == Some(group_id);
            let keep_on_top = win::topmost(window.id);
            for chip in &mut chips {
                chip.alpha = if peek_collapsed {
                    appearance.inactive.max(200)
                } else if active && chip.selected && appearance.active == u8::MAX {
                    u8::MAX
                } else if dragging.is_some() {
                    appearance.drag_tab
                } else if active && chip.selected {
                    appearance.active
                } else if over {
                    appearance.hover
                } else if active && !matches!(chip.hit, Hit::Tab(_)) {
                    appearance.active
                } else {
                    appearance.inactive
                };
            }
            bars.push(BarView { area: actual, full_height: height, group: group_id, anchor: window.id, selected: group.current, chips, topmost: keep_on_top,
                icons: appearance.icons, file_activate: self.settings.behavior.file_activate });
        }
        bars.sort_by_key(|bar| bar.topmost);
        self.platform.sync(&bars);
        self.views = bars;
        let hit = self.hover_point.and_then(|(group, point)| {
            let bar = self.views.iter().find(|bar| bar.group == group && self.platform.bar_at(group, point))?;
            match win::overlay_hit(bar, point) {
                Some(Hit::Tab(id)) => Some((id, bar.area, point)),
                _ => None,
            }
        });
        let mut hover_title = None;
        if let Some(id) = dragging {
            let size = self.settings.appearance.drag_size as i32;
            self.platform.preview(Some(id), Bounds { x: pointer.0 + 16, y: pointer.1 + 16, width: size, height: size, ..Bounds::default() },
                self.settings.appearance.drag_opacity);
            self.hover = None;
            self.platform.tooltip(None, (0, 0));
            return;
        }
        let mut tip_point = (0, 0);
        if let Some((id, area, pointer)) = hit {
            tip_point = (pointer.0, pointer.1 + 19);
            if self.hover.is_none_or(|(previous, _)| previous != id) { self.hover = Some((id, Instant::now())); }
            if self.hover.is_some_and(|(_, since)| since.elapsed() >= Duration::from_millis(450)) {
                let text = self.title(id);
                let too_long = self.views.iter().flat_map(|view| &view.chips).find(|chip| chip.hit == Hit::Tab(id))
                    .is_some_and(|chip| text.chars().count() as i32 * 7 + 30 > chip.width || chip.text != text);
                if self.settings.behavior.tooltips && too_long { hover_title = Some(text); }
                if self.settings.behavior.preview {
                    let window = &self.entries[&id].window;
                    let width = 280.min(window.monitor.width);
                    let x = pointer.0.clamp(window.monitor.x, window.monitor.right() - width);
                    let y = (area.bottom() + if too_long { 23 } else { 5 }).min(window.monitor.bottom() - 176);
                    self.platform.preview(Some(id), Bounds { x, y, width, height: 176, ..Bounds::default() }, 255);
                    self.platform.tooltip(hover_title.as_deref(), (x, area.bottom() + 1));
                    return;
                }
            }
        } else { self.hover = None; }
        self.platform.preview(None, Bounds::default(), 0);
        self.platform.tooltip(hover_title.as_deref(), tip_point);
    }
}

fn button(hit: Hit, text: &str, width: i32) -> Chip {
    Chip { hit, text: text.to_owned(), width, exe: String::new(), color: [42,61,67], alpha: 255, selected: false }
}
