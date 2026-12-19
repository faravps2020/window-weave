use super::*;

#[derive(Default)]
pub(super) struct SuggestionPage {
    catalog: Discovery,
    pending: Option<Receiver<Discovery>>,
    choices: BTreeMap<Proposal, BTreeSet<SuggestedApp>>,
    initialized: bool,
    error: Option<String>,
}

impl SuggestionPage {
    pub(super) fn refresh(&mut self, manager: &Manager, ctx: &Context) {
        let windows = manager.windows();
        let profiles = manager.settings.chrome_aliases.values().cloned().collect();
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        self.error = None;
        match std::thread::Builder::new().name("installed-app-suggestions".into()).spawn(move || {
            let _ = sender.send(suggestions::discover(&windows, profiles));
            ctx.request_repaint();
        }) {
            Ok(_) => self.pending = Some(receiver),
            Err(error) => self.error = Some(format!("Installed apps could not be checked: {error}")),
        }
    }

    pub(super) fn actions(&mut self, ui: &mut egui::Ui, manager: &mut Manager) -> bool {
        use SuggestedApp::*;
        if let Some(result) = self.pending.as_ref().map(Receiver::try_recv) {
            match result {
                Ok(catalog) => {
                    self.pending = None;
                    self.catalog = catalog;
                    if !self.initialized {
                        let windows = manager.windows();
                        let available = |app| self.catalog.get(&app).is_some_and(|found| {
                            found.detected && manager.suggested_membership(found, &windows).is_none()
                        });
                        let archive = [WinRar, SevenZip].into_iter().find(|app| available(*app));
                        for app in [Explorer, Word, Excel].into_iter().chain(archive).filter(|app| available(*app)) {
                            self.choices.entry(Proposal::Single(app)).or_default().insert(app);
                        }
                        self.initialized = true;
                    }
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.pending = None;
                    let lang = manager.settings.language;
                    self.error = Some(tr(lang, "Installed apps could not be checked. Use Refresh to try again.").into());
                }
            }
        }
        let windows = manager.windows();
        self.choices.retain(|proposal, apps| {
            if proposal.destination().is_some_and(|id| !manager.settings.groups.iter()
                .any(|group| group.id == id && suggestions::is_agent_harness(group))) {
                return false;
            }
            apps.retain(|app| self.catalog.get(app).is_some_and(|found| {
                found.detected && manager.suggested_membership(found, &windows).is_none()
            }));
            !apps.is_empty()
        });
        let lang = manager.settings.language;
        let mut created = false;
        ui.horizontal_wrapped(|ui| {
            let ready = self.pending.is_none();
            if ui.add_enabled_ui(ready && !self.choices.is_empty(), |ui| tr_button(ui, lang, "Create selected groups")).inner.clicked() {
                created = manager.create_suggested_groups(&self.catalog, &self.choices);
                if !created { self.error = Some(manager.status.clone()); }
            }
            if ui.add_enabled_ui(ready, |ui| tr_button(ui, lang, "Refresh")).inner.clicked() {
                self.refresh(manager, ui.ctx());
            }
            if !ready { ui.spinner(); }
            if ready && !self.choices.is_empty() {
                tr_label_text(ui, &tr_selected_count(lang, self.choices.len()), 13.0, MUTED, false);
            }
        });
        if let Some(error) = &self.error { tr_label_text(ui, error, 13.0, WARNING, false); }
        ui.add_space(9.0);
        created
    }

