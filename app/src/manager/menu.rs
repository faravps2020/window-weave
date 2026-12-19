use super::*;

impl Manager {
    pub(super) fn menu(&mut self, id: WindowId) {
        use win::MenuItem::{Action as Item, Separator, Submenu};
        let lang = self.settings.language;
        let t = |key: &'static str| tr(lang, key);
        let is_chrome = self.window(id).is_some_and(Window::chrome);
        let group_info = self.entries.get(&id).and_then(|entry| self.groups.get(&entry.group));
        let saved_id = group_info.and_then(|group| group.saved);
        let saved_group = saved_id.and_then(|sid| self.settings.groups.iter().find(|group| group.id == sid));
        let group_mode_override = saved_group.and_then(|group| group.tab_bar_mode);
        let effective_mode = group_mode_override.unwrap_or(self.settings.mode);
        let sort_state = group_info.map(|group| (group.sort, group.descending)).unwrap_or((Sort::Manual, false));

        let behavior = self.settings.behavior;
        let appearance = &self.settings.appearance;
        let alignment = self.settings.alignment;
        let mut mode_items = Vec::new();
        if saved_id.is_some() {
            mode_items.push(Item { id: 41, label: t("Use global setting"), checked: group_mode_override.is_none(), enabled: true });
            mode_items.push(Separator);
        }
        mode_items.extend([
            Item { id: 42, label: t("Adaptive"), checked: effective_mode == Mode::Adaptive, enabled: true },
            Item { id: 43, label: t("Always visible"), checked: effective_mode == Mode::Overlay, enabled: true },
            Item { id: 44, label: t("Open row"), checked: effective_mode == Mode::Reserved, enabled: true },
        ]);
        let global_adaptive = format!("{} — {}", t("Use global setting"), t("Adaptive"));
        let global_overlay = format!("{} — {}", t("Use global setting"), t("Always visible"));
        let global_reserved = format!("{} — {}", t("Use global setting"), t("Open row"));
        if saved_id.is_some() {
            mode_items.push(Separator);
            mode_items.push(Item { id: 45, label: &global_adaptive, checked: self.settings.mode == Mode::Adaptive, enabled: true });
            mode_items.push(Item { id: 46, label: &global_overlay, checked: self.settings.mode == Mode::Overlay, enabled: true });
            mode_items.push(Item { id: 47, label: &global_reserved, checked: self.settings.mode == Mode::Reserved, enabled: true });
        }

        let items = vec![
            Item { id: 1, label: t("New tab"), checked: false, enabled: true },
            Item { id: 2, label: t("Rename tab"), checked: false, enabled: true },
            Item { id: 3, label: t("Select Chrome profile"), checked: false, enabled: is_chrome },
            Separator,
            Item { id: 40, label: t("Keep tabs visible beside adjacent windows"), checked: behavior.adjacent, enabled: true },
            Submenu { label: t("Full Screen Mode"), items: mode_items },
            Submenu {
                label: t("Tab bar alignment"),
                items: vec![
                    Item { id: 95, label: t("Left"), checked: alignment == TabAlignment::Left, enabled: true },
                    Item { id: 96, label: t("Center"), checked: alignment == TabAlignment::Center, enabled: true },
                    Item { id: 97, label: t("Right"), checked: alignment == TabAlignment::Right, enabled: true },
                ],
            },
            Submenu {
                label: t("Behavior"),
                items: vec![
                    Item { id: 50, label: t("Show tabs on single windows"), checked: behavior.show_single_windows, enabled: true },
                    Item { id: 51, label: t("Hide a single tab until hover"), checked: behavior.hide_single, enabled: behavior.show_single_windows },
                    Item { id: 52, label: t("Hide tabs at upper display edge until hover"), checked: behavior.hide_edge, enabled: true },
                    Item { id: 40, label: t("Keep tabs visible beside adjacent windows"), checked: behavior.adjacent, enabled: true },
                    Separator,
                    Item { id: 53, label: t("Show live window previews on hover"), checked: behavior.preview, enabled: true },
                    Item { id: 54, label: t("Show full captions on hover"), checked: behavior.tooltips, enabled: true },
                    Separator,
                    Item { id: 55, label: t("Reorder tabs by dragging"), checked: behavior.reorder, enabled: true },
                    Item { id: 56, label: t("Double-click to rename"), checked: behavior.double_rename, enabled: true },
                    Item { id: 57, label: t("Middle-click to close"), checked: behavior.middle_close, enabled: true },
                    Item { id: 58, label: t("Switch tabs on file drag"), checked: behavior.file_activate, enabled: true },
                ],
            },
            Submenu {
                label: t("Tab appearance"),
                items: vec![
                    Item { id: 60, label: t("Show application icons"), checked: appearance.icons, enabled: true },
                    Submenu {
                        label: t("Tab colors"),
                        items: vec![
                            Item { id: 61, label: t("Neutral"), checked: appearance.colors == Colors::Neutral, enabled: true },
                            Item { id: 62, label: t("Custom"), checked: appearance.colors == Colors::Custom, enabled: true },
                            Item { id: 63, label: t("Windows accent"), checked: appearance.colors == Colors::System, enabled: true },
                            Item { id: 64, label: t("Each application"), checked: appearance.colors == Colors::PerApp, enabled: true },
                        ],
                    },
                    Submenu {
                        label: t("Active tab opacity"),
                        items: vec![
                            Item { id: 70, label: "100%", checked: appearance.active >= 253, enabled: true },
                            Item { id: 71, label: "95%", checked: (238..253).contains(&appearance.active), enabled: true },
                            Item { id: 72, label: "85%", checked: (204..238).contains(&appearance.active), enabled: true },
                            Item { id: 73, label: "75%", checked: appearance.active < 204, enabled: true },
                        ],
                    },
                    Submenu {
                        label: t("Inactive tab opacity"),
                        items: vec![
                            Item { id: 74, label: "100%", checked: appearance.inactive >= 253, enabled: true },
                            Item { id: 75, label: "85%", checked: (204..253).contains(&appearance.inactive), enabled: true },
                            Item { id: 76, label: "70%", checked: (153..204).contains(&appearance.inactive), enabled: true },
                            Item { id: 77, label: "50%", checked: (90..153).contains(&appearance.inactive), enabled: true },
                            Item { id: 78, label: "25%", checked: appearance.inactive < 90, enabled: true },
                        ],
                    },
                    Submenu {
                        label: t("Hover opacity"),
                        items: vec![
                            Item { id: 79, label: "100%", checked: appearance.hover >= 253, enabled: true },
                            Item { id: 80, label: "85%", checked: (204..253).contains(&appearance.hover), enabled: true },
                            Item { id: 81, label: "70%", checked: appearance.hover < 204, enabled: true },
                        ],
                    },
                    Submenu {
                        label: t("Max tab width"),
                        items: vec![
                            Item { id: 86, label: "110 px", checked: appearance.max_width <= 130, enabled: true },
                            Item { id: 82, label: "150 px", checked: (131..=170).contains(&appearance.max_width), enabled: true },
                            Item { id: 83, label: "200 px", checked: (171..=230).contains(&appearance.max_width), enabled: true },
                            Item { id: 84, label: "260 px", checked: (231..=300).contains(&appearance.max_width), enabled: true },
                            Item { id: 85, label: "350 px", checked: appearance.max_width > 300, enabled: true },
                        ],
                    },
                    Submenu {
                        label: t("Max title length"),
                        items: vec![
                            Item { id: 100, label: t("Unlimited"), checked: appearance.max_title_chars == 0, enabled: true },
                            Item { id: 101, label: "12", checked: (1..=15).contains(&appearance.max_title_chars), enabled: true },
                            Item { id: 102, label: "18", checked: (16..=22).contains(&appearance.max_title_chars), enabled: true },
                            Item { id: 103, label: "26", checked: (23..=30).contains(&appearance.max_title_chars), enabled: true },
                            Item { id: 104, label: "36", checked: appearance.max_title_chars > 30, enabled: true },
                        ],
                    },
                ],
            },
            Submenu {
                label: t("Tab buttons"),
                items: vec![
                    Item { id: 90, label: t("Show new tab button (+)"), checked: appearance.new_button, enabled: true },
                    Item { id: 91, label: t("Hide + for mixed applications"), checked: appearance.hide_mixed_add, enabled: true },
                    Item { id: 92, label: t("Hide + for a single tab"), checked: appearance.hide_single_add, enabled: true },
                    Item { id: 93, label: t("Show close tab button (×)"), checked: appearance.close_button, enabled: true },
                ],
            },
            Separator,
            Item { id: 4, label: t("Close tab"), checked: false, enabled: true },
            Submenu {
                label: t("Close more"),
                items: vec![
                    Item { id: 5, label: t("Close other tabs"), checked: false, enabled: true },
                    Item { id: 6, label: t("Close this app’s tabs"), checked: false, enabled: true },
                    Item { id: 7, label: t("Close group"), checked: false, enabled: true },
                ],
            },
            Submenu {
                label: t("Group actions"),
                items: vec![
                    Item { id: 8, label: t("Detach tab"), checked: false, enabled: true },
                    Item { id: 9, label: t("Detach all tabs"), checked: false, enabled: true },
                    Item { id: 10, label: t("Extract this application"), checked: false, enabled: true },
                    Item { id: 11, label: t("Split by application"), checked: false, enabled: true },
                    Separator,
                    Item { id: 12, label: t("Add ungrouped windows of this app"), checked: false, enabled: true },
                    Item { id: 13, label: t("Add all windows of this app"), checked: false, enabled: true },
                    Item { id: 28, label: t("Group with another window"), checked: false, enabled: true },
                    Separator,
                    Item { id: 14, label: t("Save this group"), checked: false, enabled: true },
                    Item { id: 15, label: t("Auto-group this application"), checked: false, enabled: true },
                    Item { id: 16, label: t("Edit saved group"), checked: false, enabled: saved_id.is_some() },
                    Item { id: 17, label: t("Restore position"), checked: false, enabled: saved_id.is_some() },
                ],
            },
            Submenu {
                label: t("Sort tabs"),
                items: vec![
                    Item { id: 18, label: t("Manual order"), checked: sort_state.0 == Sort::Manual, enabled: true },
                    Item { id: 19, label: t("Sort by opening time"), checked: sort_state.0 == Sort::Created, enabled: true },
                    Item { id: 20, label: t("Sort by group joining"), checked: sort_state.0 == Sort::Joined, enabled: true },
                    Item { id: 21, label: t("Sort by application"), checked: sort_state.0 == Sort::Application, enabled: true },
                    Item { id: 22, label: t("Sort by title"), checked: sort_state.0 == Sort::Title, enabled: true },
                    Item { id: 23, label: t("Sort by inclusion rules"), checked: sort_state.0 == Sort::Inclusion, enabled: true },
                    Separator,
                    Item { id: 24, label: t("Ascending order"), checked: !sort_state.1, enabled: true },
                    Item { id: 25, label: t("Descending order"), checked: sort_state.1, enabled: true },
                ],
            },
            Separator,
            Item { id: 26, label: t("Exclude this application"), checked: false, enabled: true },
            Item { id: 27, label: t("Settings"), checked: false, enabled: true },
        ];
        let command = win::native_menu(&items, win::cursor());
        use Action::*;
        let action = match command {
            1 => New, 2 => Rename, 4 => Close, 5 => CloseOther, 6 => CloseApplication, 7 => CloseAll,
            8 => Detach, 9 => DetachAll, 10 => Extract, 11 => Split, 12 => AddUngrouped, 13 => AddAll, 28 => GroupWith,
            17 => Restore, 18 => SortManual, 19 => SortCreated, 20 => SortJoined, 21 => SortApplication,
            22 => SortTitle, 23 => SortRules, 24 => Ascending, 25 => Descending,
            3 => { if is_chrome { self.profile_picker = Some(id); } return; }
            14 => {
                let ids = self.group_windows(id);
                let app = self.window(id).map(|window| window.app()).unwrap_or("Workspace");
                self.edit_group = self.make_persistent(&ids, format!("{app} workspace"), true);
                return;
            }
            15 => { self.edit_group = self.save_application_group(id); return; }
            16 => {
                self.edit_group = saved_id;
                return;
            }
            26 => {
                if let Some(window) = self.window(id).filter(|window| !window.exe.is_empty()) {
                    self.settings.deny.push(Rule::application(window));
                    self.save();
                }
                return;
            }
            27 => { self.request_settings = true; return; }
            40 => { self.settings.behavior.adjacent = !self.settings.behavior.adjacent; self.apply_settings(); return; }
            41 => {
                if let Some(sid) = saved_id {
                    if let Some(saved) = self.settings.groups.iter_mut().find(|group| group.id == sid) {
                        saved.tab_bar_mode = None;
                    }
                    self.apply_settings();
                }
                return;
            }
            42..=44 => {
                let mode = match command { 42 => Mode::Adaptive, 43 => Mode::Overlay, _ => Mode::Reserved };
                if let Some(sid) = saved_id {
                    if let Some(saved) = self.settings.groups.iter_mut().find(|group| group.id == sid) {
                        saved.tab_bar_mode = Some(mode);
                    }
                } else {
                    self.settings.mode = mode;
                }
                self.apply_settings();
                return;
            }
            45..=47 => {
                self.settings.mode = match command { 45 => Mode::Adaptive, 46 => Mode::Overlay, _ => Mode::Reserved };
                self.apply_settings();
                return;
            }
            50 => { self.settings.behavior.show_single_windows = !self.settings.behavior.show_single_windows; self.apply_settings(); return; }
            51 => { self.settings.behavior.hide_single = !self.settings.behavior.hide_single; self.apply_settings(); return; }
            52 => { self.settings.behavior.hide_edge = !self.settings.behavior.hide_edge; self.apply_settings(); return; }
            53 => { self.settings.behavior.preview = !self.settings.behavior.preview; self.apply_settings(); return; }
            54 => { self.settings.behavior.tooltips = !self.settings.behavior.tooltips; self.apply_settings(); return; }
            55 => { self.settings.behavior.reorder = !self.settings.behavior.reorder; self.apply_settings(); return; }
            56 => { self.settings.behavior.double_rename = !self.settings.behavior.double_rename; self.apply_settings(); return; }
            57 => { self.settings.behavior.middle_close = !self.settings.behavior.middle_close; self.apply_settings(); return; }
            58 => { self.settings.behavior.file_activate = !self.settings.behavior.file_activate; self.apply_settings(); return; }
            60 => { self.settings.appearance.icons = !self.settings.appearance.icons; self.apply_settings(); return; }
            61..=64 => {
                self.settings.appearance.colors = match command { 61 => Colors::Neutral, 62 => Colors::Custom, 63 => Colors::System, _ => Colors::PerApp };
                self.apply_settings();
                return;
            }
            70..=73 => {
                self.settings.appearance.active = match command { 70 => 255, 71 => 242, 72 => 217, _ => 191 };
                self.apply_settings();
                return;
            }
            74..=78 => {
                self.settings.appearance.inactive = match command { 74 => 255, 75 => 217, 76 => 179, 77 => 128, _ => 64 };
                self.apply_settings();
                return;
            }
            79..=81 => {
                self.settings.appearance.hover = match command { 79 => 255, 80 => 217, _ => 179 };
                self.apply_settings();
                return;
            }
            86 => { self.settings.appearance.max_width = 110; self.apply_settings(); return; }
            82..=85 => {
                self.settings.appearance.max_width = match command { 82 => 150, 83 => 200, 84 => 260, _ => 350 };
                self.apply_settings();
                return;
            }
            100..=104 => {
                self.settings.appearance.max_title_chars = match command { 100 => 0, 101 => 12, 102 => 18, 103 => 26, _ => 36 };
                self.apply_settings();
                return;
            }
            90 => { self.settings.appearance.new_button = !self.settings.appearance.new_button; self.apply_settings(); return; }
            91 => { self.settings.appearance.hide_mixed_add = !self.settings.appearance.hide_mixed_add; self.apply_settings(); return; }
            92 => { self.settings.appearance.hide_single_add = !self.settings.appearance.hide_single_add; self.apply_settings(); return; }
            93 => { self.settings.appearance.close_button = !self.settings.appearance.close_button; self.apply_settings(); return; }
            95..=97 => {
                self.settings.alignment = match command { 95 => TabAlignment::Left, 96 => TabAlignment::Center, _ => TabAlignment::Right };
                self.apply_settings();
                return;
            }
            _ => return,
        };
        self.action(id, action);
    }

}
