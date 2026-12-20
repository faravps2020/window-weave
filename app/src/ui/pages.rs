use super::*;

impl App {
    pub(super) fn workspace(&mut self, ui: &mut egui::Ui, manager: Option<&mut Manager>) {
        let lang = manager.as_ref().map(|m| m.settings.language).unwrap_or(self.language);
        let Some(manager) = manager else {
            panel(ui, |ui| {
                tr_heading(ui, lang, "Open windows", 19.0);
                tr_wrapped(ui, lang, "Open two Windows apps to create your first tab group.", 13.0, MUTED);
            });
            return;
        };
        let mut windows = manager.windows();
        windows.sort_by_key(|window| (manager.group_label(window.id).unwrap_or("").to_lowercase(), window.app().to_lowercase(), window.title.clone()));
        self.selected.retain(|id| windows.iter().any(|window| window.id == *id));
        panel(ui, |ui| {
            ui.horizontal(|ui| {
                tr_heading(ui, lang, "Open windows", 19.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled_ui(self.selected.len() > 1, |ui| tr_button(ui, lang, "Group selected")).inner.clicked() {
                        manager.group_selected(&self.selected.iter().copied().collect::<Vec<_>>());
                    }
                });
            });
            tr_wrapped(ui, lang, "Select windows to group them, or drag one window’s tab onto another.", 13.0, MUTED);
            ui.add_space(8.0);
            if windows.is_empty() { tr_wrapped(ui, lang, "Open a Windows app to see it here.", 13.0, MUTED); }
            for window in &windows {
                ui.separator();
                let mut selected = self.selected.contains(&window.id);
                let title = manager.title(window.id);
                let app = if window.app().is_empty() { tr(lang, "Windows application") } else { window.app() };
                let profile = if window.chrome() {
                    format!(" · {}", window.profile.as_ref().map(|p| p.label.as_str()).unwrap_or(tr(lang, "Choose profile")))
                } else { String::new() };
                let group = manager.group_label(window.id).map(|group| format!(" · {group}")).unwrap_or_default();
                let wide = ui.available_width() >= 440.0;
                let mut details = |ui: &mut egui::Ui| {
                    if tr_hover(ui.checkbox(&mut selected, ""), lang, "Select window").changed() {
                        if selected { self.selected.insert(window.id); } else { self.selected.remove(&window.id); }
                    }
                    let width = (ui.available_width() - if wide { 222.0 } else { 0.0 }).max(1.0);
                    ui.allocate_ui_with_layout(Vec2::new(width, 39.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_max_width(width);
                        bounded_title(ui, &title, 14.0, INK, true)
                            .on_hover_ui(|ui| { title_label(ui, &title, 14.0, INK, false); });
                        bounded_title(ui, &format!("{app}{profile}{group}"), 12.0, MUTED, false);
                    });
                };
                let mut controls = |ui: &mut egui::Ui| {
                    if tr_button_sized(ui, [62.0, 24.0], lang, "Switch").clicked() { manager.select(window.id); }
                    if tr_button_sized(ui, [70.0, 24.0], lang, "Rename").clicked() { manager.open_rename(window.id); }
                    if window.chrome() && tr_button_sized(ui, [62.0, 24.0], lang, "Profile").clicked() {
                        manager.profile_picker = Some(window.id);
                    }
                };
                if wide {
                    ui.horizontal(|ui| { details(ui); controls(ui); });
                } else {
                    ui.horizontal(details);
                    ui.horizontal_wrapped(controls);
                }
            }
            if !self.selected.is_empty() {
                ui.add_space(12.0);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.group_name).desired_width(180.0).hint_text("Group name"));
                    tr_checkbox(ui, lang, &mut self.position, "Save position");
                    let save_resp = ui.add_enabled_ui(!self.group_name.trim().is_empty(), |ui| tr_button(ui, lang, "Save and rejoin")).inner;
                    if tr_hover(save_resp, lang, "Save these selected windows as a group for reopening.").clicked() {
                        if let Some(saved) = manager.make_persistent(&self.selected.iter().copied().collect::<Vec<_>>(), self.group_name.trim().to_owned(), self.position) {
                            self.edited_group = Some(saved);
                            self.group_name.clear();
                            self.page = Page::Groups;
                        }
                    }
                });
            }
        });
    }
    pub(super) fn groups(&mut self, ui: &mut egui::Ui, manager: &mut Manager) {
        let lang = manager.settings.language;
        if let Some(group) = self.editing_members {
            if manager.settings.groups.iter().any(|saved| saved.id == group && saved.members.is_some()) {
                self.edit_members(ui, manager, group);
                return;
            }
            self.editing_members = None;
        }
        let windows = manager.pickable_windows();
        let live_position = self.edited_group.and_then(|id| manager.position_snapshot(id));
        let mut position_change = None;
        let mut priority_op: Option<PriorityOp> = None;
        let settings = &mut manager.settings;
        let mut changed = false;
        let mut reset = None;
        panel(ui, |ui| {
            ui.horizontal(|ui| {
                tr_heading(ui, lang, "Groups", 19.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if tr_button(ui, lang, "New group").clicked() {
                        let id = settings.next_group();
                        settings.groups.push(SavedGroup { id, enabled: false, use_legacy_names: false, ..SavedGroup::default() });
                        self.edited_group = Some(id);
                        changed = true;
                    }
                });
            });
            tr_wrapped(ui, lang, "Saved selections use chosen windows. Other windows join the first enabled automatic group that matches.", 13.0, MUTED);
            ui.add_space(8.0);
            let mut delete = None;
            let mut movement = None;
            let total = settings.groups.len();
            let compact = ui.available_width() < 580.0;
            let name_width = (ui.available_width() - if compact { 125.0 } else { 440.0 }).max(70.0);
            for (index, group) in settings.groups.iter_mut().enumerate() {
                ui.push_id(group.id, |ui| {
                    let mut group_summary = |ui: &mut egui::Ui| {
                        changed |= tr_hover(ui.checkbox(&mut group.enabled, ""), lang, "Enable group").changed();
                        let short = short_label(&group.name, (name_width / 8.0) as usize);
                        let name = if let Some(image) = title_image(ui, &short, 14.0, false) {
                            Button::image(image.max_width((name_width - 20.0).max(1.0)).tint(INK))
                        } else {
                            Button::new(&short).truncate()
                        };
                        if ui.add_sized([name_width, 26.0], name.selected(self.edited_group == Some(group.id)))
                            .on_hover_ui(|ui| { title_label(ui, &group.name, 14.0, INK, false); }).clicked() {
                            self.edited_group = Some(group.id);
                        }
                        let count = if let Some(members) = &group.members { members.len() } else { group.rules.len() };
                        let count_label = tr_count_kind(lang, count, group.members.is_some());
                        if let Some(image) = title_image(ui, &count_label, 13.0, false) {
                            ui.add_sized([85.0, 26.0], egui::Image::from(image).tint(MUTED));
                        } else {
                            let label = RichText::new(count_label).color(MUTED);
                            ui.add_sized([85.0, 26.0], egui::Label::new(label).truncate().halign(egui::Align::Min));
                        }
                    };
                    let (move_to, reset_names, removed) = if compact {
                        ui.horizontal(group_summary);
                        ui.horizontal_wrapped(|ui| group_controls(ui, lang, index, total)).inner
                    } else {
                        ui.horizontal(|ui| {
                            group_summary(ui);
                            group_controls(ui, lang, index, total)
                        }).inner
                    };
                    if let Some(move_to) = move_to { movement = Some((index, move_to)); }
                    if reset_names { reset = Some(group.id); }
                    if removed { delete = Some(index); }
                });
            }
            if let Some((from, to)) = movement { settings.groups.swap(from, to); changed = true; }
            if let Some(index) = delete { settings.groups.remove(index); changed = true; }
        });
        ui.add_space(16.0);
        if let Some(group) = settings.groups.iter_mut().find(|group| Some(group.id) == self.edited_group) {
            ui.push_id(group.id, |ui| panel(ui, |ui| {
                let kind = if group.members.is_some() { "Saved selection" } else { "Automatic group" };
                tr_heading(ui, lang, kind, 18.0);
                if let Some(members) = &group.members {
                    tr_wrapped(ui, lang, "Selected windows rejoin using their application or Chrome profile.", 13.0, MUTED);
                    for member in members {
                        title_label(ui, member.name.as_deref().unwrap_or(&member.title), 13.0, INK, false);
                    }
                    if tr_button(ui, lang, "Edit members").clicked() {
                        self.editing_members = Some(group.id);
                        self.executable_path = None;
                        ui.ctx().request_repaint();
                    }
                } else {
                    tr_wrapped(ui, lang, "Enable the group and the inclusion rules you want it to use.", 13.0, MUTED);
                }
                egui::Grid::new(("group_meta_grid", group.id))
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .min_row_height(28.0)
                    .show(ui, |ui| {
                        ui.spacing_mut().interact_size.y = 26.0;
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            tr_label(ui, lang, "Name", 13.5, INK, false);
                        });
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            changed |= editable_title(ui, lang, &mut group.name, "Group name", 180.0);
                            tr_combo(ui, "order", Some(190.0), tr(lang, group.sort.label()), |ui| {
                                for value in Sort::ALL {
                                    if tr_selectable(ui, group.sort == value, tr(lang, value.label())).clicked() {
                                        group.sort = value;
                                        changed = true;
                                    }
                                }
                            });
                            changed |= tr_checkbox(ui, lang, &mut group.descending, "Descending").changed();
                        });
                        ui.end_row();

                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            tr_label(ui, lang, "Tab bar mode", 13.5, INK, false);
                        });
                        let mode_label = |mode: Option<Mode>| tr(lang, mode.map_or("Use global setting", Mode::label));
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            tr_combo(ui, "group_tab_bar_mode", Some(190.0), mode_label(group.tab_bar_mode), |ui| {
                                for mode in std::iter::once(None).chain(Mode::ALL.map(Some)) {
                                    if tr_selectable(ui, group.tab_bar_mode == mode, mode_label(mode)).clicked() {
                                        group.tab_bar_mode = mode;
                                        changed = true;
                                    }
                                }
                            });
                        });
                        ui.end_row();
                    });
                let mut proposed = group.position;
                let mut has_position = proposed.is_some();
                let mut position_changed = tr_checkbox(ui, lang, &mut has_position, "Set default position").changed();
                if position_changed {
                    proposed = has_position.then(|| live_position.unwrap_or(Bounds { width: 640, height: 480, ..Bounds::default() }));
                }
                if let Some(position) = &mut proposed {
                    ui.horizontal_wrapped(|ui| {
                        for (value, label) in [(&mut position.x,"X "),(&mut position.y,"Y "),(&mut position.width,"Width "),(&mut position.height,"Height ")] {
                            let range = if label == "X " || label == "Y " { -100_000..=100_000 } else { 100..=100_000 };
                            position_changed |= ui.add(egui::DragValue::new(value).prefix(label).range(range)).changed();
                        }
                        position_changed |= tr_checkbox(ui, lang, &mut position.maximized, "Maximized").changed();
                        position_changed |= tr_checkbox(ui, lang, &mut position.minimized, "Minimized").changed();
                    });
                    ui.horizontal_wrapped(|ui| {
                        if let Some(window) = window_source(ui, lang, &windows, "Copy position from a window", &mut self.status) {
                            *position = if window.frame.maximized || window.frame.minimized { window.normal } else { window.frame };
                            position.maximized = window.frame.maximized;
                            position.minimized = window.frame.minimized;
                            position_changed = true;
                        }
                    });
                }
                if position_changed { position_change = Some((group.id, proposed)); }
                if group.members.is_none() {
                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(6.0);
                    let gid = group.id;
                    let matching_open: Vec<_> = windows.iter()
                        .filter(|w| group.rule_index(w).is_some() && group.priority_index(w).is_none())
                        .cloned().collect();
                    ui.horizontal_wrapped(|ui| {
                        tr_label(ui, lang, "Tab priority & saved names", 14.5, INK, true);
                        if tr_button_sized(ui, [170.0, 28.0], lang, "Load saved / open tabs").clicked() {
                            priority_op = Some(PriorityOp::Sync(gid));
                        }
                        if !matching_open.is_empty() {
                            tr_combo(ui, ("add_priority", gid), Some(180.0), tr(lang, "Add open tab"), |ui| {
                                for win_item in &matching_open {
                                    if selectable_title(ui, false, &short_label(&win_item.title, 48)).clicked() {
                                        priority_op = Some(PriorityOp::AddWindow(gid, win_item.clone()));
                                    }
                                }
                            });
                        }
                    });
                    if group.priority_order.is_empty() {
                        tr_wrapped(ui, lang, "Load saved Chrome profiles or open files (such as Excel workbooks) to reorder their tab priority with ↑/↓.", 12.5, MUTED);
                    } else {
                        let total_items = group.priority_order.len();
                        let card_outer_w = ui.available_width();
                        for (idx, item) in group.priority_order.iter().enumerate() {
                            let is_editing = self.priority_draft.as_ref().is_some_and(|(g, i, _)| *g == gid && *i == idx);
                            let tag = item.match_title.as_deref()
                                .map(|_| tr(lang, "Title"))
                                .unwrap_or_else(|| if item.key.starts_with("chrome:") { tr(lang, "Profile") } else { tr(lang, "App") });
                            ui.push_id(("prio", gid, idx), |ui| {
                                ui.set_max_width(card_outer_w);
                                egui::Frame::new()
                                    .fill(Color32::from_rgb(20, 31, 35))
                                    .stroke(Stroke::new(1.0_f32, LINE))
                                    .corner_radius(6.0)
                                    .inner_margin(Margin::symmetric(8, 6))
                                    .show(ui, |ui| {
                                        let row_w = (card_outer_w - 18.0).max(180.0);
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(row_w, 28.0),
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.set_min_width(row_w);
                                                ui.set_max_width(row_w);
                                                if move_button(ui, lang, true, idx > 0).clicked() { priority_op = Some(PriorityOp::Move(gid, idx, -1)); }
                                                if move_button(ui, lang, false, idx + 1 < total_items).clicked() { priority_op = Some(PriorityOp::Move(gid, idx, 1)); }
                                                if is_editing {
                                                    if let Some((_, _, draft)) = &mut self.priority_draft {
                                                        let gap = ui.spacing().item_spacing.x;
                                                        let field_w = (ui.available_width() - (64.0 + 70.0 + gap * 2.0)).max(80.0);
                                                        let field_id = ui.make_persistent_id(("prio_edit", gid, idx));
                                                        let response = ui.add(egui::TextEdit::singleline(draft).id(field_id).desired_width(field_w));
                                                        if self.priority_draft_focus {
                                                            response.request_focus();
                                                            self.priority_draft_focus = false;
                                                        }
                                                        let enter = response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                                                        let esc = ui.input(|input| input.key_pressed(egui::Key::Escape));
                                                        if enter || tr_button_sized(ui, [64.0, 28.0], lang, "Save").clicked() {
                                                            priority_op = Some(PriorityOp::Rename(gid, idx, draft.clone()));
                                                            self.priority_draft = None;
                                                        } else if esc || tr_button_sized(ui, [70.0, 28.0], lang, "Cancel").clicked() {
                                                            self.priority_draft = None;
                                                        }
                                                    }
                                                } else {
                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                        if tr_button_sized(ui, [76.0, 28.0], lang, "Remove").clicked() {
                                                            priority_op = Some(PriorityOp::Remove(gid, idx));
                                                        }
                                                        if tr_button_sized(ui, [76.0, 28.0], lang, "Rename").clicked() {
                                                            self.priority_draft = Some((gid, idx, item.label.clone()));
                                                            self.priority_draft_focus = true;
                                                        }
                                                        ui.add_sized([52.0, 28.0], egui::Label::new(RichText::new(tag).size(12.0).color(MUTED)));
                                                        let text_w = ui.available_width().max(40.0);
                                                        ui.allocate_ui_with_layout(Vec2::new(text_w, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                                            ui.set_min_width(text_w);
                                                            ui.set_max_width(text_w);
                                                            bounded_title(ui, &item.label, 14.0, INK, false).on_hover_text(&item.label);
                                                        });
                                                    });
                                                }
                                            },
                                        );
                                    });
                            });
                        }
                    }
                }
                ui.add_space(12.0);
                if group.members.is_none() || group.include_rules_with_members {
                    changed |= rules(ui, lang, "Inclusion rules", &mut group.rules, &windows, &mut self.status);
                }
            }));
        }
        if changed { manager.apply_settings(); }
        if let Some(group) = reset { manager.reset_member_names(group); }
        if let Some((group, position)) = position_change { manager.set_default_position(group, position); }
        if let Some(op) = priority_op {
            match op {
                PriorityOp::Sync(gid) => { manager.sync_priority_items(gid); }
                PriorityOp::AddWindow(gid, w) => { manager.add_priority_window(gid, &w); }
                PriorityOp::Move(gid, idx, delta) => { self.priority_draft = None; manager.move_priority_item(gid, idx, delta); }
                PriorityOp::Rename(gid, idx, label) => { manager.rename_priority_item(gid, idx, &label); }
                PriorityOp::Remove(gid, idx) => { self.priority_draft = None; manager.remove_priority_item(gid, idx); }
            }
        }
    }
    pub(super) fn edit_members(&mut self, ui: &mut egui::Ui, manager: &mut Manager, group: GroupId) {
        let lang = manager.settings.language;
        let Some(saved) = manager.settings.groups.iter().find(|saved| saved.id == group) else { return; };
        let name = saved.name.clone();
        let members = saved.members.clone().unwrap_or_default();
        let elevated_app = !win::is_elevated();
        let mut has_elevated_member = false;
        let member_rows: Vec<_> = members.iter().map(|member| {
            let live_window = manager.window(member.window).filter(|window| member.is_window(window)).cloned();
            let admin = elevated_app && live_window.as_ref().is_some_and(|w| win::window_elevated(w.pid));
            if admin { has_elevated_member = true; }
            (live_window, admin)
        }).collect();
        panel(ui, |ui| {
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 84.0).max(1.0);
                ui.allocate_ui_with_layout(Vec2::new(width, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(width);
                    ui.set_max_width(width);
                    bounded_title(ui, &name, 19.0, INK, true);
                });
                if tr_button_sized(ui, [72.0, 28.0], lang, "Done").clicked() {
                    self.editing_members = None;
                    self.executable_path = None;
                    self.member_draft = None;
                    self.member_draft_focus = false;
                    manager.status.clear();
                    ui.ctx().request_repaint();
                }
            });
            if has_elevated_member {
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(Color32::from_rgb(56, 42, 24))
                    .stroke(Stroke::new(1.0_f32, WARNING))
                    .corner_radius(6.0)
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            tr_wrapped(ui, lang, "Some apps run as Administrator. Windows blocks grouping or resizing them until Window Weave also runs as Administrator.", 13.0, WARNING);
                            if tr_button_sized(ui, [185.0, 28.0], lang, "Restart as Administrator").clicked() {
                                match win::restart_as_admin() {
                                    Ok(()) => manager.request_quit = true,
                                    Err(error) => manager.status = error,
                                }
                            }
                        });
                    });
            }
            ui.separator();
            let total_members = members.len();
            let mut reorder_action: Option<(usize, isize)> = None;
            let mut remove_action: Option<usize> = None;
            let mut update_action: Option<(usize, Option<String>, MemberMatch, MemberLabel)> = None;
            let card_outer_w = ui.available_width();
            for (index, member) in members.iter().enumerate() {
                let (live_window, is_admin) = &member_rows[index];
                let status = if live_window.is_some() { tr(lang, "Open") } else { tr(lang, "Closed") };
                let shown_title = live_window.as_ref().map(|window| member.display_title(window))
                    .unwrap_or_else(|| member.name.clone().unwrap_or_else(|| member.title.clone()));
                let editing_row = self.member_draft.as_ref().is_some_and(|(row, _)| *row == index);
                ui.push_id(index, |ui| {
                    ui.set_max_width(card_outer_w);
                    egui::Frame::new()
                        .fill(Color32::from_rgb(20, 31, 35))
                        .stroke(Stroke::new(1.0_f32, LINE))
                        .corner_radius(6.0)
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            let row_w = (card_outer_w - 22.0).max(200.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(row_w, 28.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_min_width(row_w);
                                    ui.set_max_width(row_w);
                                    if move_button(ui, lang, true, index > 0).clicked() { reorder_action = Some((index, -1)); }
                                    if move_button(ui, lang, false, index + 1 < total_members).clicked() { reorder_action = Some((index, 1)); }
                                    if editing_row {
                                        if let Some((_, draft)) = &mut self.member_draft {
                                            let gap = ui.spacing().item_spacing.x;
                                            let field_w = (ui.available_width() - (64.0 + 62.0 + 70.0 + gap * 3.0)).max(80.0);
                                            let field_id = ui.make_persistent_id(("member_edit", group, index));
                                            let response = ui.add(egui::TextEdit::singleline(draft).id(field_id).desired_width(field_w).hint_text("Tab name"));
                                            if self.member_draft_focus {
                                                response.request_focus();
                                                self.member_draft_focus = false;
                                            }
                                            let enter = response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                                            let esc = ui.input(|input| input.key_pressed(egui::Key::Escape));
                                            if enter || tr_button_sized(ui, [64.0, 28.0], lang, "Save").clicked() {
                                                update_action = Some((index, Some(draft.clone()), member.match_mode, member.label_mode));
                                                self.member_draft = None;
                                            } else if tr_button_sized(ui, [62.0, 28.0], lang, "Clear").clicked() {
                                                update_action = Some((index, None, member.match_mode, member.label_mode));
                                                self.member_draft = None;
                                            } else if esc || tr_button_sized(ui, [70.0, 28.0], lang, "Cancel").clicked() {
                                                self.member_draft = None;
                                            }
                                        }
                                    } else {
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if tr_button_sized(ui, [76.0, 28.0], lang, "Remove").clicked() {
                                                remove_action = Some(index);
                                            }
                                            if tr_button_sized(ui, [76.0, 28.0], lang, "Rename").clicked() {
                                                self.member_draft = Some((index, shown_title.clone()));
                                                self.member_draft_focus = true;
                                            }
                                            ui.add_sized([50.0, 28.0], egui::Label::new(RichText::new(status).size(12.5).color(MUTED)));
                                            if *is_admin {
                                                ui.add_sized([48.0, 28.0], egui::Label::new(RichText::new("Admin").size(12.0).color(WARNING)))
                                                    .on_hover_text(tr(lang, "Runs as Administrator"));
                                            }
                                            let width = ui.available_width().max(40.0);
                                            ui.allocate_ui_with_layout(Vec2::new(width, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                                ui.set_min_width(width);
                                                ui.set_max_width(width);
                                                bounded_title(ui, &shown_title, 14.0, INK, false).on_hover_text(&shown_title);
                                            });
                                        });
                                    }
                                },
                            );
                            ui.add_space(5.0);
                            egui::Grid::new(("member_opts", group, index))
                                .num_columns(4)
                                .spacing([10.0, 4.0])
                                .show(ui, |ui| {
                                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                        tr_label(ui, lang, "Match by", 12.5, MUTED, false);
                                    });
                                    tr_combo(ui, ("member_match", index), Some(192.0), tr(lang, member.match_mode.label()), |ui| {
                                        for mode in MemberMatch::ALL {
                                            if tr_selectable(ui, member.match_mode == mode, tr(lang, mode.label())).clicked() {
                                                update_action = Some((index, member.name.clone(), mode, member.label_mode));
                                            }
                                        }
                                    });
                                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                        tr_label(ui, lang, "Tab name", 12.5, MUTED, false);
                                    });
                                    tr_combo(ui, ("member_label", index), Some(205.0), tr(lang, member.label_mode.label()), |ui| {
                                        for mode in MemberLabel::ALL {
                                            if tr_selectable(ui, member.label_mode == mode, tr(lang, mode.label())).clicked() {
                                                update_action = Some((index, member.name.clone(), member.match_mode, mode));
                                            }
                                        }
                                    });
                                    ui.end_row();
                                });
                        });
                    ui.add_space(6.0);
                });
            }
            if let Some((index, delta)) = reorder_action {
                self.member_draft = None;
                manager.move_saved_member(group, index, delta);
            } else if let Some(index) = remove_action {
                self.member_draft = None;
                manager.remove_saved_member(group, index);
            } else if let Some((index, custom_name, match_mode, label_mode)) = update_action {
                manager.update_saved_member(group, index, custom_name, match_mode, label_mode);
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                tr_label(ui, lang, "Add open windows", 14.0, INK, true);
                if self.executable_path.is_none() && tr_button(ui, lang, "Add by executable path").clicked() {
                    self.executable_path = Some(String::new());
                    self.path_profile = None;
                    self.path_name.clear();
                    self.path_match = MemberMatch::Smart;
                    self.path_label = MemberLabel::Smart;
                    let mut profiles: BTreeMap<_, _> = win::default_chrome_profiles().into_iter()
                        .map(|profile| (profile.key(), profile)).collect();
                    for window in manager.pickable_windows() {
                        for profile in window.profile_choices.into_iter().chain(window.profile) {
                            profiles.insert(profile.key(), profile);
                        }
                    }
                    self.path_profiles = profiles.into_values().collect();
                }
            });
            if let Some(path) = &mut self.executable_path {
                ui.horizontal_wrapped(|ui| {
                    let width = (ui.available_width() - 88.0).max(120.0);
                    ui.add(egui::TextEdit::singleline(path).desired_width(width).hint_text(r"C:\Apps\Example.exe"));
                    if tr_button(ui, lang, "Browse…").clicked() {
                        match win::choose_file(win::FileDialog::Executable) {
                            Ok(Some(file)) => *path = file.to_string_lossy().into_owned(),
                            Ok(None) => {}
                            Err(error) => manager.status = error,
                        }
                    }
                });
                let exe = Path::new(path.trim().trim_matches('"'));
                let chrome = exe.file_name().is_some_and(|name| name.eq_ignore_ascii_case("chrome.exe"));
                if chrome {
                    let profile_label = self.path_profile.as_ref().map_or_else(
                        || tr(lang, "Choose Chrome profile").to_owned(),
                        |p| p.label.clone(),
                    );
                    tr_combo(ui, "executable-profile", Some(220.0), &profile_label, |ui| {
                            for profile in &self.path_profiles {
                                let selected = self.path_profile.as_ref().is_some_and(|p| p.key() == profile.key());
                                if selectable_title(ui, selected, &profile.label).on_hover_text(&profile.data).clicked() {
                                    self.path_profile = Some(profile.clone());
                                }
                            }
                        });
                    if self.path_profiles.is_empty() { tr_label(ui, lang, "Open the Chrome profile, then use Add open windows.", 13.0, MUTED, false); }
                }
                ui.horizontal_wrapped(|ui| {
                    tr_label(ui, lang, "Custom tab name", 13.0, MUTED, false);
                    ui.add(egui::TextEdit::singleline(&mut self.path_name).desired_width(180.0).hint_text("e.g. ChatGPT jjj"));
                    tr_label(ui, lang, "Match by", 13.0, MUTED, false);
                    tr_combo(ui, "path_match", Some(180.0), tr(lang, self.path_match.label()), |ui| {
                        for mode in MemberMatch::ALL {
                            if tr_selectable(ui, self.path_match == mode, tr(lang, mode.label())).clicked() {
                                self.path_match = mode;
                            }
                        }
                    });
                    tr_label(ui, lang, "Tab name", 13.0, MUTED, false);
                    tr_combo(ui, "path_label", Some(195.0), tr(lang, self.path_label.label()), |ui| {
                        for mode in MemberLabel::ALL {
                            if tr_selectable(ui, self.path_label == mode, tr(lang, mode.label())).clicked() {
                                self.path_label = mode;
                            }
                        }
                    });
                });
                let mut finished = false;
                ui.horizontal(|ui| {
                    if ui.add_enabled_ui(!path.trim().is_empty() && (!chrome || self.path_profile.is_some()),
                        |ui| tr_button(ui, lang, "Save executable")).inner.clicked() {
                        let profile = self.path_profile.as_ref().filter(|_| chrome);
                        let custom_name = (!self.path_name.trim().is_empty()).then(|| self.path_name.clone());
                        finished = manager.add_executable_member_with(group, exe, profile, custom_name, self.path_match, self.path_label);
                    }
                    if tr_button(ui, lang, "Cancel").clicked() {
                        finished = true;
                        manager.status.clear();
                    }
                });
                if finished {
                    self.executable_path = None;
                    self.path_name.clear();
                }
            }
            let options: Vec<_> = manager.windows().into_iter().filter(|window| {
                !members.iter().any(|member| member.is_window(window))
            }).collect();
            if options.is_empty() { tr_label(ui, lang, "No other open windows are available.", 13.0, MUTED, false); }
            for window in options {
                let source = manager.member_source(window.id, group);
                let description = source.as_ref().map_or_else(|| window.app().to_owned(), |(_, name)| tr_from_group(lang, name));
                let button = if source.is_some() { "Move here" } else { "Add" };
                ui.push_id(window.id, |ui| member_row(ui, lang, &manager.title(window.id), &description, button,
                    window.key().is_some(), || manager.add_saved_member(group, &window, source.as_ref().map(|source| source.0))));
            }
        });
    }
    pub(super) fn exceptions(&mut self, ui: &mut egui::Ui, manager: &mut Manager) {
        let lang = manager.settings.language;
        let windows = manager.pickable_windows();
        let mut changed = false;
        panel(ui, |ui| {
            tr_wrapped(ui, lang, "Matching windows are eligible for tabs, even when an exclusion also matches. Hover settings in Behavior can still hide tabs until the pointer approaches the bar. Saved groups controls membership.", 13.0, MUTED);
            changed |= rules(ui, lang, "Always allow tabs", &mut manager.settings.allow, &windows, &mut self.status);
        });
        ui.add_space(16.0);
        panel(ui, |ui| {
            tr_wrapped(ui, lang, "Matching windows are excluded unless an enabled allow rule also matches.", 13.0, MUTED);
            changed |= rules(ui, lang, "Exclude from tabs", &mut manager.settings.deny, &windows, &mut self.status);
        });
        if changed { manager.apply_settings(); }
    }
    pub(super) fn appearance(&mut self, ui: &mut egui::Ui, manager: &mut Manager) {
        let lang = manager.settings.language;
        let appearance = &mut manager.settings.appearance;
        let mut changed = false;
        panel(ui, |ui| {
            tr_heading(ui, lang, "Tab appearance", 18.0);
            ui.horizontal_wrapped(|ui| {
                tr_hover(tr_label(ui, lang, "Tab colors", 14.0, INK, false), lang, "Choose where the tab tint comes from.");
                let combo_resp = tr_combo(ui, "tab_colors", Some(180.0), tr(lang, appearance.colors.label()), |ui| {
                    for (item, description) in [
                        (Colors::Neutral, "Use the same neutral tint for every application."),
                        (Colors::Custom, "Use the two colors you choose here."),
                        (Colors::System, "Use your Windows accent color."),
                        (Colors::PerApp, "Give each application its own tint."),
                    ] {
                        if tr_hover(tr_selectable(ui, appearance.colors == item, tr(lang, item.label())), lang, description).clicked() {
                            appearance.colors = item;
                            changed = true;
                        }
                    }
                });
                tr_hover(combo_resp, lang, "Choose where the tab tint comes from.");
                if appearance.colors == Colors::Custom {
                    tr_hover(tr_label(ui, lang, "Active", 13.5, INK, false), lang, "Tint for the selected tab.");
                    changed |= tr_hover(ui.color_edit_button_srgb(&mut appearance.custom), lang, "Tint for the selected tab.").changed();
                    tr_hover(tr_label(ui, lang, "Inactive", 13.5, INK, false), lang, "Tint for the other tabs.");
                    changed |= tr_hover(ui.color_edit_button_srgb(&mut appearance.custom_inactive), lang, "Tint for the other tabs.").changed();
                }
            });
            changed |= tr_hover(tr_checkbox(ui, lang, &mut appearance.icons, "Show application icons"), lang, "Show an app icon beside each tab title.").changed();
            changed |= slider_row(ui, lang, "Maximum tab width", "Limit how wide a tab can grow for a long title.", |ui| {
                ui.add(egui::Slider::new(&mut appearance.max_width, 60..=420).suffix(" px"))
            });
            changed |= slider_row(ui, lang, "Maximum title length", "Truncate displayed tab titles after this many characters (0 keeps full title).", |ui| {
                ui.add(egui::Slider::new(&mut appearance.max_title_chars, 0..=48)
                    .custom_formatter(|value, _| {
                        let count = value.round() as u16;
                        if count == 0 { "0 (∞)".into() } else { count.to_string() }
                    }))
            });
            changed |= opacity(ui, lang, &mut appearance.active, "Active", "Set the selected tab’s opacity while its window has focus.");
            changed |= opacity(ui, lang, &mut appearance.inactive, "Inactive", "Set opacity for tabs when the pointer is away and they are inactive.");
            changed |= opacity(ui, lang, &mut appearance.hover, "Pointer over tabs", "Set opacity while the pointer is over the tab bar.");
            changed |= opacity(ui, lang, &mut appearance.drag_tab, "Tabs during drag", "Set tab bar opacity while a tab is being dragged.");
            changed |= opacity(ui, lang, &mut appearance.drag_opacity, "Drag preview", "Set the opacity of the window preview during a tab drag.");
            changed |= slider_row(ui, lang, "Drag preview width", "Set the size of the window preview that follows the pointer during a tab drag.", |ui| {
                ui.add(egui::Slider::new(&mut appearance.drag_size, 128..=640).suffix(" px"))
            });
        });
        ui.add_space(16.0);
        panel(ui, |ui| {
            tr_heading(ui, lang, "Tab buttons", 18.0);
            changed |= tr_hover(tr_checkbox(ui, lang, &mut appearance.new_button, "Show new tab button"), lang, "Show a plus button that opens another window of the selected app.").changed();
            changed |= tr_hover(tr_checkbox(ui, lang, &mut appearance.hide_mixed_add, "Hide new tab button for mixed applications"), lang, "Hide Plus when a group contains different applications.").changed();
            changed |= tr_hover(tr_checkbox(ui, lang, &mut appearance.hide_single_add, "Hide new tab button for a single tab"), lang, "Hide Plus on a single tab when single-window tabs are enabled.").changed();
            changed |= tr_hover(tr_checkbox(ui, lang, &mut appearance.close_button, "Show close tab button"), lang, "Show a button that closes the selected window.").changed();
        });
        if changed { manager.apply_settings(); }
    }
    pub(super) fn behavior(&mut self, ui: &mut egui::Ui, manager: &mut Manager) {
        let lang = manager.settings.language;
        let mut changed = false;
        if let Some(mode) = mode_card(ui, lang, manager.settings.mode) { manager.settings.mode = mode; changed = true; }
        ui.add_space(16.0);
        panel(ui, |ui| {
            tr_heading(ui, lang, "Tab bar alignment", 18.0);
            ui.horizontal_wrapped(|ui| {
                for alignment in TabAlignment::ALL {
                    if tr_selectable(ui, manager.settings.alignment == alignment, tr(lang, alignment.label())).clicked() {
                        manager.settings.alignment = alignment;
                        changed = true;
                    }
                }
            });
        });
        ui.add_space(16.0);
        let behavior = &mut manager.settings.behavior;
        panel(ui, |ui| {
            tr_heading(ui, lang, "Visibility and mouse", 18.0);
            changed |= tr_hover(tr_checkbox(ui, lang, &mut behavior.show_single_windows, "Show tabs on single windows"),
                lang, "Show a tab bar for one window in any mode. Turn this off to remove the bar and its reserved space. Use Ctrl+Win+G to group two windows.").changed();
            let hide_single = ui.add_enabled_ui(behavior.show_single_windows, |ui| tr_checkbox(ui, lang, &mut behavior.hide_single, "Hide a single tab until hover")).inner;
            changed |= tr_disabled_hover(
                tr_hover(hide_single, lang, "In Adaptive mode, reveal a single tab when you point at it. Requires Show tabs on single windows."),
                lang,
                "Turn on Show tabs on single windows to use this Adaptive preference.",
            ).changed();
            for (setting, label, description) in [
                (&mut behavior.hide_edge, "Hide tabs at the upper display edge until hover", "In Adaptive mode, peek at the top edge and cascade down on hover."),
                (&mut behavior.adjacent, "Keep tabs visible beside adjacent windows", "Keep the bar visible in Adaptive mode when another window is immediately above it."),
                (&mut behavior.tooltips, "Show full captions on hover", "Show the unabridged title when you hover over a shortened tab label."),
                (&mut behavior.preview, "Show live window previews on hover", "Show a live thumbnail when you hover over a tab."),
                (&mut behavior.reorder, "Reorder tabs by dragging", "Drag a tab left or right to change its position in the group."),
                (&mut behavior.double_rename, "Double-click to rename", "Double-click the tab title to give the window a custom name."),
                (&mut behavior.middle_close, "Middle-click to close", "Press the middle mouse button on a tab to close its window."),
                (&mut behavior.file_activate, "Switch tabs when a file is dragged over them", "Hover over another tab during a file drag to switch to that window."),
            ] {
                changed |= tr_hover(tr_checkbox(ui, lang, setting, label), lang, description).changed();
            }
        });
        if changed { manager.apply_settings(); }
    }
    pub(super) fn shortcuts(&mut self, ui: &mut egui::Ui, manager: &mut Manager) {
        let lang = manager.settings.language;
        panel(ui, |ui| {
            let mut enabled = manager.settings.hotkeys;
            if tr_checkbox(ui, lang, &mut enabled, "Enable global shortcuts").changed() { manager.set_hotkeys(enabled); }
            tr_wrapped(ui, lang, "Use modifiers and a key, for example Ctrl+Win+PgDown.", 13.0, MUTED);
            ui.add_space(10.0);
            if ui.available_width() >= 650.0 {
                const KEY_WIDTH: f32 = 225.0;
                let action_width = ui.available_width() - KEY_WIDTH - 210.0;
                egui::Grid::new("shortcut_grid").num_columns(3).striped(true).spacing([12.0, 7.0]).show(ui, |ui| {
                    for (label, width) in [("Action", action_width), ("Shortcut", KEY_WIDTH), ("Controls", 0.0)] {
                        ui.vertical(|ui| { ui.set_min_width(width); tr_label(ui, lang, label, 13.5, INK, true); });
                    }
                    ui.end_row();
                    for (index, (_, title, default)) in SHORTCUTS.iter().enumerate() {
                        ui.vertical(|ui| { ui.set_width(action_width); tr_label(ui, lang, title, 13.5, INK, false); });
                        ui.vertical(|ui| { ui.set_width(KEY_WIDTH); self.shortcut_value(ui, manager, index); });
                        self.shortcut_controls(ui, manager, index, default);
                        ui.end_row();
                    }
                });
            } else {
                for (index, (_, title, default)) in SHORTCUTS.iter().enumerate() {
                    ui.separator();
                    tr_label(ui, lang, title, 13.5, INK, true);
                    self.shortcut_value(ui, manager, index);
                    self.shortcut_controls(ui, manager, index, default);
                }
            }
        });
    }

    fn shortcut_value(&mut self, ui: &mut egui::Ui, manager: &mut Manager, index: usize) {
        let lang = manager.settings.language;
        let mut submit = false;
        let mut cancel = false;
        let configured = &manager.settings.shortcuts[index];
        let issue = if let Some(draft) = self.shortcut_draft.as_mut().filter(|draft| draft.index == index) {
            let response = ui.add(egui::TextEdit::singleline(&mut draft.value)
                .id_salt(("shortcut_value", index)).font(egui::TextStyle::Monospace)
                .desired_width(ui.available_width()).hint_text("Unassigned"));
            if draft.focus { response.request_focus(); draft.focus = false; }
            let issue = draft_shortcut_issue(&draft.value, &manager.settings.shortcuts, index);
            submit = issue.is_none() && response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            cancel = ui.input(|input| input.key_pressed(egui::Key::Escape));
            issue
        } else {
            if configured.is_empty() {
                tr_label(ui, lang, "Unassigned", 13.5, MUTED, false);
            } else {
                ui.label(RichText::new(configured).monospace().color(INK).size(14.0));
            }
            let issue = manager.shortcut_issue(index);
            if SHORTCUTS[index].0 == Action::CloseApplication && issue.is_none() && !configured.is_empty() {
                let state_key = if manager.settings.hotkeys { "Registered in Windows" } else { "Global shortcuts are off" };
                tr_label(ui, lang, state_key, 12.0, MUTED, false);
            }
            issue
        };
        if let Some(issue) = issue {
            let message = match issue {
                win::ShortcutIssue::Invalid => tr(lang, "Enter modifiers and one supported key, such as Ctrl+Win+PgDown.").into(),
                win::ShortcutIssue::Duplicate(owner) => tr_duplicate_shortcut(lang, SHORTCUTS[owner].1),
                win::ShortcutIssue::Windows(1409) => tr(lang, "Windows reports this combination is already registered (1409).").into(),
                win::ShortcutIssue::Windows(code) => tr_win_error_shortcut(lang, code),
            };
            tr_label_text(ui, &message, 12.0, WARNING, false);
        }
        if submit {
            if let Some(draft) = self.shortcut_draft.take() { manager.set_shortcut(index, &draft.value); }
        } else if cancel { self.shortcut_draft = None; }
    }

    fn shortcut_controls(&mut self, ui: &mut egui::Ui, manager: &mut Manager, index: usize, default: &str) {
        let lang = manager.settings.language;
        ui.push_id(index, |ui| ui.horizontal_wrapped(|ui| {
            if let Some(draft) = self.shortcut_draft.as_ref().filter(|draft| draft.index == index) {
                let valid = draft_shortcut_issue(&draft.value, &manager.settings.shortcuts, index).is_none();
                if ui.add_enabled_ui(valid, |ui| tr_button(ui, lang, "Save")).inner.clicked() {
                    manager.set_shortcut(index, &draft.value);
                    self.shortcut_draft = None;
                }
                if tr_button(ui, lang, "Cancel").clicked() { self.shortcut_draft = None; }
            } else {
                if tr_button(ui, lang, "Edit").clicked() {
                    self.shortcut_draft = Some(ShortcutDraft { index, value: manager.settings.shortcuts[index].clone(), focus: true });
                }
                if ui.add_enabled_ui(!manager.settings.shortcuts[index].is_empty(), |ui| tr_button(ui, lang, "Clear")).inner.clicked() {
                    manager.set_shortcut(index, "");
                }
                if tr_hover(tr_button(ui, lang, "Reset"), lang, "Restore the default shortcut").clicked() {
                    manager.set_shortcut(index, default);
                }
            }
        }));
    }

    pub(super) fn general(&mut self, ui: &mut egui::Ui, manager: &mut Manager) {
        let lang = manager.settings.language;
        panel(ui, |ui| {
            tr_heading(ui, lang, "Language", 18.0);
            ui.horizontal_wrapped(|ui| {
                tr_label(ui, lang, "Interface language", 14.0, INK, false);
                let mut selected = manager.settings.language;
                tr_combo(ui, "ui_language", Some(190.0), selected.label(), |ui| {
                    for item in Language::ALL {
                        if selectable_title(ui, selected == item, item.label()).clicked() {
                            selected = item;
                        }
                    }
                });
                if selected != manager.settings.language {
                    manager.settings.language = selected;
                    self.language = selected;
                    manager.apply_settings();
                }
            });
            tr_wrapped(ui, lang, "Choose the language for settings and tab bar menus.", 13.0, MUTED);
        });
        ui.add_space(16.0);
        panel(ui, |ui| {
            tr_heading(ui, lang, "Startup and tray", 18.0);
            let mut startup = manager.settings.startup;
            if tr_checkbox(ui, lang, &mut startup, "Start with Windows").changed() { manager.startup(startup); }
            if tr_checkbox(ui, lang, &mut manager.settings.tray, "Keep Window Weave in the system tray").changed() { manager.apply_settings(); }
            if self.start_menu_entry {
                tr_wrapped(ui, lang, "With the clock icon off, open Start and choose Window Weave to reopen settings.", 13.0, MUTED);
            }
            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                if tr_button(ui, lang, "Reset all settings").clicked() {
                    let defaults = Settings::default();
                    if manager.settings.startup != defaults.startup { manager.startup(defaults.startup); }
                    manager.settings.mode = defaults.mode;
                    manager.settings.alignment = defaults.alignment;
                    manager.settings.behavior = defaults.behavior;
                    manager.settings.appearance = defaults.appearance;
                    manager.settings.tray = defaults.tray;
                    manager.settings.hotkeys = defaults.hotkeys;
                    manager.settings.shortcuts = defaults.shortcuts;
                    self.shortcut_draft = None;
                    manager.settings.auto_update = defaults.auto_update;
                    manager.apply_settings();
                }
                if tr_button(ui, lang, "Exit Window Weave").clicked() { manager.request_quit = true; }
                if win::is_elevated() {
                    tr_label(ui, lang, "Running as Administrator", 13.0, MINT, false);
                } else if tr_hover(tr_button(ui, lang, "Restart as Administrator"), lang,
                    "Required to group and resize apps that run as Administrator (e.g. v2rayN, Proxifier, Termifai).").clicked() {
                    match win::restart_as_admin() {
                        Ok(()) => manager.request_quit = true,
                        Err(error) => self.status = error,
                    }
                }
            });
        });
        ui.add_space(16.0);
        panel(ui, |ui| {
            tr_heading(ui, lang, "Updates", 18.0);
            if tr_checkbox(ui, lang, &mut manager.settings.auto_update, "Check for updates automatically").changed() { manager.apply_settings(); }
            ui.horizontal_wrapped(|ui| {
                let input = self.feed_input.get_or_insert_with(|| manager.settings.update_feed.clone());
                let width = ui.available_width().min(420.0);
                let response = ui.add(egui::TextEdit::singleline(input)
                    .desired_width(width).hint_text("Release feed URL or JSON file"));
                if response.lost_focus() { manager.set_update_feed(input); }
                if ui.add_enabled_ui(!manager.checking_update() && !input.trim().is_empty(), |ui| tr_button(ui, lang, "Check now")).inner.clicked() {
                    manager.set_update_feed(input);
                    manager.check_update();
                }
            });
            if manager.settings.update_feed.trim().is_empty() {
                tr_label(ui, lang, "Not configured", 13.0, MUTED, false);
            } else if manager.checking_update() {
                tr_label(ui, lang, "Checking for updates…", 13.0, MUTED, false);
            } else if let Some(error) = &manager.update_error {
                tr_wrapped_text(ui, &tr_update_failed(lang, error), 13.0, WARNING);
            } else if let Some(release) = &manager.release {
                if update::available(release) {
                    let msg = tr_version_available(lang, &release.version);
                    if win::has_rtl_text(&msg) {
                        ui.horizontal(|ui| {
                            tr_label_text(ui, &msg, 13.5, MINT, false);
                            ui.hyperlink_to("↗", &release.url);
                        });
                    } else {
                        ui.hyperlink_to(msg, &release.url);
                    }
                } else { tr_label(ui, lang, "You have the latest version from this feed.", 13.0, INK, false); }
            } else if manager.settings.update_checked != 0 {
                tr_label(ui, lang, "Previously checked. Select Check now for the latest result.", 13.0, MUTED, false);
            } else {
                tr_label(ui, lang, "Ready to check for updates.", 13.0, MUTED, false);
            }
        });
        ui.add_space(16.0);
        panel(ui, |ui| {
            tr_heading(ui, lang, "Diagnostics", 18.0);
            tr_label_text(ui, &tr_app_build(lang, crate::diagnostics::VERSION, crate::diagnostics::BUILD), 13.5, INK, false);
            if let Ok(executable) = std::env::current_exe() {
                ui.add(egui::Label::new(executable.display().to_string()).wrap());
            }
            tr_wrapped(ui, lang, "Local logs include window identifiers and layout coordinates.", 13.0, MUTED);
            if tr_button(ui, lang, "Open log folder").clicked() {
                let folder = manager.log_folder();
                self.status = match std::fs::create_dir_all(&folder)
                    .and_then(|()| std::process::Command::new("explorer.exe").arg(folder).spawn()) {
                    Ok(_) => String::new(),
                    Err(_) => tr(lang, "The log folder could not be opened.").into(),
                };
            }
        });
        ui.add_space(16.0);
        panel(ui, |ui| {
            tr_heading(ui, lang, "Backup and reset", 18.0);
            tr_wrapped(ui, lang, "Save a JSON backup of your preferences, shortcuts, groups, and tab names.", 13.0, MUTED);
            ui.horizontal_wrapped(|ui| {
                if tr_button(ui, lang, "Export settings").clicked() {
                    match win::choose_file(win::FileDialog::ExportSettings) {
                        Ok(Some(path)) => self.backup_status = Some(manager.export_settings(&path)
                            .map(|saved| tr_exported_to(lang, &saved))),
                        Ok(None) => {}
                        Err(error) => self.backup_status = Some(Err(error)),
                    }
                }
                if tr_button(ui, lang, "Import settings").clicked() {
                    match win::choose_file(win::FileDialog::ImportSettings) {
                        Ok(Some(path)) => match backup::import(&path) {
                            Ok(settings) => { self.pending_import = Some(PendingImport { path, settings }); self.backup_status = None; }
                            Err(error) => self.backup_status = Some(Err(error)),
                        }
                        Ok(None) => {}
                        Err(error) => self.backup_status = Some(Err(error)),
                    }
                }
            });
            if let Some(status) = &self.backup_status {
                let (message, color) = match status { Ok(message) => (message, MINT), Err(error) => (error, WARNING) };
                title_label(ui, message, 14.0, color, false);
            }
        });
        ui.add_space(12.0);
        ui.label(RichText::new(concat!("v", env!("CARGO_PKG_VERSION"), "  |  Released: ",
            env!("WINDOW_WEAVE_RELEASE_DATE"), "  |  Allahoma Ajjel Levaliyek Alfaraj"))
            .size(15.0)
            .color(Color32::from_rgb(185, 210, 214)));
    }

}

enum PriorityOp {
    Sync(GroupId),
    AddWindow(GroupId, Window),
    Move(GroupId, usize, isize),
    Rename(GroupId, usize, String),
    Remove(GroupId, usize),
}
