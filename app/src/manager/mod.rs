mod actions;
mod bars;
mod menu;
mod open_row;

pub use open_row::bar_height;
use open_row::{accessible, group_placement, normal_window, open_row_bounds, transient_size};

use crate::{backup, diagnostics, i18n::tr, model::*, platform as win, rename, suggestions::{self, App, Discovery, FoundApp, Proposal}, update};
use std::{collections::{BTreeMap, BTreeSet, HashMap, HashSet}, path::{Path, PathBuf}, time::{Duration, Instant}};
use std::sync::mpsc::{Receiver, TryRecvError};
use win::{BarView, Chip, Event, Hit};

pub(super) const CHROME_FULLSCREEN_EXIT_SETTLE: Duration = Duration::from_millis(80);

#[derive(Debug, Default)]
pub(super) struct Group {
    pub(super) tabs: Vec<WindowId>,
    pub(super) current: WindowId,
    pub(super) saved: Option<GroupId>,
    pub(super) desktop: Desktop,
    pub(super) sort: Sort,
    pub(super) descending: bool,
    pub(super) scroll: usize,
    pub(super) frame: Option<Bounds>,
    // This is the group's unreserved, visible frame in screen pixels.
    pub(super) normal: Option<Bounds>,
    pub(super) minimized: bool,
    pub(super) minimize_anchor: WindowId,
}
impl Group {
    pub(super) fn remove_tab(&mut self, window: WindowId) {
        let Some(index) = self.tabs.iter().position(|&tab| tab == window) else { return; };
        self.tabs.remove(index);
        if self.current == window {
            self.current = self.tabs.get(index).or_else(|| self.tabs.last()).copied().unwrap_or(0);
        }
        self.scroll = self.scroll.min(self.tabs.len().saturating_sub(1));
    }
}

pub(super) struct Entry {
    pub(super) window: Window,
    pub(super) group: GroupId,
    pub(super) created: u64,
    pub(super) joined: u64,
    pub(super) manual: bool,
    pub(super) profile_override: Option<Profile>,
    pub(super) temporary_title: Option<String>,
    pub(super) applied: Option<PlacementEcho>,
    pub(super) last_normal: Option<Bounds>,
}
#[derive(Clone, Copy)]
pub(super) struct PlacementEcho {
    pub(super) outer: Bounds,
    pub(super) maximized: bool,
    pub(super) minimized: bool,
}
impl PlacementEcho {
    pub(super) fn matches(self, window: &Window) -> bool {
        self.maximized == window.frame.maximized && self.minimized == window.frame.minimized &&
            win::outer_frame(window.id) == Some(self.outer)
    }
}

pub(super) struct Pending { pub(super) origin: WindowId, key: Option<String>, exe: String, expires: Instant }
pub(super) struct Reservation {
    pub(super) original: Bounds,
    pub(super) target: Bounds,
    pub(super) outer: Bounds,
    pub(super) fullscreen: bool,
    pub(super) was_maximized: bool,
    pub(super) monitor: Bounds,
    pub(super) fullscreen_exit: Option<Instant>,
    pub(super) native_return: Option<Bounds>,
    pub(super) native_target: Option<Bounds>,
    pub(super) applied: bool,
}
impl Reservation {
    pub(super) fn matches(&self, window: &Window, target: Bounds, was_maximized: bool) -> bool {
        self.target == target && self.fullscreen == window.fullscreen &&
            self.was_maximized == was_maximized &&
            win::outer_frame(window.id) == Some(self.outer)
    }
}

pub struct Manager {
    pub settings: Settings,
    pub status: String,
    pub request_settings: bool,
    pub request_quit: bool,
    pub(super) rename: Option<(Window, rename::Editor)>,
    pub edit_group: Option<GroupId>,
    pub profile_picker: Option<WindowId>,
    pub release: Option<update::Release>,
    pub update_error: Option<String>,
    release_task: Option<Receiver<Result<update::Release, String>>>,
    attempted_release: Option<Instant>,
    pub(super) file: PathBuf,
    system_startup: bool,
    pub(super) platform: win::Overlays,
    pub(super) inventory: win::Inventory,
    pub(super) entries: BTreeMap<WindowId, Entry>,
    pub(super) groups: BTreeMap<GroupId, Group>,
    pub(super) active: WindowId,
    pub(super) native_focus: WindowId,
    pub(super) next: u64,
    pub(super) pending: Vec<Pending>,
    pub(super) reserved: HashMap<WindowId, Reservation>,
    pub(super) row_clips: HashMap<WindowId, win::RowClip>,
    pub(super) colors: HashMap<String, [u8; 3]>,
    pub(super) candidates: Vec<Window>,
    pub(super) views: Vec<BarView>,
    pub(super) show_since: HashMap<GroupId, Instant>,
    pub(super) edge_reveal: HashMap<GroupId, (f32, Instant)>,
    pub(super) hover: Option<(WindowId, Instant)>,
    pub(super) hover_point: Option<(GroupId, (i32, i32))>,
    pub(super) hover_blocked_at: Option<(i32, i32)>,
    pub(super) hover_focus: WindowId,
    pub(super) moving: HashSet<WindowId>,
    pub(super) defer_scan: Instant,
}
impl Manager {
    #[cfg(test)]
    pub fn new(file: PathBuf) -> Self { Self::with_startup(file, false) }

