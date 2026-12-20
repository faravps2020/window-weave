use super::*;

impl Manager {
    pub(super) fn clip_row(&mut self, id: WindowId, row: Option<Bounds>) {
        let mut clip = self.row_clips.remove(&id);
        let row = row.filter(|_| !self.entries.get(&id).is_some_and(|entry| win::uses_custom_gpu_frame(&entry.window)));
        if row.is_none() && clip.is_none() { return; }
        win::RowClip::update(&mut clip, id, row);
        if let Some(clip) = clip { self.row_clips.insert(id, clip); }
    }

    pub(super) fn release_window_layout(&mut self, id: WindowId) {
        if !self.window(id).is_some_and(win::same_window) {
            self.reserved.remove(&id);
            self.row_clips.remove(&id);
            return;
        }
        self.clip_row(id, None);
        if let Some(record) = self.reserved.remove(&id) {
            if let Some(window) = self.window(id) { Self::restore_window_reservation(window, record); }
        }
    }

    pub(super) fn restore_window_reservation(window: &Window, record: Reservation) {
        let id = window.id;
        let chrome_fullscreen = window.chrome().then_some(record.fullscreen);
        if chrome_fullscreen.is_some_and(|f11| win::chrome_fullscreen(id) != f11) { return; }
        if win::minimized(id) {
            if let (Some(native), Some(applied)) = (record.native_return, record.native_target) {
                if win::normal_position(id) == Some(applied) { win::restore_normal_position(id, native); }
            }
            return;
        }
        if record.was_maximized {
            if (win::outer_frame(id).is_some_and(|outer| outer.same_rect(record.outer, 8)) ||
                win::frame(id).is_some_and(|frame| frame.same_rect(record.target, 2))) &&
                win::frame(id).is_some_and(|frame| !frame.maximized)
            {
                win::restore_maximized_reservation(id, record.native_return);
            }
            return;
        }
        // A native Restore Down, F11 exit or move can already have superseded this rectangle.
        if win::outer_frame(id).is_some_and(|outer| outer.same_rect(record.outer, 2)) && record.original != record.target &&
            win::frame(id).is_some_and(|frame| frame.maximized == record.target.maximized) {
            win::move_for_open_row(id, record.original, record.target.maximized, chrome_fullscreen);
        }
    }

    pub(super) fn release_reservations(&mut self) {
        let windows: HashSet<_> = self.reserved.keys().chain(self.row_clips.keys()).copied().collect();
        for id in windows { self.release_window_layout(id); }
        for group in self.groups.values_mut() { group.normal = None; }
    }

    pub(super) fn refresh_window(&mut self, id: WindowId) -> bool {
        let refreshed = self.entries.get_mut(&id).is_some_and(|entry| {
            win::same_window(&entry.window) && win::refresh_geometry(&mut entry.window)
        });
        if refreshed { self.remember_normal(id); }
        refreshed
    }

    pub(super) fn normal_for(&self, id: WindowId) -> Option<Bounds> {
        let entry = self.entries.get(&id)?;
        if self.reserved.get(&id).is_some_and(|record| record.was_maximized && entry.window.frame.same_rect(record.target, 1)) {
            return entry.last_normal.filter(|&previous| title_accessible(previous, &entry.window));
        }
        let current = self.reserved.get(&id).filter(|record| !record.target.maximized &&
            entry.window.frame.same_rect(record.target, 1)).map_or(entry.window.frame, |record| record.original);
        if normal_window(&entry.window) && title_accessible(current, &entry.window) &&
            entry.last_normal.is_none_or(|previous| !transient_size(current, previous, entry.window.dpi)) {
            Some(current)
        } else {
            entry.last_normal.filter(|&previous| title_accessible(previous, &entry.window))
        }
    }

    pub(super) fn remember_normal(&mut self, id: WindowId) {
        if self.moving.contains(&id) || self.reserved.get(&id).is_some_and(|record| record.was_maximized) { return; }
        if let Some(normal) = self.normal_for(id) {
            let work = self.entries[&id].window.work;
            let dpi = self.entries[&id].window.dpi;
            // Avoid overwriting a previously recorded normal size with a work-area frame during transition.
            let fills_work = normal.width >= work.width - 8 && normal.height >= work.height - bar_height(dpi) - 8;
            let entry = self.entries.get_mut(&id).expect("sampled window");
            if fills_work && entry.last_normal.is_some_and(|prev| prev.width < work.width - 16) {
                return;
            }
            entry.last_normal = Some(normal);
        }
    }