    fn choose(&mut self, proposal: Proposal, app: SuggestedApp, checked: bool) {
        if checked {
            for selection in self.choices.values_mut() { selection.remove(&app); }
            self.choices.entry(proposal).or_default().insert(app);
        } else if let Some(selection) = self.choices.get_mut(&proposal) {
            selection.remove(&app);
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, manager: &Manager) {
        use SuggestedApp::*;
        if self.catalog.is_empty() { return; }
        let lang = manager.settings.language;
        let windows = manager.windows();
        let statuses: BTreeMap<_, _> = self.catalog.iter().map(|(&app, found)| {
            let membership = manager.suggested_membership(found, &windows);
            let (available, status) = if let Some(group) = membership {
                (false, tr_already_grouped(lang, &group))
            } else if !found.detected {
                (false, tr(lang, "Not detected").into())
            } else if windows.iter().any(|window| found.includes(window)) {
                (true, tr(lang, "Open").into())
            } else {
                (true, tr(lang, "Installed · closed").into())
            };
            (app, (available, status))
        }).collect();

        for (label, apps, template) in [
            ("Files and archives", [Explorer, XYplorer, WinRar, SevenZip], None),
            ("Documents and spreadsheets", [Word, Excel, PowerPoint, Acrobat], Some(Proposal::Office)),
            ("Browsers", [Chrome, Edge, Firefox, Brave], None),
        ] {
            panel(ui, |ui| {
                tr_heading(ui, lang, label, 18.0);
                for app in apps { self.member(ui, lang, Proposal::Single(app), app, &statuses); }
                if let Some(template) = template { self.template(ui, lang, template, &statuses); }
            });
            ui.add_space(12.0);
        }
        panel(ui, |ui| self.template(ui, lang, Proposal::Development, &statuses));
        ui.add_space(12.0);
        let harnesses: Vec<_> = manager.settings.groups.iter().filter(|group| suggestions::is_agent_harness(group))
            .map(|group| group.id).collect();
        panel(ui, |ui| {
            self.template(ui, lang, Proposal::Agents, &statuses);
            for id in harnesses { self.template(ui, lang, Proposal::AgentHarness(id), &statuses); }
        });
    }

    fn member(&mut self, ui: &mut egui::Ui, lang: Language, proposal: Proposal, app: SuggestedApp, statuses: &BTreeMap<SuggestedApp, (bool, String)>) {
        let (available, status) = &statuses[&app];
        let mut checked = self.choices.get(&proposal).is_some_and(|set| set.contains(&app));
        ui.horizontal_wrapped(|ui| {
            ui.push_id((proposal, app), |ui| {
                if ui.add_enabled(*available, egui::Checkbox::new(&mut checked, app.name())).changed() {
                    self.choose(proposal, app, checked);
                }
            });
            tr_label_text(ui, status, 13.0, MUTED, false);
        });
        if app == SuggestedApp::Explorer {
            tr_label(ui, lang, "Folder windows", 12.0, MUTED, false);
        } else if app == SuggestedApp::Chrome && !self.catalog[&app].profiles.is_empty() {
            let profiles: Vec<_> = self.catalog[&app].profiles.iter().map(|profile| profile.label.as_str()).collect();
            title_label(ui, &tr_profiles_line(lang, &profiles.join(", ")), 12.0, MUTED, false);
        }
    }

    fn template(&mut self, ui: &mut egui::Ui, lang: Language, proposal: Proposal, statuses: &BTreeMap<SuggestedApp, (bool, String)>) {
        ui.push_id(proposal, |ui| {
            if matches!(proposal, Proposal::Office | Proposal::AgentHarness(_)) { ui.separator(); }
            ui.horizontal_wrapped(|ui| {
                tr_heading(ui, lang, proposal.title(), 18.0);
                let mut available = proposal.apps().iter().copied().filter(|app| statuses[app].0).peekable();
                if ui.add_enabled_ui(available.peek().is_some(), |ui| tr_button(ui, lang, "Select available")).inner.clicked() {
                    for app in available { self.choose(proposal, app, true); }
                }
            });
            for &app in proposal.apps() { self.member(ui, lang, proposal, app, statuses); }
        });
    }
}

pub(super) fn short_label(value: &str, max: usize) -> String {
    let mut chars = value.chars();
    let mut text: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() { text.push('…'); }
    text
}
#[derive(Clone, Default)]
pub(super) struct TitleTextures(pub(super) HashMap<(String, i32, bool), (egui::TextureHandle, Instant)>);