    pub fn with_startup(file: PathBuf, system_startup: bool) -> Self {
        let mut warning = String::new();
        let mut settings: Settings = match std::fs::read(&file) {
            Ok(data) => serde_json::from_slice(&data).unwrap_or_else(|error| {
                warning = format!("Settings could not be read: {error}"); Settings::default()
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Settings::default(),
            Err(error) => { warning = error.to_string(); Settings::default() }
        };
        settings.shortcuts.extend(SHORTCUTS.iter().skip(settings.shortcuts.len()).map(|(_, _, default)| (*default).to_owned()));
        let inventory = win::Inventory::new();
        Self { settings, status: warning, request_settings: false, request_quit: false,
            rename: None, edit_group: None, profile_picker: None, release: None, update_error: None, release_task: None,
            attempted_release: None, file, system_startup, platform: win::Overlays::new(), inventory,
            entries: BTreeMap::new(), groups: BTreeMap::new(), active: 0, native_focus: 0, next: 1, pending: Vec::new(),
            reserved: HashMap::new(), row_clips: HashMap::new(), colors: HashMap::new(), candidates: Vec::new(), views: Vec::new(), show_since: HashMap::new(),
            edge_reveal: HashMap::new(), hover: None, hover_point: None, hover_blocked_at: None, hover_focus: 0, moving: HashSet::new(),
            defer_scan: Instant::now() }
    }
    pub fn log_folder(&self) -> PathBuf { crate::diagnostics::folder(&self.file) }
    pub fn save(&mut self) { self.persist(); }

    pub(super) fn persist(&mut self) -> bool {
        if let Err(error) = save_file(&self.file, &self.settings) {
            self.status = format!("Settings could not be saved: {error}");
            return false;
        }
        true
    }
    pub fn export_settings(&self, path: &Path) -> Result<PathBuf, String> {
        let canonical = |file: &Path| {
            normalized_path(&std::fs::canonicalize(file).unwrap_or_else(|_| file.to_owned()).to_string_lossy())
        };
        if canonical(path) == canonical(&self.file) {
            return Err("Choose a different file from Window Weave’s active settings.".into());
        }
        backup::export(path, &self.settings)
    }

    pub fn restore_settings(&mut self, settings: Settings) -> Result<PathBuf, String> {
        let recovery = backup::recovery_copy(&self.file, &self.settings)
            .map_err(|error| format!("Could not save the recovery copy. {error}"))?;
        let startup_changed = self.system_startup && settings.startup != self.settings.startup;
        if startup_changed { win::start_with_windows(settings.startup)?; }
        if let Err(error) = save_file(&self.file, &settings) {
            let mut message = format!("Could not replace the settings. {error}");
            if startup_changed {
                if let Err(error) = win::start_with_windows(self.settings.startup) {
                    message.push_str(&format!(" The startup preference could not be restored. {error}"));
                }
            }
            return Err(message);
        }
        self.release_reservations();
        self.settings = settings;
        self.entries.clear();
        self.groups.clear();
        self.pending.clear();
        self.moving.clear();
        self.dismiss_hover();
        self.active = 0;
        self.native_focus = 0;
        self.reset_update_status();
        self.defer_scan = Instant::now();
        self.platform.shortcuts(self.settings.hotkeys, &self.settings.shortcuts);
        Ok(recovery)
    }

    pub fn shortcut_issue(&self, index: usize) -> Option<win::ShortcutIssue> {
        self.platform.shortcut_issue(index)
    }

    pub fn set_shortcut(&mut self, index: usize, value: &str) {
        self.settings.shortcuts[index] = value.trim().to_owned();
        self.platform.refresh_shortcuts();
        self.platform.shortcuts(self.settings.hotkeys, &self.settings.shortcuts);
        self.save();
    }

    pub fn set_hotkeys(&mut self, enabled: bool) {
        self.settings.hotkeys = enabled;
        self.platform.shortcuts(enabled, &self.settings.shortcuts);
        self.save();
    }

    pub fn apply_settings(&mut self) {
        for group in self.groups.values_mut() {
            if let Some(saved) = self.settings.groups.iter().find(|saved| Some(saved.id) == group.saved) {
                group.sort = saved.sort;
                group.descending = saved.descending;
            }
        }
        for id in self.groups.keys().copied().collect::<Vec<_>>() {
            self.sync_open_row(id);
        }
        self.save();
        win::request_tick();
    }
    pub(super) fn tab_bar_mode(&self, group: &Group) -> Mode {
        group.saved.and_then(|id| self.settings.groups.iter().find(|saved| saved.id == id))
            .and_then(|saved| saved.tab_bar_mode).unwrap_or(self.settings.mode)
    }
    pub(super) fn shows_tabs(&self, group: &Group) -> bool {
        group.tabs.len() > 1 || self.settings.behavior.show_single_windows
    }

    pub(super) fn uses_open_row(&self, group: &Group) -> bool {
        self.shows_tabs(group) && self.tab_bar_mode(group) == Mode::Reserved
    }

    pub fn startup(&mut self, enabled: bool) {
        if !self.system_startup {
            self.status = "Start with Windows is available in the standard installation.".into();
            return;
        }
        let previous = self.settings.startup;
        match win::start_with_windows(enabled) {
            Ok(()) => {
                self.settings.startup = enabled;
                if !self.persist() {
                    self.settings.startup = previous;
                    if let Err(error) = win::start_with_windows(previous) { self.status.push_str(&format!(" {error}")); }
                }
            }
            Err(error) => self.status = error,
        }
    }
    pub fn window_count(&self) -> usize {
        self.entries.values().filter(|entry| entry.window.current).count()
    }

    pub fn panel_state(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};

        let mut state = DefaultHasher::new();
        self.status.hash(&mut state);
        self.checking_update().hash(&mut state);
        self.settings.update_checked.hash(&mut state);
        self.update_error.hash(&mut state);
        for entry in self.entries.values().filter(|entry| entry.window.current) {
            let window = &entry.window;
            window.id.hash(&mut state);
            window.title.hash(&mut state);
            entry.temporary_title.hash(&mut state);
            window.exe.hash(&mut state);
            window.profile.as_ref().map(|profile| &profile.label).hash(&mut state);
            self.group_label(window.id).hash(&mut state);
        }
        for window in self.candidates.iter().filter(|window| window.current) {
            window.id.hash(&mut state);
            window.title.hash(&mut state);
        }
        state.finish()
    }

    pub fn windows(&self) -> Vec<Window> {
        self.entries.values().filter(|entry| entry.window.current).map(|entry| entry.window.clone()).collect()
    }
    pub fn pickable_windows(&self) -> Vec<Window> {
        self.candidates.iter().filter(|window| window.current).cloned().collect()
    }
    pub fn title(&self, id: WindowId) -> String {
        let Some(entry) = self.entries.get(&id) else { return String::new(); };
        resolved_title(entry, self.groups.get(&entry.group).and_then(|group| group.saved), &self.settings)
    }
    pub fn window(&self, id: WindowId) -> Option<&Window> { self.entries.get(&id).map(|entry| &entry.window) }
    pub fn group_windows(&self, id: WindowId) -> Vec<WindowId> {
        self.entries.get(&id).and_then(|entry| self.groups.get(&entry.group)).map(|group| group.tabs.clone()).unwrap_or_default()
    }
    pub fn group_label(&self, id: WindowId) -> Option<&str> {
        let group = self.groups.get(&self.entries.get(&id)?.group)?;
        let saved = group.saved?;
        self.settings.groups.iter().find(|group| group.id == saved).map(|group| group.name.as_str())
    }
    pub fn open_rename(&mut self, id: WindowId) {
        let group = self.entries.get(&id).map(|entry| entry.group);
        diagnostics::event("rename", "request", "received", group, Some(id));
        let Some(window) = self.window(id).filter(|window| win::same_window(window)).cloned() else {
            diagnostics::event("rename", "open", "target_unavailable", group, Some(id));
            return;
        };
        if let Some((target, editor)) = self.rename.as_ref().filter(|(target, _)| target.id == id && win::same_window(target)) {
            editor.focus();
            diagnostics::event("rename", "open", "refocused", group, Some(target.id));
            return;
        }
        if let Some((target, _)) = self.rename.take() {
            diagnostics::event("rename", "close", "superseded", self.entries.get(&target.id).map(|entry| entry.group), Some(target.id));
        }
        self.dismiss_hover();
        if let Some(editor) = rename::Editor::open(&window, &self.title(id), self.platform.dialog_owner()) {
            self.rename = Some((window, editor));
            diagnostics::event("rename", "open", "ok", group, Some(id));
        } else {
            self.status = "The tab name editor could not be opened.".into();
            self.request_settings = true;
            diagnostics::event("rename", "open", "failed", group, Some(id));
        }
    }

    fn check_rename(&mut self) {
        let Some((target, editor)) = self.rename.as_ref() else { return; };
        let id = target.id;
        let group = self.entries.get(&id).map(|entry| entry.group);
        if !win::same_window(target) || self.window(id).is_none_or(|live| live.process_started != target.process_started) {
            self.rename = None;
            diagnostics::event("rename", "close", "target_unavailable", group, Some(id));
            return;
        }
        match editor.result() {
            rename::Result::Editing => {}
            rename::Result::Cancelled => {
                self.rename = None;
                diagnostics::event("rename", "close", "cancelled", group, Some(id));
            }
            rename::Result::Saved(name) => {
                self.rename = None;
                self.name(id, &name);
            }
        }
    }

    pub fn name(&mut self, id: WindowId, name: &str) {
        let Some(entry) = self.entries.get_mut(&id).filter(|entry| win::same_window(&entry.window)) else { return; };
        let live_group = entry.group;
        let name = name.trim();
        let name = (!name.is_empty()).then(|| name.to_owned());
        let group = self.groups.get(&entry.group);
        let saved = group.and_then(|group| group.saved)
            .and_then(|id| self.settings.groups.iter_mut().find(|group| group.id == id));
        if let Some(saved) = saved {
            let member = saved.members.iter_mut().flatten().find(|member| member.is_window(&entry.window));
            if let Some(member) = member {
                member.name = name;
                entry.temporary_title = None;
            } else if let Some(key) = entry.window.key().filter(|_| saved.members.is_none() || saved.include_rules_with_members) {
                saved.member_names.insert(key, name.unwrap_or_default());
                entry.temporary_title = None;
            } else {
                entry.temporary_title = name;
            }
        } else if group.is_some_and(|group| group.tabs.len() > 1) {
            entry.temporary_title = Some(name.unwrap_or_default());
        } else if let Some(key) = entry.window.key() {
            if let Some(name) = name { self.settings.names.insert(key, name); }
            else { self.settings.names.remove(&key); }
            entry.temporary_title = None;
        } else {
            entry.temporary_title = name;
        }
        if entry.window.chrome() && entry.window.profile.is_none() && entry.temporary_title.is_some() {
            self.status = "Choose a profile to remember this name after reopening.".into();
        }
        let saved = self.persist();
        diagnostics::event("rename", "save", if saved { "ok" } else { "failed" }, Some(live_group), Some(id));
        self.update_bars(true, win::dragged());
    }
    pub fn reset_member_names(&mut self, id: GroupId) {
        let Some(saved) = self.settings.groups.iter_mut().find(|group| group.id == id) else { return; };
        if let Some(members) = &mut saved.members {
            for member in members { member.name = None; }
        }
        saved.member_names.clear();
        saved.use_legacy_names = false;
        for entry in self.entries.values_mut() {
            if self.groups.get(&entry.group).is_some_and(|group| group.saved == Some(id)) {
                entry.temporary_title = None;
                if let Some(title) = win::window_title(entry.window.id) { entry.window.title = title; }
            }
        }
        self.update_bars(true, win::dragged());
        self.save();
    }
    pub fn set_profile(&mut self, id: WindowId, profile: Profile, remember_shell_id: bool) {
        let Some(entry) = self.entries.get_mut(&id) else { return; };
        let shell_key = win::shell_key(&entry.window);
        if remember_shell_id && !shell_key.is_empty() { self.settings.chrome_aliases.insert(shell_key, profile.clone()); }
        if self.groups.get(&entry.group).is_some_and(|group| group.saved.is_none() && group.tabs.len() == 1) {
            if let Some(title) = entry.temporary_title.take().filter(|title| !title.is_empty()) {
                self.settings.names.insert(profile.key(), title);
            }
        }
        entry.profile_override = Some(profile);
        self.save();
    }
    pub fn use_auto_profile(&mut self, id: WindowId) {
        if let Some(entry) = self.entries.get_mut(&id) {
            self.settings.chrome_aliases.remove(&win::shell_key(&entry.window));
            entry.profile_override = None;
            entry.window.profile = None;
            self.save();
        }
    }
    pub(super) fn tick_id(&mut self) -> u64 { let id = self.next; self.next += 1; id }

    pub(super) fn make_group(&mut self, desktop: Desktop, saved: Option<GroupId>) -> GroupId {
        let id = self.tick_id();
        let mut group = Group { desktop, saved, ..Group::default() };
        if let Some(preferred) = self.settings.groups.iter().find(|candidate| Some(candidate.id) == saved) {
            group.sort = preferred.sort;
            group.descending = preferred.descending;
        }
        self.groups.insert(id, group);
        id
    }

    pub(super) fn assign(&mut self, id: WindowId, group_id: GroupId, index: usize, manual: bool) {
        let stamp = self.tick_id();
        let Some(entry) = self.entries.get(&id) else { return; };
        let carried = if manual && entry.group != group_id {
            manual_title(entry, self.groups.get(&entry.group).and_then(|group| group.saved), &self.settings).map(str::to_owned)
        } else {
            entry.temporary_title.clone()
        };
        if entry.group != group_id && entry.group != 0 {
            self.release_window_layout(id);
            self.refresh_window(id);
        }
        let entry = self.entries.get_mut(&id).expect("registered window");
        entry.temporary_title = carried;
        let keep_selected = self.groups.get(&entry.group).is_some_and(|old| old.current == id && entry.group == group_id);
        if let Some(old) = self.groups.get_mut(&entry.group) { old.remove_tab(id); }
        entry.group = group_id;
        entry.joined = stamp;
        entry.manual = manual;
        let Some(group) = self.groups.get_mut(&group_id) else { return; };
        group.tabs.insert(index.min(group.tabs.len()), id);
        if group.current == 0 || keep_selected { group.current = id; }
    }
    pub(super) fn destination(&mut self, desktop: Desktop, saved: Option<GroupId>) -> GroupId {
        if saved.is_some() {
            if let Some((&id, _)) = self.groups.iter().find(|(_, group)| group.desktop == desktop && group.saved == saved) {
                return id;
            }
        }
        self.make_group(desktop, saved)
    }
    pub(super) fn forget(&mut self, id: WindowId) {
        let Some(entry) = self.entries.remove(&id) else { return; };
        self.moving.remove(&id);
        if !win::alive(id) {
            diagnostics::event("close", "inventory", "destroyed", Some(entry.group), Some(id));
        }
        if let Some(group) = self.groups.get_mut(&entry.group) { group.remove_tab(id); }
        win::cancel_tab_drag(id);
        self.dismiss_hover();
        if win::same_window(&entry.window) {
            self.clip_row(id, None);
            if let Some(record) = self.reserved.remove(&id) {
                Self::restore_window_reservation(&entry.window, record);
            }
        } else {
            self.row_clips.remove(&id);
            self.reserved.remove(&id);
        }
    }
    fn bind_saved_members(&mut self, windows: &[Window]) -> HashMap<WindowId, GroupId> {
        if !self.settings.groups.iter().any(|group| group.enabled && group.members.as_ref().is_some_and(|members| !members.is_empty())) {
            return HashMap::new();
        }
        let mut available: Vec<_> = windows.iter().filter_map(|window| {
            if !self.settings.allowed(window) { return None; }
            window.key().map(|key| (window, key))
        }).collect();
        let entries = &self.entries;
        let groups = &self.groups;
        let mut wanted = HashMap::new();
        let mut unbound = Vec::new();
        let mut changed = false;
        for group in self.settings.groups.iter_mut().filter(|group| group.enabled) {
            for member in group.members.iter_mut().flatten() {
                if let Some((window, key)) = available.iter().find(|(window, key)| {
                    member.is_window(window) && (!member.by_executable || *key == member.identity || member.matches_app_update(window))
                }) {
                    wanted.entry(window.id).or_insert(group.id);
                    if *key != member.identity && member.match_mode != MemberMatch::Location {
                        member.identity.clone_from(key);
                        changed = true;
                    }
                } else {
                    unbound.push((group.id, member));
                }
            }
        }

        available.retain(|(window, _)| !wanted.contains_key(&window.id));
        // Pass 1: exact identity + title (disambiguates multiple windows of the same app).
        // Pass 2: exact identity (handles live title changes or closed-then-reopened windows).
        // Pass 3: matching executable filename (rebinds updated installs while preserving custom name & slot).
        for (match_title, match_exe) in [(true, false), (false, false), (false, true)] {
            let mut index = 0;
            while index < unbound.len() {
                let (destination, member) = (&unbound[index].0, &unbound[index].1);
                if (match_title && member.by_executable) || (match_exe && member.match_mode == MemberMatch::Location) {
                    index += 1;
                    continue;
                }
                let destination = *destination;
                let member_exe = identity_exe_name(&member.identity);
                let same_slot = |other: &SavedMember| {
                    if match_exe {
                        other.match_mode != MemberMatch::Location
                            && identity_exe_name(&other.identity).is_some_and(|exe| member_exe.is_some_and(|me| exe.eq_ignore_ascii_case(me)))
                    } else {
                        other.identity == member.identity &&
                            (!match_title || (!other.by_executable && other.title == member.title))
                    }
                };
                let mut candidates = available.iter().enumerate().filter(|(_, (window, key))| {
                    let identity_ok = if match_exe { member.matches_app_update(window) } else { key == &member.identity };
                    if !identity_ok || (match_title && window.title != member.title) { return false; }
                    // A path claims one unambiguous window. Existing saved/manual groups
                    // require an explicit Move here.
                    (!member.by_executable && !match_exe) || entries.get(&window.id).is_none_or(|entry| {
                        !entry.manual && groups.get(&entry.group)
                            .is_none_or(|group| group.saved == Some(destination) || group.tabs.len() == 1 && group.saved.is_none())
                    })
                });
                let candidate = candidates.next().filter(|_| candidates.next().is_none());
                if let Some((slot, (window, key))) = candidate {
                    let is_new = self.entries.get(&window.id).is_none_or(|entry| {
                        entry.window.pid != window.pid || entry.window.process_started != window.process_started ||
                            entry.window.key().as_ref() != Some(key)
                    });
                    let detached = entries.get(&window.id).is_some_and(|entry| entry.manual);
                    if (is_new || member.by_executable || (match_exe && !detached))
                        && unbound.iter().filter(|(_, other)| same_slot(other)).count() == 1
                    {
                        let (group, member) = unbound.swap_remove(index);
                        member.bind(window);
                        if match_exe && member.match_mode == MemberMatch::Smart {
                            member.identity.clone_from(key);
                        }
                        diagnostics::transition("bind_saved_members", group, 0, window.id, win::foreground());
                        wanted.insert(window.id, group);
                        available.swap_remove(slot);
                        changed = true;
                        continue;
                    }
                }
                index += 1;
            }
        }
        if changed { self.save(); }
        wanted
    }
    fn scan(&mut self) {
        let _timing = diagnostics::Timing::start(diagnostics::Phase::Scan);
        let mut windows = self.inventory.scan(&self.settings.chrome_aliases);
        for window in &mut windows {
            if let Some(profile) = self.entries.get(&window.id)
                .filter(|entry| entry.window.pid == window.pid && entry.window.process_started == window.process_started)
                .and_then(|entry| entry.profile_override.as_ref()) {
                window.profile = Some(profile.clone());
            }
        }
        self.candidates.clone_from(&windows);
        let saved_members = self.bind_saved_members(&windows);
        self.pending.retain(|event| event.expires > Instant::now());
        let handles: HashSet<_> = windows.iter().map(|window| window.id).collect();
        let mut invalid: Vec<_> = self.entries.keys().copied().filter(|id| !handles.contains(id) || !win::alive(*id)).collect();
        let last_active_group = self.entries.get(&self.active).map(|entry| entry.group);
        let active_closed = invalid.contains(&self.active) && !win::alive(self.active);
        let closing_frame = active_closed.then(|| self.placement(self.active)).flatten();
        invalid.sort_by_key(|id| *id == self.active);
        for id in invalid { self.forget(id); }
        // Retain Win32 z-order for painting and focus detection. Create back-to-front so older visible windows
        // precede newly foregrounded windows on the first pass.
        windows.reverse();
        for window in windows {
            let id = window.id;
            if self.entries.get(&id).is_some_and(|entry| entry.window.pid != window.pid || entry.window.thread != window.thread ||
                entry.window.process_started != window.process_started) {
                self.reserved.remove(&id); // This handle now belongs to another window.
                self.row_clips.remove(&id);
                self.forget(id);
            }
            if !self.settings.allowed(&window) { self.forget(id); continue; }
            let to_desktop = window.desktop;
            let member_group = saved_members.get(&id).copied();
            let desired = member_group.or_else(|| self.settings.groups.iter()
                .find(|group| group.enabled && group.inclusion_rules().iter().any(|rule| rule.matches(&window))).map(|group| group.id));
            if self.entries.contains_key(&id) {
                let (live, manual, from_desktop) = {
                    let entry = self.entries.get(&id).expect("registered window");
                    (entry.group, entry.manual, entry.window.desktop)
                };
                let saved = self.groups.get(&live).and_then(|group| group.saved);
                let has_rule = saved.is_none_or(|id| self.settings.groups.iter().any(|group| group.id == id && group.enabled));
                self.entries.get_mut(&id).expect("registered window").window = window;
                if from_desktop != to_desktop || !has_rule || (!manual || member_group.is_some()) && saved != desired {
                    if !manual && saved != desired && member_group.is_some() && member_group == desired {
                        self.entries.get_mut(&id).expect("registered window").temporary_title = None;
                    }
                    let group = self.destination(to_desktop, desired);
                    self.assign(id, group, usize::MAX, false);
                    self.place_new(id, group);
                }
                continue;
            }
            let pending = self.pending.iter().position(|event| {
                match &event.key {
                    Some(key) => window.key().as_ref() == Some(key),
                    None => !window.chrome() && normalized_path(&window.exe) == event.exe,
                }
            });
            let new_slot = pending.and_then(|index| {
                let launch = self.pending.remove(index);
                let origin = self.entries.get(&launch.origin)?;
                if origin.window.desktop != to_desktop { return None; }
                let tabs = &self.groups.get(&origin.group)?.tabs;
                Some((origin.group, tabs.iter().position(|tab| *tab == launch.origin)? + 1))
            });
            let new_slot = new_slot.filter(|_| member_group.is_none());
            let (group, index) = new_slot.unwrap_or_else(|| (self.destination(to_desktop, desired), usize::MAX));
            let stamp = self.tick_id();
            self.entries.insert(id, Entry { window, group: 0, created: stamp, joined: stamp,
                manual: false, temporary_title: None, profile_override: None, applied: None, last_normal: None });
            self.assign(id, group, index, new_slot.is_some());
            self.place_new(id, group);
        }
        self.groups.retain(|_, group| !group.tabs.is_empty());
        self.show_since.retain(|id, _| self.groups.contains_key(id));
        self.edge_reveal.retain(|id, _| self.groups.contains_key(id));
        win::track_windows(self.entries.keys().copied());
        let focus = win::foreground();
        let replacement = last_active_group.filter(|_| active_closed).and_then(|id| {
            let group = self.groups.get(&id).filter(|group| !group.minimized)?;
            Some((id, group.current))
        });
        if let Some((group, next)) = replacement {
            diagnostics::event("close", "replacement", "selected_neighbor", Some(group), Some(next));
            self.select_tab(next, closing_frame, "close");
        } else {
            if active_closed { self.active = 0; }
            if self.entries.get(&focus).is_some_and(|entry| entry.window.current) {
                self.focus_changed(focus, "scan");
            } else { self.native_focus = focus; }
        }
        for id in self.entries.keys().copied().collect::<Vec<_>>() { self.remember_normal(id); }
        for group in self.groups.keys().copied().collect::<Vec<_>>() {
            self.sync_minimize(group);
            self.sync_open_row(group);
        }
        self.reorder();
    }
    pub fn position_snapshot(&self, saved: GroupId) -> Option<Bounds> {
        self.groups.values().filter(|group| group.saved == Some(saved))
            .find_map(|group| {
                group.normal.or(group.frame).or_else(|| self.placement(group.current))
            })
    }

    pub fn set_default_position(&mut self, saved: GroupId, position: Option<Bounds>) {
        let Some(index) = self.settings.groups.iter().position(|group| group.id == saved) else { return; };
        let previous = self.settings.groups[index].position;
        if previous == position { return; }
        let anchor = self.groups.values().find(|group| group.saved == Some(saved)).map(|group| group.current);
        self.settings.groups[index].position = position;
        if !self.persist() {
            self.settings.groups[index].position = previous;
            diagnostics::event("save_position", "persist", "failed", Some(saved), anchor);
            return;
        }
        diagnostics::event("save_position", "persist", if position.is_some() { "enabled_or_updated" } else { "disabled" }, Some(saved), anchor);
        diagnostics::geometry("default_position", saved, anchor.unwrap_or_default(),
            previous, position, self.position_snapshot(saved));
    }

    fn place_new(&mut self, id: WindowId, group_id: GroupId) {
        let Some(group) = self.groups.get(&group_id) else { return; };
        let Some(window) = self.window(id).filter(|window| window.current).cloned() else { return; };
        let lower = group.tabs.len() > 1 && group.current != id && win::foreground() != id;
        let saved = group.saved.and_then(|id| {
            self.settings.groups.iter().find(|group| group.id == id).and_then(|group| group.position)
        });
        // Open row owns placement after the first member seeds the group.
        let open_row = self.uses_open_row(group);
        let position = if open_row {
            if group.frame.is_none() && group.normal.is_none() { saved } else { None }
        } else {
            group.frame.or(saved)
        };
        if let Some(position) = position.filter(|_| self.shows_tabs(group) || saved.is_some()) {
            let position = accessible(position, &window, self.entries[&id].last_normal);
            self.groups.get_mut(&group_id).expect("registered group").frame.get_or_insert(position);
            self.apply_placement(id, position, "join", false);
        }
        if lower { win::lower(id); }
    }

    pub(super) fn apply_placement(&mut self, id: WindowId, position: Bounds, phase: &'static str, allow_activation: bool) {
        let Some(entry) = self.entries.get_mut(&id) else { return; };
        if !win::same_window(&entry.window) || !win::refresh_geometry(&mut entry.window) || entry.window.fullscreen {
            return;
        }
        let before = entry.window.frame;
        let position = accessible(position, &entry.window, entry.last_normal);
        if group_placement(&entry.window, entry.last_normal) == Some(position) { return; }
        if !win::place(id, position, allow_activation) { return; }
        if win::refresh_geometry(&mut entry.window) {
            entry.applied = win::outer_frame(id).map(|outer| PlacementEcho {
                outer, maximized: entry.window.frame.maximized, minimized: entry.window.frame.minimized,
            });
            diagnostics::geometry(phase, entry.group, id, Some(before), Some(position), Some(entry.window.frame));
        }
    }

    fn sync_minimize(&mut self, id: GroupId) {
        let Some(group) = self.groups.get_mut(&id) else { return; };
        let current = group.current;
        let Some(entry) = self.entries.get(&current).filter(|entry| entry.window.current && win::same_window(&entry.window)) else { return; };
        let minimized = win::minimized(entry.window.id);
        if group.minimize_anchor != current {
            group.minimize_anchor = current;
            group.minimized = minimized;
            return;
        }
        if minimized == group.minimized { return; }
        group.minimized = minimized;
        if minimized {
            diagnostics::event("minimize", "detected", "group", Some(id), Some(current));
            for &tab in &group.tabs {
                if tab != current && self.entries.get(&tab).is_some_and(|entry| win::same_window(&entry.window))
                    && !win::minimized(tab) {
                    diagnostics::event("minimize", "propagate", if win::minimize(tab) { "requested" } else { "failed" }, Some(id), Some(tab));
                }
            }
        } else {
            diagnostics::event("restore", "detected", "group", Some(id), Some(current));
        }
    }

    fn focus_changed(&mut self, id: WindowId, source: &'static str) {
        if id != win::foreground() { return; }
        let Some(entry) = self.entries.get(&id) else { return; };
        let group_id = entry.group;
        let Some(group) = self.groups.get(&group_id) else { return; };
        let open_row = self.uses_open_row(group);
        let previous_focus = std::mem::replace(&mut self.native_focus, id);
        if previous_focus == id && group.current != id { return; }
        let group = self.groups.get_mut(&group_id).expect("focused group");
        self.active = id;
        let previous = std::mem::replace(&mut group.current, id);
        if previous != id { diagnostics::transition(source, group_id, previous, id, id); }
        if open_row {
            self.seed_normal(group_id, previous);
            if previous != id { win::lower(previous); }
            return;
        }
        if previous != id {
            if let Some(frame) = group.frame.filter(|frame| !frame.minimized) {
                self.apply_placement(id, frame, "native_select", false);
                return;
            }
        }
        let window = &entry.window;
        if !window.visible || window.fullscreen || self.moving.contains(&id) { return; }
        if entry.applied.is_some_and(|applied| applied.matches(window)) { return; }
        let Some(frame) = group_placement(window, entry.last_normal) else { return; };
        if group.frame.is_some_and(|previous| transient_size(frame, previous, window.dpi)) { return; }
        let previous = group.frame.replace(frame);
        if previous != Some(frame) {
            diagnostics::geometry("live_anchor", group_id, id, previous, None, Some(frame));
            let tabs = group.tabs.clone();
            for tab in tabs.into_iter().filter(|&tab| tab != id) {
                if self.window(tab).is_some_and(|other| other.current) {
                    self.apply_placement(tab, frame, "align_member", false);
                }
            }
        }
    }

    pub(super) fn reorder(&mut self) {
        for group in self.groups.values_mut() {
            let sort = group.sort;
            let saved = self.settings.groups.iter().find(|saved| Some(saved.id) == group.saved);
            if sort == Sort::Manual {
                if let Some(saved) = saved {
                    if let Some(members) = saved.members.as_ref() {
                        group.tabs.sort_by_key(|tab| members.iter().position(|member| member.is_window(&self.entries[tab].window)).unwrap_or(usize::MAX));
                    } else if !saved.priority_order.is_empty() {
                        group.tabs.sort_by_key(|tab| saved.priority_index(&self.entries[tab].window).unwrap_or(usize::MAX));
                    }
                }
                continue;
            }
            let settings = &self.settings;
            let entries = &self.entries;
            let saved_id = group.saved;
            let title = |entry: &Entry| resolved_title(entry, saved_id, settings).to_lowercase();
            group.tabs.sort_by(|left, right| {
                let left = &entries[left];
                let right = &entries[right];
                let cmp = match sort {
                    Sort::Manual => std::cmp::Ordering::Equal,
                    Sort::Created => left.created.cmp(&right.created),
                    Sort::Joined => left.joined.cmp(&right.joined),
                    Sort::Application => left.window.app().to_lowercase().cmp(&right.window.app().to_lowercase()),
                    Sort::Title => title(left).cmp(&title(right)),
                    Sort::Inclusion => saved.and_then(|group| group.rule_index(&left.window)).unwrap_or(usize::MAX)
                        .cmp(&saved.and_then(|group| group.rule_index(&right.window)).unwrap_or(usize::MAX)),
                };
                (if group.descending { cmp.reverse() } else { cmp }).then_with(|| left.joined.cmp(&right.joined))
            });
        }
    }
    pub fn select(&mut self, window: WindowId) { self.select_tab(window, None, "command"); }

    pub(super) fn select_tab(&mut self, window: WindowId, replacing: Option<Bounds>, source: &'static str) {
        self.dismiss_hover();
        let Some(entry) = self.entries.get(&window).filter(|entry| entry.window.current && win::same_window(&entry.window)) else { return; };
        let group_id = entry.group;
        diagnostics::event("select", "request", "received", Some(group_id), Some(window));
        if !self.refresh_window(window) { return; }
        let destination = self.entries[&window].window.clone();
        let from = self.groups[&group_id].current;
        diagnostics::transition(source, group_id, from, window, win::foreground());
        diagnostics::selection_snapshot("start", group_id, from, window);
        let open_row = self.uses_open_row(&self.groups[&group_id]);
        if open_row {
            self.seed_normal(group_id, from);
            self.seed_normal(group_id, window);
            let inherited = if from != window && !destination.fullscreen {
                let from_reserved_max = self.reserved.get(&from).is_some_and(|record| record.was_maximized);
                self.entries.get_mut(&from).and_then(|entry| {
                    (win::refresh_geometry(&mut entry.window) && !entry.window.fullscreen && !entry.window.frame.minimized)
                        .then_some(entry.window.frame.maximized || from_reserved_max)
                }).or_else(|| replacing.map(|frame| frame.maximized))
            } else { None };
            let custom_gpu = win::uses_custom_gpu_frame(&destination);
            // Keep both windows drawable during Restore Down and native activation.
            if destination.frame.minimized || (inherited.is_some_and(|state| state != destination.frame.maximized) && !(custom_gpu && inherited == Some(true))) {
                if inherited == Some(true) && !custom_gpu {
                    // A maximize changes the native rectangle before the work-area reservation.
                    // Leave the body drawable and keep its leading edge out of the Open row.
                    let mut clip = self.row_clips.remove(&window);
                    win::RowClip::before_maximize(&mut clip, &destination, bar_height(destination.dpi));
                    if let Some(clip) = clip { self.row_clips.insert(window, clip); }
                } else {
                    self.clip_row(window, None);
                }
                win::show_state(window, inherited);
            }
            if inherited == Some(false) && self.reserved.get(&window).is_some_and(|record| record.was_maximized) {
                self.unmaximize_open_row_group(group_id, window);
            }
            let row = if self.refresh_window(window) {
                self.reserve(window, self.groups[&group_id].normal, inherited)
            } else { None };
            self.clip_row(window, row);
        } else if from != window || replacing.is_some() {
            if let Some(position) = self.groups[&group_id].frame.or(replacing).filter(|position| !position.minimized) {
                self.apply_placement(window, position, "select", true);
            }
        }
        diagnostics::selection_snapshot("prepared", group_id, from, window);
        if replacing.is_some() { win::select_after_close(window); } else { win::select(window); }
        let foreground = win::foreground();
        if foreground != window { win::raise_alongside(window, from); }
        self.native_focus = foreground;
        diagnostics::selection_snapshot("raised", group_id, from, window);
        let activated = !win::minimized(window) && (foreground == window ||
            win::above_in_stack(window, from));
        if activated {
            let group = self.groups.get_mut(&group_id).expect("selected group");
            group.current = window;
            group.minimize_anchor = window;
            group.minimized = false;
            self.active = window;
            if from != window && from != 0 { win::lower(from); }
        }
        if open_row { self.sync_open_row(group_id); }
        self.refresh_window(window);
        diagnostics::selection_snapshot("complete", group_id, from, window);
        diagnostics::transition("select_result", group_id, self.groups[&group_id].current, window, foreground);
        let outcome = if foreground == window { "foreground" } else if activated { "raised" } else { "activation_requested" };
        diagnostics::event("select", "activate", outcome, Some(group_id), Some(window));
    }

    fn reset_update_status(&mut self) {
        self.release = None;
        self.release_task = None;
        self.attempted_release = None;
        self.update_error = None;
    }
    pub fn set_update_feed(&mut self, value: &str) {
        let feed = value.trim();
        if self.settings.update_feed == feed { return; }
        self.settings.update_feed = feed.to_owned();
        self.settings.update_checked = 0;
        self.reset_update_status();
        self.save();
    }
    pub fn checking_update(&self) -> bool { self.release_task.is_some() }
    pub fn check_update(&mut self) {
        let feed = self.settings.update_feed.trim();
        if self.release_task.is_some() || feed.is_empty() { return; }
        self.attempted_release = Some(Instant::now());
        self.update_error = None;
        self.release_task = Some(update::check(feed.to_owned()));
    }
    fn update_releases(&mut self) {
        match self.release_task.as_ref().map(Receiver::try_recv) {
            Some(Ok(Ok(release))) => {
                self.release = Some(release);
                self.settings.update_checked = update::unix_time();
                self.release_task = None;
                self.save();
            }
            Some(Ok(Err(error))) => { self.update_error = Some(error); self.release_task = None; }
            Some(Err(TryRecvError::Disconnected)) => { self.update_error = Some("The update check ended unexpectedly.".into()); self.release_task = None; }
            _ => {}
        }
        let due = update::unix_time().saturating_sub(self.settings.update_checked) >= 7 * 24 * 60 * 60;
        if self.settings.auto_update && due && self.attempted_release.is_none_or(|when| when.elapsed() >= Duration::from_secs(3600)) {
            self.check_update();
        }
    }
    pub fn tick(&mut self, root_visible: bool) {
        let _timing = diagnostics::Timing::start(diagnostics::Phase::Tick);
        self.update_releases();
        self.platform.tray_labels(
            tr(self.settings.language, "Open Window Weave"),
            tr(self.settings.language, "Exit"),
        );
        self.platform.tray(self.settings.tray);
        self.platform.shortcuts(self.settings.hotkeys, &self.settings.shortcuts);
        win::poll_tab_drag();
        for event in win::events() {
            match event {
                Event::Select(id) => self.select_tab(id, None, "tab"),
                Event::MoveSize(id, started) => self.move_size(id, started),
                Event::DismissHover => self.dismiss_hover(),
                Event::HoverAt(group, point) => {
                    if self.hover_blocked_at != Some(point) {
                        self.hover_blocked_at = None;
                        self.hover_point = Some((group, point));
                    }
                }
                Event::LeaveHover(group) => {
                    if self.hover_point.is_some_and(|(over, _)| over == group) {
                        self.dismiss_hover();
                        self.hover_blocked_at = None;
                    }
                }
                Event::Rename(id) if self.settings.behavior.double_rename => self.open_rename(id),
                Event::MiddleClose(id) if self.settings.behavior.middle_close => self.request_close(id),
                Event::Close(id) => self.request_close(id),
                Event::Add(id) => self.launch(id),
                Event::Drop(id, point) => {
                    self.update_bars(root_visible, Some(id));
                    self.drop_tab(id, point);
                }

                Event::Scroll(anchor, change) => {
                    if let Some(group) = self.entries.get(&anchor).and_then(|entry| self.groups.get_mut(&entry.group)) {
                        group.scroll = group.scroll.saturating_add_signed(change as isize).min(group.tabs.len().saturating_sub(1));
                    }
                }
                Event::Menu(id) => self.menu(id),
                Event::Settings => self.request_settings = true,
                Event::Quit => self.request_quit = true,
                Event::Hotkey(index) => {
                    let focus = win::foreground();
                    if let Some((action, _, _)) = SHORTCUTS.get(index) {
                        if self.entries.contains_key(&focus) { self.action(focus, *action); }
                    }
                }
                _ => {}
            }
        }
        self.process_window_changes();
        if Instant::now() >= self.defer_scan || self.entries.get(&self.active).is_some_and(|entry| !win::same_window(&entry.window)) {
            self.scan();
            self.defer_scan = Instant::now() + Duration::from_millis(90);
        }
        self.check_rename();
        self.update_bars(root_visible, win::dragged());
    }
    pub fn shutdown(&mut self) {
        self.rename = None;
        self.release_reservations();
    }

}

impl Drop for Manager { fn drop(&mut self) { self.shutdown(); } }

pub(super) fn resolved_title(entry: &Entry, saved: Option<GroupId>, settings: &Settings) -> String {
    if let Some(title) = &entry.temporary_title {
        if !title.is_empty() { return title.clone(); }
    }
    if let Some(member) = saved.and_then(|id| settings.groups.iter().find(|group| group.id == id))
        .and_then(|group| group.members.as_deref())
        .and_then(|members| members.iter().find(|member| member.is_window(&entry.window)))
    {
        return member.display_title(&entry.window);
    }
    manual_title(entry, saved, settings).unwrap_or(&entry.window.title).to_owned()
}

pub(super) fn manual_title<'a>(entry: &'a Entry, saved: Option<GroupId>, settings: &'a Settings) -> Option<&'a str> {
    if let Some(title) = &entry.temporary_title {
        return (!title.is_empty()).then_some(title);
    }
    let saved = saved.and_then(|id| settings.groups.iter().find(|group| group.id == id));
    if let Some(saved) = saved {
        if let Some(members) = &saved.members {
            if let Some(member) = members.iter().find(|member| member.is_window(&entry.window)) {
                return member.name.as_deref();
            }
            if !saved.include_rules_with_members { return None; }
        }
        let key = entry.window.key()?;
        if let Some(title) = saved.member_names.get(&key) {
            return (!title.is_empty()).then_some(title);
        }
        if !saved.use_legacy_names { return None; }
    }
    settings.names.get(&entry.window.key()?).map(String::as_str)
}


pub fn save_file(file: &Path, settings: &Settings) -> Result<(), String> {
    backup::write_json(file, settings)
}

#[cfg(test)]
impl Manager {
    pub fn test_drop_onto(&mut self, source: WindowId, target: WindowId) {
        let view = self.views.iter().find(|view| view.anchor == target).expect("target bar");
        let mut x = view.area.x;
        for chip in &view.chips {
            if chip.hit == Hit::Tab(target) {
                let point = (x + chip.width / 2, view.area.y + view.area.height / 2);
                self.drop_tab(source, point);
                return;
            }
            x += chip.width;
        }
        panic!("target tab is missing from its bar");
    }
    pub fn test_tab_point(&self, anchor: WindowId, tab: WindowId) -> Option<(i32,i32)> {
        let view = self.views.iter().find(|view| view.anchor == anchor)?;
        let mut x=view.area.x;
        for chip in &view.chips {
            if chip.hit == Hit::Tab(tab) {
                let point=(x+chip.width/2,view.area.y+view.area.height/2);
                return win::test_tab_at(point).then_some(point);
            }
            x+=chip.width;
        }
        None
    }
    pub fn test_defer_inventory(&mut self, delay: Duration) {
        self.defer_scan = Instant::now() + delay;
    }
    pub fn test_click_group_tab(&self, anchor: WindowId, tab: WindowId) {
        let view = self.views.iter().find(|view| view.anchor == anchor).expect("group tab bar");
        let mut x = view.area.x;
        for chip in &view.chips {
            if chip.hit == Hit::Tab(tab) {
                self.platform.test_click_group_tab(view.group, (x + chip.width / 2, view.area.y + view.area.height / 2));
                return;
            }
            x += chip.width;
        }
        panic!("tab missing from the group bar");
    }
    pub fn test_hover_overlays(&self) -> (Option<WindowId>, bool) {
        self.platform.test_hover_overlays()
    }