    pub(super) fn placement(&self, id: WindowId) -> Option<Bounds> {
        let entry = self.entries.get(&id)?;
        let mut placement = group_placement(&entry.window, entry.last_normal)?;
        if self.reserved.get(&id).is_some_and(|record| record.was_maximized) {
            placement.maximized = true;
        }
        Some(placement)
    }

    pub(super) fn seed_normal(&mut self, group_id: GroupId, id: WindowId) {
        self.refresh_window(id);
        let group = &self.groups[&group_id];
        if group.normal.is_some_and(|normal| {
            let dpi = self.window(id).map_or(96, |window| window.dpi);
            normal.width > 256 * dpi as i32 / 96 || normal.height > 128 * dpi as i32 / 96
        }) { return; }
        let saved = self.settings.groups.iter().find(|saved| Some(saved.id) == group.saved)
            .and_then(|saved| saved.position).filter(|position| position.usable() && !position.maximized && !position.minimized);
        let reference = group.tabs.iter().filter_map(|&tab| self.normal_for(tab).map(|frame| (tab, frame)))
            .max_by_key(|(_, frame)| i64::from(frame.width) * i64::from(frame.height));
        let candidate = group.normal.or(saved).or_else(|| self.normal_for(id));
        let normal = match reference {
            Some((tab, frame)) if candidate.is_none_or(|base| transient_size(base, frame, self.entries[&tab].window.dpi)) => Some(frame),
            _ => candidate,
        };
        self.groups.get_mut(&group_id).expect("Open row group").normal = normal;
    }

    pub(super) fn reserve(&mut self, id: WindowId, normal: Option<Bounds>, inherit_maximized: Option<bool>) -> Option<Bounds> {
        let window = &self.entries[&id].window;
        let existing_was_maximized = self.reserved.get(&id).is_some_and(|record| record.was_maximized);
        let logical_maximized = match inherit_maximized {
            Some(true) => window.frame.maximized || existing_was_maximized || win::uses_custom_gpu_frame(window),
            Some(false) => window.frame.maximized,
            None => window.frame.maximized || existing_was_maximized,
        };
        if !logical_maximized && normal_window(window) {
            let base = normal.map(|base| accessible(base, window, self.entries[&id].last_normal));
            if let Some(base) = base.filter(|base| win::monitor_for_bounds(*base) != Some(window.monitor)) {
                if !win::move_for_open_row(id, base, false, window.chrome().then_some(false)) || !self.refresh_window(id) { return None; }
            }
        }
        let window = &self.entries[&id].window;
        let last_normal = self.entries[&id].last_normal;
        let normal = normal.or(last_normal).map(|base| accessible(base, window, last_normal));
        let (original, row, target, was_maximized) = open_row_bounds(window, normal, logical_maximized)?;
        if let Some(record) = self.reserved.get_mut(&id) {
            // Chrome can still be applying its native maximized rectangle after
            // F11 restores the caption style. Resizing during that handoff can
            // feed the temporary row rectangle into an immediate Restore Down.
            if record.fullscreen && window.chrome() && !window.fullscreen && target.maximized {
                let now = Instant::now();
                let ready = *record.fullscreen_exit.get_or_insert(now + CHROME_FULLSCREEN_EXIT_SETTLE);
                if now < ready {
                    record.applied = false;
                    return None;
                }
            }
            if record.matches(window, target, was_maximized) {
                record.fullscreen_exit = None;
                record.applied = window.frame.same_rect(target, 1);
                return record.applied.then_some(row);
            }
        }

        // A normal window's temporary row offset must not become its maximized restore point.
        if (target.maximized || was_maximized) && !window.fullscreen {
            if let Some(native) = self.reserved.get(&id).and_then(|record| record.native_return) {
                if !was_maximized {
                    win::restore_normal_position(id, native);
                }
            }
        }
        let fullscreen = window.fullscreen;
        let before = window.frame;
        let last_normal = self.entries[&id].last_normal;
        let pre_normal_visual = last_normal.or(normal).filter(|base| !base.maximized && title_accessible(*base, window));
        let native_return = if was_maximized {
            self.reserved.get(&id).and_then(|record| record.native_return)
                .or_else(|| pre_normal_visual.and_then(|base| win::normal_position_for_visual(id, base)))
                .or_else(|| win::normal_position(id))
        } else if normal_window(window) && original != target {
            if window.frame.same_rect(original, 0) { win::normal_position(id) }
            else { win::normal_position_for_visual(id, original) }
        } else { None };

        if was_maximized {
            if window.frame.maximized || !window.frame.same_rect(target, 1) {
                win::place_open_row_restored(id, target);
            }
        } else if !window.frame.same_rect(target, 1) {
            win::move_for_open_row(id, target, target.maximized, window.chrome().then_some(fullscreen));
        }
        if !self.entries.get_mut(&id).is_some_and(|entry| win::refresh_geometry(&mut entry.window)) { return None; }
        let outer = win::outer_frame(id)?;
        let monitor = self.entries[&id].window.monitor;
        let entry = &self.entries[&id];
        diagnostics::geometry("open_row", entry.group, id, Some(before), Some(target), Some(entry.window.frame));
        if entry.window.frame.minimized || entry.window.frame.maximized != target.maximized || entry.window.fullscreen != fullscreen {
            return None;
        }
        let applied = entry.window.frame.same_rect(target, 1);
        self.reserved.insert(id, Reservation {
            original, target, outer, fullscreen, was_maximized, monitor, fullscreen_exit: None, native_return,
            native_target: win::normal_position(id), applied,
        });
        applied.then_some(row)
    }

