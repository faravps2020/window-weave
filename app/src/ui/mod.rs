mod pages;
mod suggestions_ui;
mod widgets;

use crate::i18n::*;
use suggestions_ui::*;
use widgets::*;

use crate::{backup, i18n::tr, manager::Manager, model::*, platform as win, suggestions::{self, App as SuggestedApp, Discovery, Proposal}, update};
use eframe::egui::{self, Button, Color32, Context, Frame, Margin, RichText, Stroke, Vec2, ViewportCommand};
use std::{
    cell::{Cell,RefCell}, collections::{BTreeMap, BTreeSet, HashMap}, path::{Path, PathBuf}, rc::Rc,
    sync::mpsc::{self, Receiver, TryRecvError}, time::{Duration, Instant},
};

pub(super) const INK: Color32 = Color32::from_rgb(233,244,243);
pub(super) const MUTED: Color32 = Color32::from_rgb(148,175,180);
pub(super) const MINT: Color32 = Color32::from_rgb(141,233,208);
pub(super) const PAGE: Color32 = Color32::from_rgb(16,24,28);
pub(super) const PANEL: Color32 = Color32::from_rgb(24,37,42);
pub(super) const LINE: Color32 = Color32::from_rgb(48,70,76);
pub(super) const WARNING: Color32 = Color32::from_rgb(247,191,139);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Page { #[default] Workspace, SuggestedGroups, Groups, Exceptions, Appearance, Behavior, Shortcuts, General }
impl Page {
    pub(super) const ALL: [Self; 8] = [Self::Workspace,Self::SuggestedGroups,Self::Groups,Self::Exceptions,Self::Appearance,Self::Behavior,Self::Shortcuts,Self::General];
    pub(super) fn label(self) -> &'static str { match self {
        Self::Workspace => "Workspace", Self::SuggestedGroups => "Suggested groups", Self::Groups => "Saved groups", Self::Exceptions => "Exceptions",
        Self::Appearance => "Appearance", Self::Behavior => "Behavior", Self::Shortcuts => "Shortcuts", Self::General => "General",
    } }
}
pub(super) struct PickProfile { id: WindowId, data: String, directory: String, label: String, remember: bool }
pub(super) struct ShortcutDraft { index: usize, value: String, focus: bool }
pub(super) struct PendingImport { path: PathBuf, settings: Settings }

#[derive(Default)]
pub(super) struct DeferredUpdate {
    repaint: Cell<bool>,
    close: Cell<bool>,
}

