use super::*;

impl Manager {
    pub fn make_persistent(&mut self, ids: &[WindowId], name: String, store_position: bool) -> Option<GroupId> {
        let first = self.window(*ids.first()?)?.clone();
        let windows: Vec<_> = ids.iter().filter_map(|id| self.window(*id))
            .filter(|window| window.desktop == first.desktop && window.current).cloned().collect();
        let mut members = Vec::new();
        for window in &windows {
            let Some(identity) = window.key() else {
                self.status = format!("Choose the identity of {} before saving the group.", window.title);
                return None;
            };
            let entry = &self.entries[&window.id];
            members.push(SavedMember { identity, by_executable: false, title: window.title.clone(), name:
                manual_title(entry, self.groups.get(&entry.group).and_then(|group| group.saved), &self.settings).map(str::to_owned),
                window: window.id, pid: window.pid, process_started: window.process_started, ..SavedMember::default() });
        }
        if members.is_empty() { return None; }
        let live = self.entries[&first.id].group;
        let existing = self.groups.get(&live).filter(|group| {
            group.tabs.len() == windows.len() && windows.iter().all(|window| group.tabs.contains(&window.id))
        }).and_then(|group| group.saved).filter(|id| {
            self.settings.groups.iter().any(|group| group.id == *id &&
                group.members.as_ref().is_some_and(|old| old.len() == members.len()))
        });
        let id = existing.unwrap_or_else(|| self.settings.next_group());
        let mode = existing.and_then(|id| self.settings.groups.iter().find(|group| group.id == id))
            .and_then(|group| group.tab_bar_mode).unwrap_or(self.settings.mode);
        let frame = if mode == Mode::Reserved && normal_window(&first) {
            self.groups[&live].normal.or_else(|| self.normal_for(first.id))
        } else { self.placement(first.id) };
        let saved_position = if store_position { frame } else { None };
        for other in self.settings.groups.iter_mut().filter(|group| group.id != id) {
            if let Some(old) = &mut other.members {
                old.retain(|member| !windows.iter().any(|window| member.is_window(window)));
            }
        }
        if let Some(existing) = self.settings.groups.iter_mut().find(|group| group.id == id) {
            existing.name = name;
            existing.members = Some(members);
            existing.position = saved_position;
        } else {
            self.settings.groups.push(SavedGroup { id, name, members: Some(members),
                position: saved_position, use_legacy_names: false, ..SavedGroup::default() });
        }
        let destination = self.destination(first.desktop, Some(id));
        let group = self.groups.get_mut(&destination).expect("saved group");
        if mode == Mode::Reserved {
            if store_position && normal_window(&first) { group.normal = frame; }
        } else {
            group.frame = frame;
        }
        for window in windows {
            self.assign(window.id, destination, usize::MAX, false);
            self.entries.get_mut(&window.id).expect("saved member").temporary_title = None;
        }
        let saved = self.persist();
        diagnostics::event("save_position", "group_creation", if !saved { "failed" } else if store_position { "enabled" } else { "disabled" }, Some(id), Some(first.id));
        diagnostics::geometry("group_creation", id, first.id, Some(first.frame), saved_position, frame);
        Some(id)
    }
    pub fn suggested_membership(&self, app: &FoundApp, windows: &[Window]) -> Option<String> {
        for window in windows.iter().filter(|window| app.includes(window)) {
            if let Some((_, name)) = self.member_source(window.id, 0) { return Some(name); }
        }
        self.settings.groups.iter().find(|group| app.listed_in(group, windows)).map(|group| group.name.clone())
    }