    pub(super) fn unmaximize_open_row_group(&mut self, group_id: GroupId, active_id: WindowId) -> Option<Bounds> {
        let group = self.groups.get(&group_id)?;
        let tabs = group.tabs.clone();
        let entry = self.entries.get(&active_id)?;
        let window = &entry.window;
        let work = window.work;
        let mut restore = group.normal
            .or(entry.last_normal)
            .or_else(|| tabs.iter().filter_map(|tab| self.entries.get(tab)?.last_normal).next())
            .or_else(|| self.reserved.get(&active_id).and_then(|r| r.native_return))
            .filter(|bounds| {
                bounds.usable() && !bounds.maximized &&
                    !(bounds.width >= work.width - 8 && bounds.height >= work.height - bar_height(window.dpi) - 8)
            })
            .unwrap_or_else(|| Bounds {
                x: work.x + (work.width / 8).max(24),
                y: work.y + (work.height / 10).max(32),
                width: (work.width * 3 / 4).max(640),
                height: (work.height * 3 / 4).max(480),
                ..Bounds::default()
            });
        restore = accessible(restore, window, Some(restore));
        restore.maximized = false;
        restore.minimized = false;
        for tab in tabs {
            if self.reserved.get(&tab).is_some_and(|record| record.was_maximized) {
                self.reserved.remove(&tab);
            }
            if let Some(peer) = self.entries.get_mut(&tab) {
                peer.last_normal = Some(restore);
            }
        }
        if let Some(group) = self.groups.get_mut(&group_id) {
            group.normal = Some(restore);
            group.frame = Some(restore);
        }
        Some(restore)
    }