pub struct App {
    pub(super) manager: Option<Rc<RefCell<Manager>>>,
    pub(super) visible: Rc<Cell<bool>>,
    pub(super) deferred: Rc<DeferredUpdate>,
    pub(super) last_panel: Option<egui::layers::GraphicLayers>,
    pub(super) page: Page,
    suggestions: Option<SuggestionPage>,
    pub(super) selected: BTreeSet<WindowId>,
    pub(super) group_name: String,
    pub(super) position: bool,
    pub(super) edited_group: Option<GroupId>,
    pub(super) editing_members: Option<GroupId>,
    pub(super) executable_path: Option<String>,
    pub(super) path_profiles: Vec<Profile>,
    pub(super) path_profile: Option<Profile>,
    pub(super) path_name: String,
    pub(super) path_match: MemberMatch,
    pub(super) path_label: MemberLabel,
    pub(super) member_draft: Option<(usize, String)>,
    pub(super) member_draft_focus: bool,
    pub(super) priority_draft: Option<(GroupId, usize, String)>,
    pub(super) priority_draft_focus: bool,
    pub(super) picker: Option<PickProfile>,
    pub(super) screenshot: Option<PathBuf>,
    pub(super) frame_count: u32,
    pub(super) screenshot_requested: bool,
    pub(super) status: String,
    pub(super) feed_input: Option<String>,
    pub(super) shortcut_draft: Option<ShortcutDraft>,
    pub(super) pending_import: Option<PendingImport>,
    pub(super) backup_status: Option<Result<String, String>>,
    pub(super) start_menu_entry: bool,
    pub(super) language: Language,
}
impl App {
    pub fn new(ctx: &Context, manager: Option<Rc<RefCell<Manager>>>, visible: Rc<Cell<bool>>,
               screenshot: Option<PathBuf>) -> Self {
        theme(ctx);
        let deferred = Rc::new(DeferredUpdate::default());
        if let Some(manager) = &manager {
            let pending = Rc::clone(&deferred);
            let driver = Rc::clone(manager);
            let visible = Rc::clone(&visible);
            let ctx = ctx.clone();
            let next_refresh = Cell::new(Instant::now());
            let panel_state = Cell::new(None);
            win::run_ticks(move || {
                let (reveal, changed) = {
                    let Ok(mut manager) = driver.try_borrow_mut() else { return; };
                    manager.tick(visible.get());
                    let now = Instant::now();
                    let changed = if visible.get() && now >= next_refresh.get() {
                        next_refresh.set(now + Duration::from_millis(125));
                        let current = Some(manager.panel_state());
                        panel_state.replace(current) != current
                    } else { false };
                    (manager.request_settings || manager.edit_group.is_some() ||
                        manager.profile_picker.is_some() || manager.request_quit, changed)
                };
                if reveal {
                    visible.set(true);
                    win::reveal_settings();
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                }
                let retry = pending.repaint.replace(false);
                if reveal || retry || changed {
                    ctx.request_repaint();
                }
            });
        }
        Self { manager, visible, deferred, last_panel: None, page: Page::Workspace, suggestions: None, selected: BTreeSet::new(),
            group_name: String::new(), position: true, edited_group: None, editing_members: None,
            executable_path: None, path_profiles: Vec::new(), path_profile: None,
            path_name: String::new(), path_match: MemberMatch::Smart, path_label: MemberLabel::Smart,
            member_draft: None, member_draft_focus: false,
            priority_draft: None, priority_draft_focus: false, picker: None,
            screenshot, frame_count: 0, screenshot_requested: false, status: String::new(), feed_input: None,
            shortcut_draft: None, pending_import: None, backup_status: None, start_menu_entry: win::has_start_menu_entry(),
            language: Language::English }
    }
    fn imports(&mut self, manager: &mut Manager) {
        manager.request_settings = false;
        if let Some(id) = manager.profile_picker.take() {
            if let Some(window) = manager.window(id) {
                let profile = window.profile.as_ref();
                self.picker = Some(PickProfile { id, data: profile.map(|p| p.data.clone())
                    .unwrap_or_else(|| window.browser_data.display().to_string()),
                    directory: profile.map(|p| p.directory.clone()).unwrap_or_default(),
                    label: profile.map(|p| p.label.clone()).unwrap_or_default(), remember: false });
            }
        }
        if let Some(id) = manager.edit_group.take() {
            self.page = Page::Groups;
            self.edited_group = Some(id);
            self.editing_members = None;
        }
    }
    fn sidebar(&mut self, ctx: &Context, count: usize) {
        let compact = ctx.screen_rect().width() < 780.0;
        let width = if compact { 154.0 } else { 199.0 };
        egui::SidePanel::left("navigation").resizable(false).exact_width(width)
            .frame(Frame::new().fill(Color32::from_rgb(20,31,35)).inner_margin(Margin::same(16)))
            .show(ctx, |ui| {
                ui.add_space(if compact { 8.0 } else { 12.0 });
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(33.0), egui::Sense::hover());
                    let paint = ui.painter();
                    paint.rect_filled(rect, 8.0, MINT);
                    for (x,y,width,height) in [(7.0,9.0,12.0,13.0),(14.0,13.0,12.0,13.0)] {
                        let cell = egui::Rect::from_min_size(rect.min + Vec2::new(x,y),Vec2::new(width,height));
                        paint.rect_filled(cell, 2.0, Color32::from_rgb(36,75,76));
                        paint.line_segment([cell.left_top() + Vec2::new(2.0,3.0),cell.right_top() + Vec2::new(-2.0,3.0)],Stroke::new(1.0_f32,MINT));
                    }
                    if !compact {
                        ui.add_space(3.0);
                        ui.label(RichText::new("Window Weave").color(INK).strong().size(17.0));
                    }
                });
                if compact { ui.label(RichText::new("Window Weave").color(INK).strong().size(16.0)); }
                ui.add_space(if compact { 18.0 } else { 31.0 });
                for page in Page::ALL {
                    let active = self.page == page;
                    let text = tr(self.language, page.label());
                    let clicked = if win::has_rtl_text(text) {
                        if let Some(image) = title_image(ui, text, 14.0, false) {
                            let color = if active { MINT } else { MUTED };
                            ui.add(Button::image(image.tint(color))
                                .fill(if active { Color32::from_rgb(36, 61, 61) } else { Color32::TRANSPARENT })
                                .min_size(Vec2::new(width - 32.0, 32.0)).frame(true)).clicked()
                        } else {
                            let label = RichText::new(text).color(if active { MINT } else { MUTED }).size(14.0);
                            ui.add(Button::new(label).fill(if active { Color32::from_rgb(36,61,61) } else { Color32::TRANSPARENT })
                                .min_size(Vec2::new(width - 32.0,32.0)).frame(true)).clicked()
                        }
                    } else {
                        let label = RichText::new(text).color(if active { MINT } else { MUTED }).size(14.0);
                        ui.add(Button::new(label).fill(if active { Color32::from_rgb(36,61,61) } else { Color32::TRANSPARENT })
                            .min_size(Vec2::new(width - 32.0,32.0)).frame(true)).clicked()
                    };
                    if clicked { self.page = page; }
                    ui.add_space(3.0);
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    tr_label_text(ui, &tr_open_windows(self.language, count), 12.0, MUTED, false);
                });
            });
    }
    fn confirm_import(&mut self, ctx: &Context, manager: &mut Manager) {
        let Some(import) = self.pending_import.take() else { return; };
        let lang = self.language;
        let modal = egui::Modal::new(egui::Id::new("confirm_settings_import")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            tr_heading(ui, lang, "Replace current settings?", 18.0);
            title_label(ui, &import.path.to_string_lossy(), 14.0, INK, false);
            tr_wrapped(ui, lang, "Window Weave will save a recovery copy of your current settings before applying this backup.", 13.0, MUTED);
            ui.horizontal_wrapped(|ui| (tr_button(ui, lang, "Replace settings").clicked(), tr_button(ui, lang, "Cancel").clicked())).inner
        });
        if modal.inner.0 {
            self.backup_status = Some(manager.restore_settings(import.settings)
                .map(|copy| tr_restored_to(lang, &copy)));
            if self.backup_status.as_ref().is_some_and(Result::is_ok) {
                self.selected.clear();
                self.edited_group = None;
                self.shortcut_draft = None;
                self.feed_input = None;
                self.status.clear();
            }
        } else if !modal.inner.1 && !modal.should_close() {
            self.pending_import = Some(import);
        }
    }

    fn dialogs(&mut self, ctx: &Context, manager: &mut Manager) {
        let lang = manager.settings.language;
        if let Some(mut picker) = self.picker.take() {
            let Some(window) = manager.window(picker.id).cloned() else { return; };
            let shell_key = win::shell_key(&window);
            let unique = !shell_key.is_empty() && !manager.windows().iter().any(|other| other.id != window.id &&
                other.chrome() && win::shell_key(other) == shell_key);
            let mut open = true;
            let mut apply = false;
            let mut clear = false;
            egui::Window::new(tr(lang, "Chrome profile")).collapsible(false).default_width(410.0).open(&mut open).show(ctx, |ui| {
                title_label(ui, &short_label(&window.title, 80), 14.0, INK, false);
                let choices = if normalized_path(&picker.data) == normalized_path(&window.browser_data.to_string_lossy()) {
                    window.profile_choices.clone()
                } else { chrome_profiles(Path::new(&picker.data)) };
                tr_combo(ui, "profile_choices", Some(260.0), tr(lang, "Choose a profile from this folder"), |ui| {
                    for entry in choices {
                        if selectable_title(ui, picker.directory == entry.directory, &format!("{} ({})", entry.label, entry.directory)).clicked() {
                            picker.directory = entry.directory; picker.label = entry.label; picker.data = entry.data;
                        }
                    }
                });
                tr_label(ui, lang, "Chrome user data folder", 13.0, INK, false);
                ui.add(egui::TextEdit::singleline(&mut picker.data).desired_width(380.0));
                tr_label(ui, lang, "Profile directory", 13.0, INK, false);
                ui.add(egui::TextEdit::singleline(&mut picker.directory).hint_text("Default or Profile 1"));
                tr_label(ui, lang, "Profile label", 13.0, INK, false);
                ui.text_edit_singleline(&mut picker.label);
                let rem = ui.add_enabled_ui(unique, |ui| tr_checkbox(ui, lang, &mut picker.remember, "Remember this Windows profile identifier")).inner;
                tr_hover(rem, lang, "Use only when this Windows identifier consistently identifies the chosen Chrome profile.");
                let valid = Path::new(&picker.data).is_absolute() && !picker.data.contains('|') && valid_profile_directory(&picker.directory);
                ui.horizontal(|ui| {
                    apply = ui.add_enabled_ui(valid, |ui| tr_button(ui, lang, "Use profile")).inner.clicked();
                    clear = tr_button(ui, lang, "Use automatic detection").clicked();
                });
            });
            if apply {
                let label = if picker.label.trim().is_empty() { picker.directory.clone() } else { picker.label.clone() };
                manager.set_profile(picker.id,Profile { data: picker.data.trim().to_owned(), directory: picker.directory.trim().to_owned(), label },unique && picker.remember);
            } else if clear { manager.use_auto_profile(picker.id); }
            else if open { self.picker = Some(picker); }
        }
    }
    fn screenshot(&mut self, ctx: &Context) {
        let Some(path) = self.screenshot.as_ref() else { return; };
        self.frame_count += 1;
        if self.frame_count >= 120 && !self.screenshot_requested {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::default()));
            self.screenshot_requested = true;
        }
        let screenshot = ctx.input(|input| input.events.iter().find_map(|event| {
            if let egui::Event::Screenshot { image, .. } = event { Some(image.clone()) } else { None }
        }));
        if let Some(picture) = screenshot {
            let rgba: Vec<_> = picture.pixels.iter().flat_map(|pixel| pixel.to_array()).collect();
            let save = || -> Result<(), Box<dyn std::error::Error>> {
                if let Some(parent) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) { std::fs::create_dir_all(parent)?; }
                image::save_buffer(path,&rgba,picture.size[0] as u32,picture.size[1] as u32,image::ColorType::Rgba8)?;
                Ok(())
            };
            if let Err(error) = save() { eprintln!("Screenshot could not be written: {error}"); std::process::exit(2); }
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else if self.frame_count > 250 {
            eprintln!("No screenshot was returned by the window renderer.");
            std::process::exit(2);
        } else {
            ctx.request_repaint_after(Duration::from_millis(15));
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.update_panel(ctx);
    }
}
impl App {
    fn update_panel(&mut self, ctx: &Context) {
        let _timing = crate::diagnostics::Timing::start(crate::diagnostics::Phase::Settings);
        let requested = ctx.input(|input| input.viewport().close_requested());
        let shared = self.manager.clone();
        let mut state = match shared.as_ref().map(|manager| manager.try_borrow_mut()) {
            Some(Ok(manager)) => Some(manager),
            None => None,
            Some(Err(_)) => {
                // Desktop COM calls can dispatch a frame while the timer owns the manager.
                self.deferred.repaint.set(true);
                if requested {
                    self.deferred.close.set(true);
                    ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                }
                // Replay paint only. Manager requests stay pending until the timer releases it.
                if let Some(panel) = &self.last_panel {
                    ctx.graphics_mut(|graphics| *graphics = panel.clone());
                } else {
                    self.draw_panel(ctx, None);
                }
                return;
            }
        };
        let deferred_close = self.deferred.close.replace(false);
        ctx.data_mut(|data| {
            data.get_temp_mut_or_default::<TitleTextures>(egui::Id::NULL)
                .0.retain(|_, (_, seen)| seen.elapsed() < Duration::from_secs(5));
        });
        let mut close = false;
        if let Some(manager) = state.as_deref_mut() {
            self.imports(manager);
            if manager.request_quit {
                manager.shutdown();
                close = true;
            } else if requested || deferred_close {
                if manager.settings.tray && self.screenshot.is_none() {
                    close = !requested;
                    self.visible.set(false);
                    crate::diagnostics::event("settings", "tray", "hidden", None, None);
                } else if deferred_close && !requested {
                    close = true;
                }
            }
        }
        self.draw_panel(ctx, state.as_deref_mut());
        if state.is_some() {
            self.last_panel = Some(ctx.graphics(Clone::clone));
        }
        drop(state);
        if close { ctx.send_viewport_cmd(ViewportCommand::Close); }
        self.screenshot(ctx);
    }