    pub fn test_hover_message(&self, anchor: WindowId, point: Option<(i32, i32)>) {
        let group = self.entries[&anchor].group;
        self.platform.test_hover_message(group, point);
    }

    pub fn test_rename_editor(&self) -> Option<&rename::Editor> { self.rename.as_ref().map(|(_, editor)| editor) }
    pub fn test_bar_label(&self, tab: WindowId, label: &str) -> bool {
        self.views.iter().any(|view| view.chips.iter().any(|chip| matches!(chip.hit, Hit::Tab(id) if id == tab) && chip.text == label))
    }
    pub fn test_double_click_rename(&self, tab: WindowId) {
        let view = self.views.iter().find(|view| view.selected == tab).unwrap();
        let point = self.test_tab_point(tab, tab).unwrap();
        self.platform.test_double_click(view.group, point);
    }
    pub fn test_click_close(&self, anchor: WindowId) {
        let view = self.views.iter().find(|view| view.anchor == anchor).unwrap();
        let mut x = view.area.x;
        for chip in &view.chips {
            if matches!(chip.hit, Hit::Close) {
                self.platform.test_click_group_tab(view.group, (x + chip.width / 2, view.area.y + view.area.height / 2));
                return;
            }
            x += chip.width;
        }
        panic!("Close tab button is missing");
    }
    pub fn test_selected(&self, window: WindowId) -> WindowId {
        self.groups[&self.entries[&window].group].current
    }
    pub fn test_bar_id(&self, anchor: WindowId) -> Option<WindowId> {
        self.platform.test_bar_id(self.entries[&anchor].group)
    }