    pub(super) fn sync_open_row(&mut self, group_id: GroupId) {
        let Some(group) = self.groups.get(&group_id) else { return; };
        let anchor = group.current;
        let tabs = group.tabs.clone();
        if !self.uses_open_row(group) || !self.window(anchor).is_some_and(|window| window.current) {
            let preserved_normal = group.normal.or_else(|| self.entries.get(&anchor).and_then(|entry| entry.last_normal));
            let had_reservation = tabs.iter().any(|tab| self.reserved.contains_key(tab) || self.row_clips.contains_key(tab));
            for tab in tabs { self.release_window_layout(tab); }
            if had_reservation && self.refresh_window(anchor) {
                let frame = self.placement(anchor);
                let group = self.groups.get_mut(&group_id).expect("live group");
                group.frame = frame.or(group.frame);
                group.normal = preserved_normal;
            }
            return;
        }

        if !self.refresh_window(anchor) || !win::overlay_anchor_visible(anchor) {
            self.clip_row(anchor, None);
            return;
        }
        let user_toggled_restore = {
            let window = &self.entries[&anchor].window;
            win::uses_custom_gpu_frame(window) && window.frame.maximized && !window.fullscreen &&
                self.reserved.get(&anchor).is_some_and(|record| record.was_maximized && record.applied && !record.target.maximized)
        };
        if user_toggled_restore {
            if let Some(restore) = self.unmaximize_open_row_group(group_id, anchor) {
                let (_, _, target, _) = open_row_bounds(&self.entries[&anchor].window, Some(restore), false)
                    .unwrap_or((restore, restore, restore, false));
                win::place_open_row_restored(anchor, target);
                self.refresh_window(anchor);
            }
        }
        let window = &self.entries[&anchor].window;
        let anchor_was_max = self.reserved.get(&anchor).is_some_and(|record| record.was_maximized);
        if normal_window(window) && !anchor_was_max && !self.moving.contains(&anchor) &&
            self.reserved.get(&anchor).is_some_and(|record| record.monitor != window.monitor &&
                !record.target.maximized && !record.fullscreen && win::foreground() == anchor &&
                !transient_size(window.frame, record.original, window.dpi)) && title_accessible(window.frame, window)
        {
            self.groups.get_mut(&group_id).expect("Open row group").normal = Some(window.frame);
        }
        self.seed_normal(group_id, anchor);
        let normal = self.groups[&group_id].normal;
        let moving = self.moving.contains(&anchor);
        let row = if moving {
            let window = &self.entries[&anchor].window;
            open_row_bounds(window, Some(window.frame), false).and_then(|(_, row, _, _)| (row.bottom() == window.frame.y).then_some(row))
        } else {
            self.reserve(anchor, normal, None)
        };
        self.clip_row(anchor, row);

        // Keep overlapping peers behind the active window with the same clear row.
        for tab in tabs.into_iter().filter(|&tab| tab != anchor) {
            if moving || tab == win::foreground() ||
                !self.window(tab).is_some_and(|window| window.current && window.visible) || !self.refresh_window(tab) { continue; }
            let peer_inherit = if anchor_was_max { Some(true) } else { Some(false) };
            let row = self.reserve(tab, normal, peer_inherit);
            self.clip_row(tab, row);
        }
    }

    pub(super) fn sync_moving_peers(&mut self, anchor: WindowId) {
        let Some(entry) = self.entries.get(&anchor) else { return; };
        if !normal_window(&entry.window) { return; }
        let group_id = entry.group;
        let target = entry.window.frame;
        let tabs = self.groups.get(&group_id).map(|group| group.tabs.clone()).unwrap_or_default();
        for tab in tabs.into_iter().filter(|&tab| tab != anchor) {
            if self.window(tab).is_some_and(|window| window.current && window.visible && !window.frame.minimized) {
                win::move_visual_async(tab, target);
            }
        }
    }