    fn draw_panel(&mut self, ctx: &Context, mut state: Option<&mut Manager>) {
        if let Some(manager) = state.as_deref() {
            self.language = manager.settings.language;
        }
        let count = state.as_ref().map(|manager| manager.window_count()).unwrap_or(0);
        self.sidebar(ctx,count);
        let margin = if ctx.screen_rect().width() < 780.0 { 17 } else { 26 };
        egui::CentralPanel::default().frame(Frame::new().fill(PAGE).inner_margin(Margin::same(margin))).show(ctx, |ui| {
            tr_heading(ui, self.language, self.page.label(), 31.0);
            ui.add_space(15.0);
            if self.page != Page::SuggestedGroups {
                self.suggestions = None;
            } else if let Some(manager) = state.as_deref_mut() {
                let page = self.suggestions.get_or_insert_with(|| {
                    let mut page = SuggestionPage::default();
                    page.refresh(manager, ctx);
                    page
                });
                if page.actions(ui, manager) {
                    self.page = Page::Groups;
                    self.editing_members = None;
                    self.edited_group = None;
                    ctx.request_repaint();
                }
            }
            ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
            egui::ScrollArea::vertical().id_salt((self.page.label(),
                self.editing_members.filter(|_| self.page == Page::Groups))).auto_shrink([false, false]).show(ui, |ui| {
                if let Some(manager) = state.as_deref_mut() {
                    match self.page {
                        Page::Workspace => self.workspace(ui,Some(manager)),
                        Page::SuggestedGroups => {
                            if let Some(page) = &mut self.suggestions { page.show(ui, manager); }
                        }
                        Page::Groups => self.groups(ui,manager), Page::Exceptions => self.exceptions(ui,manager),
                        Page::Appearance => self.appearance(ui,manager), Page::Behavior => self.behavior(ui,manager),
                        Page::Shortcuts => self.shortcuts(ui,manager), Page::General => self.general(ui,manager),
                    }
                    let status = if self.status.is_empty() { &manager.status } else { &self.status };
                    if !status.is_empty() { ui.label(RichText::new(status).color(Color32::from_rgb(247,191,139))); }
                } else { self.workspace(ui,None); }
            });
        });
        if let Some(manager) = state.as_deref_mut() {
            self.dialogs(ctx, manager);
            self.confirm_import(ctx, manager);
        }
    }
}
impl Drop for App { fn drop(&mut self) { if self.manager.is_some() { win::stop_ticks(); } } }


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_update_defers_during_tick_and_keeps_close_request() {
        let ctx = Context::default();
        let config = PathBuf::from("target/acceptance").join(format!("deferred-ui-{}.json", std::process::id()));
        let shared = Rc::new(RefCell::new(Manager::new(config)));
        let mut app = App::new(&ctx, Some(shared), Rc::new(Cell::new(true)), None);
        let shared = app.manager.clone().unwrap();
        let mut manager = shared.borrow_mut();
        manager.settings.tray = true;
        let first = ctx.run(egui::RawInput::default(), |ctx| app.update_panel(ctx));
        assert!(!first.shapes.is_empty(), "a busy first frame should still draw the panel");
        drop(manager);

        let workspace = ctx.run(egui::RawInput::default(), |ctx| app.update_panel(ctx));
        let manager = shared.borrow_mut();
        let blocked = ctx.run(egui::RawInput::default(), |ctx| app.update_panel(ctx));
        assert_eq!(blocked.shapes, workspace.shapes, "Workspace should stay visible while busy");
        drop(manager);

        app.page = Page::Behavior;
        let ready = ctx.run(egui::RawInput::default(), |ctx| app.update_panel(ctx));
        let mut manager = shared.borrow_mut();
        manager.request_settings = true;
        let mut input = egui::RawInput::default();
        input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().events.push(egui::ViewportEvent::Close);
        let blocked = ctx.run(input, |ctx| app.update_panel(ctx));
        assert!(blocked.viewport_output[&egui::ViewportId::ROOT].commands.contains(&ViewportCommand::CancelClose));
        assert!(app.deferred.repaint.get());
        assert!(app.visible.get());
        assert_eq!(blocked.shapes, ready.shapes, "Behavior should stay visible while busy");
        assert!(manager.request_settings);
        drop(manager);

        let timeout = Instant::now() + Duration::from_secs(2);
        while app.deferred.repaint.get() && Instant::now() < timeout {
            win::test_pump();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!app.deferred.repaint.get(), "the native timer should schedule the retry");
        assert!(app.deferred.close.get());

        let retried = ctx.run(egui::RawInput::default(), |ctx| app.update_panel(ctx));
        assert!(retried.viewport_output[&egui::ViewportId::ROOT].commands.contains(&ViewportCommand::Close));
        assert!(!app.visible.get());
        assert!(!app.deferred.close.get());
        assert!(!shared.borrow().request_settings);
    }
}