    pub fn test_bar_area(&self, anchor: WindowId) -> Option<Bounds> {
        self.views.iter().find(|view| view.anchor == anchor).map(|view| view.area)
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    fn temp_settings(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("ww_unit_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("settings.json");
        (root, file)
    }

    #[test]
    fn bind_saved_members_migrates_updated_exe_and_preserves_custom_name() {
        let (root, file) = temp_settings("update_rebind");
        let mut manager = Manager::new(file);
        manager.settings.groups.push(SavedGroup {
            id: 1,
            name: "Agent Harness".into(),
            members: Some(vec![SavedMember {
                identity: r"exe:c:\apps\chatgpt\app-1.0\chatgpt.exe".into(),
                by_executable: true,
                match_mode: MemberMatch::Smart,
                name: Some("ChatGPT jjj".into()),
                title: "ChatGPT".into(),
                ..SavedMember::default()
            }]),
            ..SavedGroup::default()
        });
        let updated = Window {
            id: 77,
            exe: r"C:\Apps\ChatGPT\app-2.0\ChatGPT.exe".into(),
            title: "ChatGPT".into(),
            pid: 901,
            process_started: 55,
            eligible: true,
            current: true,
            ..Window::default()
        };
        let bound = manager.bind_saved_members(&[updated.clone()]);
        assert_eq!(bound.get(&77), Some(&1));
        let member = &manager.settings.groups[0].members.as_ref().unwrap()[0];
        assert_eq!(member.name.as_deref(), Some("ChatGPT jjj"));
        assert_eq!(member.identity, updated.key().unwrap());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn bind_saved_members_location_mode_requires_exact_path() {
        let (root, file) = temp_settings("strict_location");
        let mut manager = Manager::new(file);
        manager.settings.groups.push(SavedGroup {
            id: 1,
            name: "Agent Harness".into(),
            members: Some(vec![SavedMember {
                identity: r"exe:c:\apps\chatgpt\app-1.0\chatgpt.exe".into(),
                by_executable: true,
                match_mode: MemberMatch::Location,
                title: "ChatGPT".into(),
                ..SavedMember::default()
            }]),
            ..SavedGroup::default()
        });
        let updated = Window {
            id: 78,
            exe: r"C:\Apps\ChatGPT\app-2.0\ChatGPT.exe".into(),
            title: "ChatGPT".into(),
            pid: 902,
            process_started: 56,
            eligible: true,
            current: true,
            ..Window::default()
        };
        let bound = manager.bind_saved_members(&[updated]);
        assert!(bound.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn move_saved_member_reorders_members_and_sets_manual_sort() {
        let (root, file) = temp_settings("move_member");
        let mut manager = Manager::new(file);
        manager.settings.groups.push(SavedGroup {
            id: 1,
            name: "Agent Harness".into(),
            sort: Sort::Title,
            members: Some(vec![
                SavedMember { identity: r"exe:c:\apps\gemini.exe".into(), title: "Gemini".into(), ..SavedMember::default() },
                SavedMember { identity: r"exe:c:\apps\chatgpt.exe".into(), title: "ChatGPT".into(), ..SavedMember::default() },
            ]),
            ..SavedGroup::default()
        });
        assert!(manager.move_saved_member(1, 1, -1));
        let group = &manager.settings.groups[0];
        assert_eq!(group.sort, Sort::Manual);
        let members = group.members.as_ref().unwrap();
        assert_eq!(members[0].title, "ChatGPT");
        assert_eq!(members[1].title, "Gemini");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn priority_order_moves_and_renames_chrome_profiles() {
        let (root, file) = temp_settings("priority_order");
        let mut manager = Manager::new(file);
        manager.settings.groups.push(SavedGroup {
            id: 2,
            name: "chrome".into(),
            sort: Sort::Inclusion,
            priority_order: vec![
                SavedOrderItem { key: "chrome:d|Default".into(), label: "Main".into(), match_title: None },
                SavedOrderItem { key: "chrome:d|Profile 1".into(), label: "Trader".into(), match_title: None },
            ],
            ..SavedGroup::default()
        });
        assert!(manager.move_priority_item(2, 1, -1));
        assert!(manager.rename_priority_item(2, 0, "Trader VIP"));
        let group = &manager.settings.groups[0];
        assert_eq!(group.sort, Sort::Manual);
        assert_eq!(group.priority_order[0].label, "Trader VIP");
        assert_eq!(group.priority_order[1].label, "Main");
        assert_eq!(group.member_names.get("chrome:d|Profile 1").map(String::as_str), Some("Trader VIP"));
        let _ = std::fs::remove_dir_all(&root);
    }
}