    pub(super) fn move_size(&mut self, id: WindowId, started: bool) {
        if started {
            self.moving.insert(id);
            return;
        }
        if !self.moving.remove(&id) || !self.refresh_window(id) { return; }
        let entry = &self.entries[&id];
        let group_id = entry.group;
        let mut aligned = false;
        if normal_window(&entry.window) && title_accessible(entry.window.frame, &entry.window) &&
            self.groups[&group_id].current == id &&
            self.reserved.get(&id).is_none_or(|record| !entry.window.frame.same_rect(record.target, 1))
        {
            let frame = entry.window.frame;
            let work = entry.window.work;
            let dpi = entry.window.dpi;
            let drag_out_maximized = self.reserved.get(&id).is_some_and(|record| record.was_maximized)
                && frame.width >= work.width - 16
                && frame.height >= work.height - bar_height(dpi) - 16;
            if drag_out_maximized {
                if let Some(mut restore) = self.unmaximize_open_row_group(group_id, id) {
                    restore.x = frame.x.clamp(work.x, (work.right() - restore.width).max(work.x));
                    restore.y = frame.y.max(work.y + bar_height(dpi))
                        .clamp(work.y + bar_height(dpi), (work.bottom() - restore.height).max(work.y + bar_height(dpi)));
                    if let Some(group) = self.groups.get_mut(&group_id) {
                        group.normal = Some(restore);
                        group.frame = Some(restore);
                    }
                    for tab in self.groups[&group_id].tabs.clone() {
                        if let Some(peer) = self.entries.get_mut(&tab) { peer.last_normal = Some(restore); }
                    }
                    win::place_open_row_restored(id, restore);
                    self.refresh_window(id);
                }
            } else {
                if self.reserved.get(&id).is_some_and(|record| record.was_maximized) {
                    self.reserved.remove(&id);
                }
                let group = self.groups.get_mut(&group_id).expect("moved group");
                group.normal = Some(frame);
                group.frame = Some(frame);
                self.entries.get_mut(&id).expect("moved window").last_normal = Some(frame);
                if !self.uses_open_row(&self.groups[&group_id]) {
                    let tabs = self.groups[&group_id].tabs.clone();
                    for tab in tabs.into_iter().filter(|&tab| tab != id) {
                        if self.window(tab).is_some_and(|other| other.current) {
                            self.apply_placement(tab, frame, "move_group", false);
                        }
                    }
                }
            }
            aligned = true;
        }
        if aligned || self.uses_open_row(&self.groups[&group_id]) {
            self.sync_open_row(group_id);
        }
    }

    pub(super) fn process_window_changes(&mut self) {
        let changes = win::changed_windows();
        if changes.is_empty() { return; }
        let focus = win::foreground();
        if self.active != focus && changes.contains(&focus) &&
            self.entries.get(&self.active).is_none_or(|entry| win::same_window(&entry.window) && win::still_visible(entry.window.id))
            && self.window(focus).is_some_and(|window| window.current) && self.refresh_window(focus) {
            self.focus_changed(focus, "win_event");
        }
        // Location events already wake the timer. Read just the moving group's
        // selected HWND so the bar and peer windows can follow before the next inventory scan.
        let mut moved_anchors = Vec::new();
        for &window in &changes {
            if self.moving.contains(&window) && self.entries.get(&window)
                .is_some_and(|entry| self.groups[&entry.group].current == window) {
                if self.refresh_window(window) {
                    moved_anchors.push(window);
                }
            }
        }
        for anchor in moved_anchors {
            self.sync_moving_peers(anchor);
        }
        let groups: HashSet<_> = changes.iter().filter_map(|id| self.entries.get(id))
            .map(|entry| entry.group).collect();
        for group in groups {
            self.sync_open_row(group);
            self.sync_minimize(group);
        }
    }

}

pub(super) fn transient_size(candidate: Bounds, previous: Bounds, dpi: u32) -> bool {
    let scale = |dip: i32| dip * dpi as i32 / 96;
    candidate.width <= scale(256) && candidate.height <= scale(128) &&
        candidate.width < previous.width / 2 && candidate.height < previous.height / 2
}

fn title_accessible(frame: Bounds, window: &Window) -> bool {
    if !frame.usable() { return false; }
    let edge = frame.width.min(bar_height(window.dpi) * 3);
    let title = Bounds { x: frame.right() - edge, width: edge, height: bar_height(window.dpi), ..frame };
    let in_work_area = |work: Bounds| {
        title.right().min(work.right()) - title.x.max(work.x) >= edge.min(bar_height(window.dpi) * 2) &&
            title.y >= work.y - 2 && title.bottom() <= work.bottom()
    };
    in_work_area(window.work) || win::work_for_bounds(title).is_some_and(in_work_area)
}

pub(super) fn group_placement(window: &Window, last_normal: Option<Bounds>) -> Option<Bounds> {
    let frame = window.frame;
    let current = if frame.maximized || frame.minimized { window.normal } else { frame };
    let mut placement = if title_accessible(current, window) &&
        last_normal.is_none_or(|previous| !transient_size(current, previous, window.dpi)) {
        current
    } else {
        last_normal?
    };
    placement.maximized = frame.maximized;
    placement.minimized = frame.minimized;
    Some(placement)
}

pub(super) fn normal_window(window: &Window) -> bool {
    window.current && window.visible && !window.frame.minimized && !window.frame.maximized && !window.fullscreen
}