    pub fn create_suggested_groups(&mut self, catalog: &Discovery, choices: &BTreeMap<Proposal, BTreeSet<App>>) -> bool {
        self.scan();
        let windows: Vec<_> = self.entries.values().map(|entry| entry.window.clone()).collect();
        let mut settings = self.settings.clone();
        let mut selected = BTreeSet::new();
        let mut updated = None;
        let mut created = 0;
        for (&proposal, apps) in choices.iter().filter(|(_, apps)| !apps.is_empty()) {
            let mut rules = Vec::new();
            for app in apps {
                let Some(found) = catalog.get(app).filter(|found| found.detected && proposal.apps().contains(app) && selected.insert(*app)) else {
                    self.status = "Select each application in only one suggestion.".into();
                    return false;
                };
                if let Some(group) = self.suggested_membership(found, &windows) {
                    self.status = format!("{} is already grouped in {}. Review your selections.", app.name(), group);
                    return false;
                }
                rules.extend(found.rules.iter().cloned());
            }
            if let Some(id) = proposal.destination() {
                let Some(group) = settings.groups.iter_mut().find(|group| group.id == id && suggestions::is_agent_harness(group)) else {
                    self.status = "The selected Agent Harness group has changed. Review your selections.".into();
                    return false;
                };
                if group.members.is_some() && !group.include_rules_with_members {
                    // Rules in older saved selections were inert.
                    group.rules.iter_mut().for_each(|rule| rule.enabled = false);
                    group.include_rules_with_members = true;
                }
                group.rules.extend(rules);
                updated = Some(id);
            } else {
                let id = settings.next_group();
                let title = proposal.title();
                let mut name = title.to_owned();
                let mut suffix = 2;
                while settings.groups.iter().any(|group| group.name.trim().eq_ignore_ascii_case(&name)) {
                    name = format!("{title} ({suffix})");
                    suffix += 1;
                }
                settings.groups.push(SavedGroup { id, name, rules, ..SavedGroup::default() });
                created += 1;
            }
        }

        if selected.is_empty() { return false; }
        let id = updated.unwrap_or_else(|| settings.groups.last().expect("created group").id);
        if !self.finish_members_edit(id, None, "create_suggested_groups", Ok(settings)) { return false; }
        self.status = match (created, updated) {
            (0, _) => "Added applications to Agent Harness. View it in Saved groups.".into(),
            (1, None) => "Created 1 group. View it in Saved groups.".into(),
            (count, None) => format!("Created {count} groups. View them in Saved groups."),
            (count, Some(_)) => format!("Created {count} and updated Agent Harness. View the groups in Saved groups."),
        };
        true
    }

    pub fn member_source(&self, id: WindowId, destination: GroupId) -> Option<(GroupId, String)> {
        let entry = self.entries.get(&id)?;
        let live = self.groups.get(&entry.group)?;
        if live.saved.is_some_and(|id| id != destination) {
            return Some((entry.group, self.group_label(id).unwrap_or("Saved group").to_owned()));
        }
        if live.saved.is_none() && live.tabs.len() > 1 {
            return Some((entry.group, format!("Unsaved group ({} tabs)", live.tabs.len())));
        }
        None
    }

    pub fn add_saved_member(&mut self, id: GroupId, target: &Window, from: Option<GroupId>) {
        self.add_saved_member_with(id, target, from, None, MemberMatch::Smart, MemberLabel::Smart);
    }