pub(super) fn open_row_bounds(window: &Window, normal: Option<Bounds>, was_maximized: bool) -> Option<(Bounds, Bounds, Bounds, bool)> {
    if !window.current || !window.visible || window.frame.minimized || (window.fullscreen && !window.chrome()) { return None; }
    let height = bar_height(window.dpi);
    let logical_maximized = window.frame.maximized || was_maximized;
    if !logical_maximized && !window.fullscreen {
        let base = normal.unwrap_or(window.frame);
        if !title_accessible(base, window) { return None; }
        let row = Bounds { y: (base.y - height).max(window.work.y), height, ..base };
        let target = Bounds { y: row.bottom(), ..base };
        return title_accessible(target, window).then_some((base, row, target, false));
    }
    let available = if window.fullscreen { window.monitor } else { window.work };
    let row = Bounds { height, ..available };
    let custom_gpu_maximized = logical_maximized && !window.fullscreen && win::uses_custom_gpu_frame(window);
    let original = Bounds { maximized: logical_maximized && !window.fullscreen, ..available };
    let target = Bounds {
        y: row.bottom(), height: available.bottom() - row.bottom(),
        maximized: window.frame.maximized && !custom_gpu_maximized, ..available
    };
    target.usable().then_some((original, row, target, custom_gpu_maximized))
}


pub fn bar_height(dpi: u32) -> i32 { (22 * dpi as i32).div_euclid(96).max(20) }
pub(super) fn accessible(placement: Bounds, window: &Window, last_normal: Option<Bounds>) -> Bounds {
    let reference = last_normal.or_else(|| {
        let frame = if window.frame.minimized || window.frame.maximized { window.normal } else { window.frame };
        frame.usable().then_some(frame)
    });
    if placement.usable() && title_accessible(placement, window) &&
        reference.is_none_or(|previous| !transient_size(placement, previous, window.dpi)) {
        return placement;
    }
    let work = window.work;
    let valid_size = placement.usable() && reference.is_none_or(|previous| !transient_size(placement, previous, window.dpi));
    let mut recovered = reference.filter(|&frame| title_accessible(frame, window)).unwrap_or_else(|| {
        if valid_size { placement } else { Bounds {
            x: work.x + 24, y: work.y + 24, width: 960, height: 640, ..Bounds::default()
        } }
    });
    recovered.width = recovered.width.min(work.width);
    recovered.height = recovered.height.min(work.height);
    recovered.x = recovered.x.clamp(work.x, work.right() - recovered.width);
    recovered.y = recovered.y.clamp(work.y, work.bottom() - recovered.height);
    recovered.maximized = placement.maximized;
    recovered.minimized = false;
    recovered
}


#[cfg(test)]
mod geometry_tests {
    use super::*;

    #[test]
    fn transient_placement_cannot_replace_a_normal_frame() {
        let work = Bounds { width: 1920, height: 1040, ..Bounds::default() };
        let normal = Bounds { x: 232, y: 126, width: 1308, height: 802, ..Bounds::default() };
        let transient = Bounds { width: 160, height: 64, ..Bounds::default() };
        let minimized = Bounds { x: -32000, y: -32000, ..transient };
        let window = Window { frame: normal, normal, work, monitor: work, dpi: 96, ..Window::default() };
        assert!(transient_size(transient, normal, 96));
        assert_eq!(accessible(transient, &window, Some(normal)), normal);
        assert_eq!(accessible(minimized, &window, Some(normal)), normal);
        assert!(!minimized.usable());
        assert!(Bounds { x: -1600, y: -900, ..normal }.usable());
        assert!(!transient_size(transient, transient, 96));
    }

    #[test]
    fn a_single_window_is_opt_in_and_upgrade_keeps_startup_choice() {
        let previous: Settings = serde_json::from_str(r#"{"startup":false,"behavior":{"hide_single":true}}"#).unwrap();
        assert!(!previous.startup);
        assert!(!previous.behavior.show_single_windows);
        assert!(previous.behavior.hide_single);
        assert!(Settings::default().startup);
    }

    #[test]
    fn custom_gpu_maximized_open_row_uses_restored_target_without_clipping() {
        let work = Bounds { width: 1920, height: 1040, ..Bounds::default() };
        let max = Bounds { maximized: true, ..work };
        let antigravity = Window {
            id: 101,
            exe: r"C:\Users\test\AppData\Local\Programs\antigravity\Antigravity.exe".into(),
            class: "Chrome_WidgetWin_1".into(),
            frame: max,
            normal: Bounds { x: 100, y: 100, width: 1200, height: 760, ..Bounds::default() },
            monitor: Bounds { width: 1920, height: 1080, ..Bounds::default() },
            work,
            dpi: 96,
            current: true,
            visible: true,
            ..Window::default()
        };
        let height = bar_height(96);
        let (_, _, target, was_max) = open_row_bounds(&antigravity, None, false).unwrap();
        assert!(was_max);
        assert!(!target.maximized);
        assert_eq!(target.y, height);
        assert_eq!(target.height, 1040 - height);

        let chrome = Window {
            exe: r"C:\Program Files\Google\Chrome\Application\chrome.exe".into(),
            ..antigravity
        };
        let (_, _, chrome_target, chrome_was_max) = open_row_bounds(&chrome, None, false).unwrap();
        assert!(chrome_was_max);
        assert!(!chrome_target.maximized);
        assert_eq!(chrome_target.y, height);
        assert_eq!(chrome_target.height, 1040 - height);

        let termifai = Window {
            exe: r"C:\Program Files\Termifai\termifai.exe".into(),
            class: "Tauri Window".into(),
            ..chrome
        };
        let (_, _, termifai_target, termifai_was_max) = open_row_bounds(&termifai, None, false).unwrap();
        assert!(termifai_was_max);
        assert!(!termifai_target.maximized);
        assert_eq!(termifai_target.y, height);
        assert_eq!(termifai_target.height, 1040 - height);
    }

    #[test]
    fn unmaximize_open_row_restores_saved_pre_fullscreen_bounds_for_all_tabs() {
        let mut manager = Manager::new(PathBuf::from("target/acceptance").join(format!("premax-{}.json", std::process::id())));
        let work = Bounds { width: 1920, height: 1040, ..Bounds::default() };
        let pre_normal = Bounds { x: 240, y: 180, width: 1200, height: 700, ..Bounds::default() };
        let full_row = Bounds { x: 0, y: bar_height(96), width: 1920, height: 1040 - bar_height(96), ..Bounds::default() };
        let group_id = manager.make_group([0; 16], None);
        for (idx, id) in [1001usize, 1002usize].into_iter().enumerate() {
            let window = Window {
                id,
                exe: r"C:\Program Files\Google\Chrome\Application\chrome.exe".into(),
                class: "Chrome_WidgetWin_1".into(),
                frame: full_row,
                normal: pre_normal,
                work,
                monitor: Bounds { width: 1920, height: 1080, ..Bounds::default() },
                dpi: 96,
                current: true,
                visible: true,
                ..Window::default()
            };
            manager.entries.insert(id, Entry {
                window,
                group: group_id,
                created: idx as u64,
                joined: idx as u64,
                manual: false,
                profile_override: None,
                temporary_title: None,
                applied: None,
                last_normal: Some(pre_normal),
            });
            manager.reserved.insert(id, Reservation {
                original: Bounds { maximized: true, ..work },
                target: full_row,
                outer: full_row,
                fullscreen: false,
                was_maximized: true,
                monitor: Bounds { width: 1920, height: 1080, ..Bounds::default() },
                fullscreen_exit: None,
                native_return: Some(pre_normal),
                native_target: Some(full_row),
                applied: true,
            });
        }
        let group = manager.groups.get_mut(&group_id).unwrap();
        group.tabs = vec![1001, 1002];
        group.current = 1001;
        group.normal = Some(pre_normal);

        // Remember-normal should keep pre_normal even if a work-area frame is sampled transiently.
        assert_eq!(manager.unmaximize_open_row_group(group_id, 1001), Some(pre_normal));
        assert_eq!(manager.groups[&group_id].normal, Some(pre_normal));
        assert_eq!(manager.entries[&1001].last_normal, Some(pre_normal));
        assert_eq!(manager.entries[&1002].last_normal, Some(pre_normal));
        assert!(!manager.reserved.contains_key(&1001));
        assert!(!manager.reserved.contains_key(&1002));
    }
}