    pub fn add_saved_member_with(&mut self, id: GroupId, target: &Window, from: Option<GroupId>,
                                 custom_name: Option<String>, match_mode: MemberMatch, label_mode: MemberLabel) {
        diagnostics::event("edit_members", "add", "requested", Some(id), Some(target.id));
        let clean_name = custom_name.map(|value| value.trim().to_owned()).filter(|value| !value.is_empty());
        let changes = (|| -> Result<Settings, &'static str> {
            let window = self.window(target.id).filter(|window| {
                window.current && window.process_started == target.process_started &&
                    window.pid == target.pid && window.thread == target.thread && win::same_window(window)
            }).ok_or("This window is no longer available.")?;
            let identity = window.key().ok_or("Identify this window or Chrome profile before adding it.")?;
            if self.member_source(window.id, id).map(|source| source.0) != from {
                return Err("The window's source group has changed. Review it and try again.");
            }
            let entry = &self.entries[&window.id];
            let old_group = self.groups[&entry.group].saved;
            let name = clean_name.or_else(|| manual_title(entry, old_group, &self.settings).map(str::to_owned));
            let mut settings = self.settings.clone();
            let members = settings.groups.iter_mut().find(|group| group.id == id)
                .and_then(|group| group.members.as_mut()).ok_or("The saved selection no longer exists.")?;
            if members.iter().any(|member| member.is_window(window) ||
                (!self.entries.contains_key(&member.window) && member.identity == identity && member.title == window.title)) {
                return Err("This window is already in the saved selection.");
            }
            if let Some(member) = members.iter_mut().find(|member| {
                (member.identity == identity || member.matches_app_update(window))
                    && !self.window(member.window).is_some_and(|live| member.is_window(live))
            }) {
                member.identity = identity;
                member.title = window.title.clone();
                member.bind(window);
                if name.is_some() { member.name = name; }
                member.match_mode = match_mode;
                member.label_mode = label_mode;
            } else {
                let mut member = SavedMember {
                    identity, by_executable: false, match_mode, label_mode,
                    title: window.title.clone(), name, ..SavedMember::default()
                };
                member.bind(window);
                members.push(member);
            }
            for other in settings.groups.iter_mut().filter(|group| group.id != id) {
                if let Some(members) = &mut other.members {
                    members.retain(|member| !member.is_window(window));
                }
            }
            Ok(settings)
        })();
        self.finish_members_edit(id, Some(target.id), "add", changes);
    }

    #[cfg(test)]
    pub fn add_executable_member(&mut self, id: GroupId, path: &Path, profile: Option<&Profile>) -> bool {
        self.add_executable_member_with(id, path, profile, None, MemberMatch::Smart, MemberLabel::Smart)
    }

    pub fn add_executable_member_with(&mut self, id: GroupId, path: &Path, profile: Option<&Profile>,
                                      custom_name: Option<String>, match_mode: MemberMatch, label_mode: MemberLabel) -> bool {
        let name = custom_name.map(|value| value.trim().to_owned()).filter(|value| !value.is_empty());
        let changes = (|| {
            if !path.is_absolute() || !path.is_file() || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) {
                return Err("Enter the full path to an existing .exe file.");
            }
            let path = std::fs::canonicalize(path).map_err(|_| "The executable path could not be opened.")?;
            let window = Window { exe: path.to_string_lossy().into_owned(), profile: profile.cloned(), ..Window::default() };
            let identity = window.key().ok_or("Select the Chrome profile to save with this executable.")?;
            let mut settings = self.settings.clone();
            if settings.groups.iter().flat_map(|group| group.members.iter().flatten()).any(|member| member.identity == identity) {
                return Err("This application or Chrome profile is already in a saved group. Use Move here to move an open window.");
            }
            let members = settings.groups.iter_mut().find(|group| group.id == id)
                .and_then(|group| group.members.as_mut()).ok_or("The saved selection no longer exists.")?;
            let title = profile.map_or_else(|| window.app().to_owned(), |profile| format!("Chrome · {}", profile.label));
            members.push(SavedMember {
                identity, by_executable: true, match_mode, label_mode, title, name, ..SavedMember::default()
            });
            Ok(settings)
        })();
        self.finish_members_edit(id, None, "add_executable", changes)
    }

    pub fn move_saved_member(&mut self, id: GroupId, index: usize, delta: isize) -> bool {
        let mut settings = self.settings.clone();
        let Some(group) = settings.groups.iter_mut().find(|group| group.id == id) else { return false; };
        let Some(members) = group.members.as_mut() else { return false; };
        let Some(target) = index.checked_add_signed(delta).filter(|&target| target < members.len()) else { return false; };
        if index >= members.len() || target == index { return false; }
        members.swap(index, target);
        group.sort = Sort::Manual;
        let saved = self.finish_members_edit(id, None, "reorder", Ok(settings));
        if saved {
            if let Some(live) = self.groups.values_mut().find(|live| live.saved == Some(id)) {
                live.sort = Sort::Manual;
            }
            self.reorder();
        }
        saved
    }

    pub fn update_saved_member(&mut self, id: GroupId, index: usize, custom_name: Option<String>,
                               match_mode: MemberMatch, label_mode: MemberLabel) -> bool {
        let mut settings = self.settings.clone();
        let Some(members) = settings.groups.iter_mut().find(|group| group.id == id).and_then(|group| group.members.as_mut()) else { return false; };
        let Some(member) = members.get_mut(index) else { return false; };
        member.name = custom_name.map(|value| value.trim().to_owned()).filter(|value| !value.is_empty());
        member.match_mode = match_mode;
        member.label_mode = label_mode;
        let window = self.window(member.window).filter(|window| member.is_window(window)).map(|window| window.id);
        self.finish_members_edit(id, window, "update_member", Ok(settings))
    }

    pub fn remove_saved_member(&mut self, id: GroupId, index: usize) {
        let mut settings = self.settings.clone();
        let Some(members) = settings.groups.iter_mut().find(|group| group.id == id).and_then(|group| group.members.as_mut()) else { return; };
        if index >= members.len() { return; }
        let member = members.remove(index);
        let window = self.window(member.window).filter(|window| member.is_window(window)).map(|window| window.id);
        diagnostics::event("edit_members", "remove", "requested", Some(id), window);
        if self.finish_members_edit(id, window, "remove", Ok(settings)) {
            if let Some(entry) = window.and_then(|window| self.entries.get_mut(&window)) {
                if member.name.is_some() { entry.temporary_title = member.name; }
            }
        }
    }

    pub fn sync_priority_items(&mut self, id: GroupId) -> bool {
        let mut settings = self.settings.clone();
        let open: Vec<_> = self.entries.values()
            .filter(|entry| entry.window.current)
            .map(|entry| entry.window.clone())
            .collect();
        let chrome_profiles = win::default_chrome_profiles();
        let Some(group) = settings.groups.iter_mut().find(|group| group.id == id && group.members.is_none()) else { return false; };
        let is_chrome_group = group.name.eq_ignore_ascii_case("chrome")
            || group.rules.iter().any(|rule| {
                rule.process.value.to_ascii_lowercase().contains("chrome.exe")
                    || rule.identity.as_deref().is_some_and(|key| key.starts_with("chrome:"))
            });
        let mut candidates = Vec::new();
        for (key, label) in &group.member_names {
            if !label.trim().is_empty() {
                candidates.push(SavedOrderItem { key: key.clone(), label: label.clone(), match_title: None });
            }
        }
        if group.use_legacy_names {
            for (key, label) in &settings.names {
                if label.trim().is_empty() { continue; }
                let belongs = (is_chrome_group && key.starts_with("chrome:"))
                    || open.iter().any(|w| group.rule_index(w).is_some() && w.key().as_deref() == Some(key.as_str()));
                if belongs {
                    candidates.push(SavedOrderItem { key: key.clone(), label: label.clone(), match_title: None });
                }
            }
        }
        if is_chrome_group {
            for profile in chrome_profiles {
                let key = profile.key();
                let label = group.member_names.get(&key)
                    .or_else(|| group.use_legacy_names.then(|| settings.names.get(&key)).flatten())
                    .cloned()
                    .unwrap_or(profile.label);
                candidates.push(SavedOrderItem { key, label, match_title: None });
            }
        }
        for window in &open {
            if group.rule_index(window).is_none() { continue; }
            if let Some(item) = priority_item_for_window(window, group, &settings.names) {
                candidates.push(item);
            }
        }
        let mut added = false;
        for item in candidates {
            if !group.priority_order.iter().any(|existing| existing.key == item.key) {
                group.priority_order.push(item);
                added = true;
            }
        }
        if !added { return false; }
        self.finish_members_edit(id, None, "sync_priority", Ok(settings))
    }

    pub fn add_priority_window(&mut self, id: GroupId, window: &Window) -> bool {
        let mut settings = self.settings.clone();
        let Some(group) = settings.groups.iter_mut().find(|group| group.id == id && group.members.is_none()) else { return false; };
        let Some(item) = priority_item_for_window(window, group, &settings.names) else { return false; };
        if group.priority_order.iter().any(|existing| existing.key == item.key) { return false; }
        group.priority_order.push(item);
        self.finish_members_edit(id, None, "add_priority", Ok(settings))
    }

    pub fn move_priority_item(&mut self, id: GroupId, index: usize, delta: isize) -> bool {
        let mut settings = self.settings.clone();
        let Some(group) = settings.groups.iter_mut().find(|group| group.id == id && group.members.is_none()) else { return false; };
        let Some(target) = index.checked_add_signed(delta).filter(|&target| target < group.priority_order.len()) else { return false; };
        if index >= group.priority_order.len() || target == index { return false; }
        group.priority_order.swap(index, target);
        group.sort = Sort::Manual;
        let saved = self.finish_members_edit(id, None, "reorder_priority", Ok(settings));
        if saved {
            if let Some(live) = self.groups.values_mut().find(|live| live.saved == Some(id)) {
                live.sort = Sort::Manual;
            }
            self.reorder();
        }
        saved
    }

    pub fn rename_priority_item(&mut self, id: GroupId, index: usize, custom_name: &str) -> bool {
        let trimmed = custom_name.trim();
        if trimmed.is_empty() { return false; }
        let mut settings = self.settings.clone();
        let Some(group) = settings.groups.iter_mut().find(|group| group.id == id && group.members.is_none()) else { return false; };
        let Some(item) = group.priority_order.get_mut(index) else { return false; };
        item.label = trimmed.to_owned();
        if item.match_title.is_none() {
            group.member_names.insert(item.key.clone(), trimmed.to_owned());
        }
        self.finish_members_edit(id, None, "rename_priority", Ok(settings))
    }

    pub fn remove_priority_item(&mut self, id: GroupId, index: usize) -> bool {
        let mut settings = self.settings.clone();
        let Some(group) = settings.groups.iter_mut().find(|group| group.id == id && group.members.is_none()) else { return false; };
        if index >= group.priority_order.len() { return false; }
        group.priority_order.remove(index);
        self.finish_members_edit(id, None, "remove_priority", Ok(settings))
    }

    fn finish_members_edit(&mut self, group: GroupId, window: Option<WindowId>, operation: &'static str,
                           changes: Result<Settings, &'static str>) -> bool {
        let saved = changes.map_err(str::to_owned).and_then(|settings| {
            save_file(&self.file, &settings)?;
            Ok(settings)
        });
        match saved {
            Ok(settings) => {
                self.settings = settings;
                if let Some(entry) = window.and_then(|id| self.entries.get_mut(&id)) { entry.manual = false; }
                self.status.clear();
                let target = window.unwrap_or_default();
                let selected = |manager: &Self| manager.groups.values().find(|live| live.saved == Some(group))
                    .map_or(0, |live| live.current);
                diagnostics::transition(operation, group, selected(self), target, win::foreground());
                self.scan();
                self.defer_scan = Instant::now() + Duration::from_millis(90);
                diagnostics::transition("members_applied", group, selected(self), target, win::foreground());
                diagnostics::event("edit_members", operation, "saved", Some(group), window);
                win::request_tick();
                true
            }
            Err(error) => {
                self.status = error;
                diagnostics::event("edit_members", operation, "failed", Some(group), window);
                false
            }
        }
    }

    pub fn group_selected(&mut self, ids: &[WindowId]) {
        let Some(first) = ids.first().and_then(|id| self.window(*id)).cloned() else { return; };
        let selected: Vec<_> = ids.iter().copied().filter(|id| {
            self.window(*id).is_some_and(|window| window.current && window.desktop == first.desktop)
        }).collect();
        if selected.len() < 2 { return; }
        let previous = &self.groups[&self.entries[&first.id].group];
        if previous.tabs.len() == selected.len() && selected.iter().all(|id| previous.tabs.contains(id)) { return; }
        let frame = previous.frame;
        let group = self.make_group(first.desktop, None);
        self.groups.get_mut(&group).expect("new group").frame = frame;
        for id in selected {
            self.assign(id, group, usize::MAX, true);
            self.place_new(id, group);
        }
    }
    pub(super) fn detach(&mut self, id: WindowId, position: Option<(i32,i32)>) {
        let Some(window) = self.window(id).cloned() else { return; };
        let pre_normal = self.reserved.get(&id).filter(|r| r.was_maximized)
            .and_then(|r| self.entries.get(&id).and_then(|e| e.last_normal).or(r.native_return));
        let group = self.make_group(window.desktop, None);
        self.assign(id, group, 0, true);
        if let Some((x, y)) = position {
            let mut bounds = pre_normal.unwrap_or_else(|| if window.frame.maximized { window.normal } else { window.frame });
            bounds.x = x - 32;
            bounds.y = y + 8;
            bounds.maximized = false;
            let bounds = accessible(bounds, &window, self.entries[&id].last_normal);
            win::place(id, bounds, true);
            if !bounds.maximized && !bounds.minimized {
                self.groups.get_mut(&group).expect("detached group").normal = Some(bounds);
            }
        }
    }
    pub(super) fn drop_tab(&mut self, tab: WindowId, point: (i32,i32)) {
        let destination = self.views.iter().rev().find_map(|view| {
            let hit = win::overlay_hit(view, point)?;
            let id = match hit { Hit::Tab(id) => id, _ => view.selected };
            let entry = self.entries.get(&id)?;
            let group = self.groups.get(&entry.group)?;
            let index = group.tabs.iter().position(|current| *current == id)?;
            Some((entry.group, id, index))
        });
        if let Some((target, id, index)) = destination {
            if id == tab { return; }
            let Some(entry) = self.entries.get(&tab) else { return; };
            if entry.group == target && !self.settings.behavior.reorder { return; }
            let from = entry.group;
            self.assign(tab, target, index, from != target || entry.manual);
            if from == target {
                self.store_manual_order(target);
            } else { self.place_new(tab, target); }
            self.select(tab);
        } else {
            self.detach(tab, Some(point));
            self.select(tab);
        }
    }
    pub fn launch(&mut self, id: WindowId) {
        let Some(window) = self.window(id).cloned() else { return; };
        match win::launch(&window) {
            Ok(()) => self.pending.push(Pending { origin: id, key: window.key(), exe: normalized_path(&window.exe),
                expires: Instant::now() + Duration::from_secs(20) }),
            Err(error) => { self.status = error; if window.chrome() && window.profile.is_none() { self.profile_picker = Some(id); } }
        }
    }
    pub(super) fn save_application_group(&mut self, id: WindowId) -> Option<GroupId> {
        let window = self.window(id).filter(|window| !window.exe.is_empty())?;
        let rule = Rule::application(window);
        let name = window.app().to_owned();
        let id = self.settings.next_group();
        self.settings.groups.push(SavedGroup { id, name, rules: vec![rule], use_legacy_names: false, ..SavedGroup::default() });
        self.save();
        Some(id)
    }
    fn store_manual_order(&mut self, group: GroupId) {
        let Some(live) = self.groups.get_mut(&group) else { return; };
        live.sort = Sort::Manual;
        let Some(saved) = self.settings.groups.iter_mut().find(|group| Some(group.id) == live.saved) else { return; };
        if let Some(members) = saved.members.as_mut() {
            // Reorder the currently bound slots while keeping closed members in their saved positions.
            let mut positions: Vec<_> = members.iter().enumerate().filter_map(|(index, member)| {
                live.tabs.iter().any(|tab| member.is_window(&self.entries[tab].window)).then_some(index)
            }).collect();
            let ordered: Vec<_> = live.tabs.iter().filter_map(|tab| {
                members.iter().find(|member| member.is_window(&self.entries[tab].window)).cloned()
            }).collect();
            for (index, member) in positions.drain(..).zip(ordered) { members[index] = member; }
        }
        saved.sort = Sort::Manual;
        self.save();
    }
    pub(super) fn sort(&mut self, group: GroupId, action: Action) {
        use Action::*;
        if action == SortManual { self.store_manual_order(group); return; }
        let Some(live) = self.groups.get_mut(&group) else { return; };
        match action {
            SortCreated => live.sort = Sort::Created,
            SortJoined => live.sort = Sort::Joined, SortApplication => live.sort = Sort::Application,
            SortTitle => live.sort = Sort::Title, SortRules => live.sort = Sort::Inclusion,
            Ascending => live.descending = false, Descending => live.descending = true,
            _ => return,
        }
        if let Some(saved) = self.settings.groups.iter_mut().find(|group| Some(group.id) == live.saved) {
            saved.sort = live.sort; saved.descending = live.descending; self.save();
        }
        self.reorder();
    }
    pub(super) fn request_close(&self, id: WindowId) {
        let Some(entry) = self.entries.get(&id).filter(|entry| win::same_window(&entry.window)) else { return; };
        diagnostics::event("close", "request", if win::close(id) { "posted" } else { "failed" }, Some(entry.group), Some(id));
    }

    pub fn action(&mut self, id: WindowId, action: Action) {
        use Action::*;
        let Some(entry) = self.entries.get(&id) else { return; };
        let group_id = entry.group;
        let window = entry.window.clone();
        let Some(group) = self.groups.get(&group_id) else { return; };
        let tabs = group.tabs.clone();
        let Some(index) = tabs.iter().position(|tab| *tab == id) else { return; };
        match action {
            Previous => self.select(tabs[(index + tabs.len() - 1) % tabs.len()]),
            Next => self.select(tabs[(index + 1) % tabs.len()]),
            First => self.select(tabs[0]), Last => self.select(tabs[tabs.len() - 1]),
            Rename => self.open_rename(id), New => self.launch(id), Close => self.request_close(id),
            CloseOther | CloseAll | CloseApplication => {
                for tab in tabs {
                    if action == CloseAll || action == CloseOther && tab != id ||
                        action == CloseApplication && self.window(tab).is_some_and(|other| other.exe.eq_ignore_ascii_case(&window.exe)) {
                        self.request_close(tab);
                    }
                }
            }
            Left | Right => {
                let group = self.groups.get_mut(&group_id).expect("known group");
                group.sort = Sort::Manual;
                let next = if action == Left { index.saturating_sub(1) } else { (index + 1).min(tabs.len() - 1) };
                group.tabs.swap(index,next);
                self.store_manual_order(group_id);
            }
            AddUngrouped | AddAll => {
                let selected: Vec<_> = self.entries.iter().filter_map(|(&other, entry)| {
                    (entry.window.current && entry.window.desktop == window.desktop && entry.group != group_id &&
                        normalized_path(&entry.window.exe) == normalized_path(&window.exe) &&
                        (action == AddAll || self.groups.get(&entry.group).is_some_and(|group| group.tabs.len() == 1)))
                        .then_some(other)
                }).collect();
                for tab in selected { self.assign(tab, group_id, usize::MAX, true); self.place_new(tab, group_id); }
                self.select(id);
            }
            Detach => { self.detach(id, None); self.select(id); }
            DetachAll => { for tab in tabs { self.detach(tab, None); } self.select(id); }
            Extract | Split => {
                let mut destinations = HashMap::new();
                for tab in tabs {
                    let Some(exe) = self.window(tab).map(|window| normalized_path(&window.exe)) else { continue; };
                    if action == Extract && exe != normalized_path(&window.exe) { continue; }
                    let target = *destinations.entry(exe).or_insert_with(|| self.make_group(window.desktop, None));
                    self.assign(tab, target, usize::MAX, true);
                }
                self.select(id);
            }
            GroupWith => {
                match win::pick_window() {
                    Ok(Some(other)) if other.id != id && other.desktop == window.desktop => {
                        self.scan();
                        if self.window(id).is_some() && self.window(other.id).is_some() &&
                            !self.groups[&self.entries[&id].group].tabs.contains(&other.id) {
                            let group = self.entries[&id].group;
                            self.assign(other.id, group, usize::MAX, true);
                            self.place_new(other.id, group);
                            self.sync_open_row(group);
                        }
                        self.select(id);
                    }
                    Ok(_) => self.select(id),
                    Err(error) => { self.status = error; self.select(id); }
                }
            }
            Restore | RestoreAll => self.restore_group((action == Restore).then_some(group_id)),
            _ => self.sort(group_id, action),
        }
    }
    fn restore_group(&mut self, one: Option<GroupId>) {
        let mut targets = Vec::new();
        let mut unmaximize = Vec::new();
        for (&id, group) in &mut self.groups {
            if one.is_some_and(|only| only != id) { continue; }
            if let Some(position) = self.settings.groups.iter().find(|saved| Some(saved.id) == group.saved).and_then(|saved| saved.position).filter(|position| position.usable() && !position.minimized) {
                group.frame = Some(position);
                group.normal = (!position.maximized && !position.minimized).then_some(position);
                diagnostics::event("restore", "default_position", "requested", Some(id), Some(group.current));
                targets.extend(group.tabs.iter().map(|&window| (window, position)));
            } else if group.tabs.iter().any(|tab| self.reserved.get(tab).is_some_and(|r| r.was_maximized)) {
                unmaximize.push((id, group.current));
            }
        }
        for (group_id, active_id) in unmaximize {
            if let Some(restore) = self.unmaximize_open_row_group(group_id, active_id) {
                win::place_open_row_restored(active_id, restore);
                self.sync_open_row(group_id);
            }
        }
        for (id, position) in targets {
            if self.window(id).is_some_and(|window| window.current) {
                self.apply_placement(id, position, "restore_default", true);
            }
        }
        win::request_tick();
    }
}

fn clean_doc_title(window: &Window) -> String {
    let raw = window.title.trim();
    if raw.is_empty() { return window.app_label(); }
    for suffix in [" - Excel", " - Word", " - PowerPoint", " - File Explorer", " - Notepad"] {
        if let Some(stem) = raw.strip_suffix(suffix) {
            let stem = stem.trim();
            if !stem.is_empty() { return stem.to_owned(); }
        }
    }
    raw.to_owned()
}

fn priority_item_for_window(window: &Window, group: &SavedGroup, global_names: &BTreeMap<String, String>) -> Option<SavedOrderItem> {
    let key = window.key()?;
    if window.chrome() {
        let label = group.member_names.get(&key)
            .or_else(|| group.use_legacy_names.then(|| global_names.get(&key)).flatten())
            .cloned()
            .or_else(|| window.profile.as_ref().map(|profile| profile.label.clone()))
            .unwrap_or_else(|| clean_doc_title(window));
        Some(SavedOrderItem { key, label, match_title: None })
    } else {
        let doc = clean_doc_title(window);
        let order_key = format!("{key}|title:{}", doc.to_lowercase());
        Some(SavedOrderItem { key: order_key, label: doc.clone(), match_title: Some(doc) })
    }
}
