use super::*;

pub(super) fn title_image(ui: &egui::Ui, text: &str, size: f32, bold: bool) -> Option<egui::Image<'static>> {
    title_image_wrapped(ui, text, size, bold, None)
}

pub(super) fn title_image_wrapped(ui: &egui::Ui, text: &str, size: f32, bold: bool, max_width: Option<i32>) -> Option<egui::Image<'static>> {
    if !win::has_rtl_text(text) { return None; }
    // Render the GDI mask at twice the display resolution for smooth small Persian text.
    let scale = ui.ctx().pixels_per_point() * 2.0;
    let pixels = (size * scale).round().max(1.0) as i32;
    let scaled_max = max_width.map(|w| ((w as f32) * scale).round().max(40.0) as i32);
    let key = (format!("{text}#{}", scaled_max.unwrap_or(0)), pixels, bold);
    let now = Instant::now();
    let texture = ui.ctx().data_mut(|data| {
        let cache = data.get_temp_mut_or_default::<TitleTextures>(egui::Id::NULL);
        let (texture, seen) = cache.0.get_mut(&key)?;
        *seen = now;
        Some(texture.clone())
    });
    let texture = if let Some(texture) = texture {
        texture
    } else {
        let (size, rgba) = win::title_mask_wrapped(text, pixels, bold, scaled_max)?;
        let texture = ui.ctx().load_texture("Window title",
            egui::ColorImage::from_rgba_unmultiplied(size, &rgba), egui::TextureOptions::LINEAR);
        ui.ctx().data_mut(|data| {
            data.get_temp_mut_or_default::<TitleTextures>(egui::Id::NULL).0.insert(key, (texture.clone(), now));
        });
        texture
    };
    Some(egui::Image::new((texture.id(), texture.size_vec2() / scale)).alt_text(text))
}

pub(super) fn title_label(ui: &mut egui::Ui, text: &str, size: f32, color: Color32, bold: bool) -> egui::Response {
    if let Some(image) = title_image(ui, text, size, bold) {
        return ui.add(image.max_width(ui.available_width().max(1.0)).tint(color));
    }
    let label = RichText::new(text).size(size).color(color);
    ui.label(if bold { label.strong() } else { label })
}

pub(super) fn tr_label_text(ui: &mut egui::Ui, text: &str, size: f32, color: Color32, bold: bool) -> egui::Response {
    title_label(ui, text, size, color, bold)
}

pub(super) fn tr_label(ui: &mut egui::Ui, lang: Language, key: &'static str, size: f32, color: Color32, bold: bool) -> egui::Response {
    tr_label_text(ui, tr(lang, key), size, color, bold)
}

pub(super) fn tr_heading(ui: &mut egui::Ui, lang: Language, key: &'static str, size: f32) -> egui::Response {
    tr_label(ui, lang, key, size, INK, true)
}

pub(super) fn tr_wrapped_text(ui: &mut egui::Ui, text: &str, size: f32, color: Color32) -> egui::Response {
    let max_w = (ui.available_width() - 8.0).max(80.0) as i32;
    if let Some(image) = title_image_wrapped(ui, text, size, false, Some(max_w)) {
        return ui.add(image.max_width(ui.available_width().max(1.0)).tint(color));
    }
    ui.add(egui::Label::new(RichText::new(text).size(size).color(color)).wrap())
}

pub(super) fn tr_wrapped(ui: &mut egui::Ui, lang: Language, key: &'static str, size: f32, color: Color32) -> egui::Response {
    tr_wrapped_text(ui, tr(lang, key), size, color)
}

pub(super) fn tr_button_text(ui: &mut egui::Ui, text: &str) -> egui::Response {
    if let Some(image) = title_image(ui, text, 14.0, false) {
        return ui.add(Button::image(image.tint(INK)));
    }
    ui.button(text)
}

pub(super) fn tr_button(ui: &mut egui::Ui, lang: Language, key: &'static str) -> egui::Response {
    tr_button_text(ui, tr(lang, key))
}

pub(super) fn tr_button_sized(ui: &mut egui::Ui, size: [f32; 2], lang: Language, key: &'static str) -> egui::Response {
    let text = tr(lang, key);
    if let Some(image) = title_image(ui, text, 14.0, false) {
        return ui.add(Button::image(image.tint(INK)).min_size(Vec2::from(size)));
    }
    ui.add_sized(size, Button::new(text))
}

pub(super) fn tr_small_button(ui: &mut egui::Ui, lang: Language, key: &'static str) -> egui::Response {
    let text = tr(lang, key);
    if let Some(image) = title_image(ui, text, 13.0, false) {
        return ui.add(Button::image(image.tint(INK)).min_size(Vec2::new(0.0, 20.0)));
    }
    ui.small_button(text)
}

pub(super) fn tr_selectable(ui: &mut egui::Ui, selected: bool, text: &str) -> egui::Response {
    selectable_title(ui, selected, text)
}

pub(super) fn tr_checkbox_text(ui: &mut egui::Ui, value: &mut bool, text: &str) -> egui::Response {
    if let Some(image) = title_image(ui, text, 14.0, false) {
        return ui.horizontal(|ui| {
            let mut resp = ui.checkbox(value, "");
            if ui.add(image.tint(INK).sense(egui::Sense::click())).clicked() {
                *value = !*value;
                resp.mark_changed();
            }
            resp
        }).inner;
    }
    ui.checkbox(value, text)
}

pub(super) fn tr_checkbox(ui: &mut egui::Ui, lang: Language, value: &mut bool, key: &'static str) -> egui::Response {
    tr_checkbox_text(ui, value, tr(lang, key))
}

pub(super) fn tr_hover(resp: egui::Response, lang: Language, key: &'static str) -> egui::Response {
    let text = tr(lang, key);
    if win::has_rtl_text(text) {
        resp.on_hover_ui(|ui| { tr_wrapped_text(ui, text, 13.0, INK); })
    } else {
        resp.on_hover_text(text)
    }
}

pub(super) fn tr_disabled_hover(resp: egui::Response, lang: Language, key: &'static str) -> egui::Response {
    let text = tr(lang, key);
    if win::has_rtl_text(text) {
        resp.on_disabled_hover_ui(|ui| { tr_wrapped_text(ui, text, 13.0, INK); })
    } else {
        resp.on_disabled_hover_text(text)
    }
}

pub(super) fn tr_combo(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash,
    width: Option<f32>,
    selected: &str,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    if win::has_rtl_text(selected) {
        let popup_id = ui.make_persistent_id(id_salt);
        let resp = if let Some(image) = title_image(ui, selected, 14.0, false) {
            ui.add(Button::image_and_text(image.tint(INK), "▾"))
        } else {
            ui.button(format!("{selected} ▾"))
        };
        if resp.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup_id));
        }
        egui::popup::popup_below_widget(
            ui,
            popup_id,
            &resp,
            egui::popup::PopupCloseBehavior::CloseOnClick,
            |ui| {
                if let Some(w) = width {
                    ui.set_min_width(w);
                }
                add_contents(ui);
            },
        );
        resp
    } else {
        let mut combo = egui::ComboBox::from_id_salt(id_salt).selected_text(selected);
        if let Some(w) = width {
            combo = combo.width(w);
        }
        combo.show_ui(ui, add_contents).response
    }
}

pub(super) fn slider_row(
    ui: &mut egui::Ui,
    lang: Language,
    label_key: &'static str,
    description_key: &'static str,
    add_slider: impl FnOnce(&mut egui::Ui) -> egui::Response,
) -> bool {
    let (resp, changed) = ui.horizontal(|ui| {
        let resp = add_slider(ui);
        let changed = resp.changed();
        let resp = tr_hover(resp, lang, description_key);
        tr_hover(tr_label(ui, lang, label_key, 13.5, INK, false), lang, description_key);
        (resp, changed)
    }).inner;
    let _ = resp;
    changed
}

pub(super) fn bounded_title(ui: &mut egui::Ui, text: &str, size: f32, color: Color32, bold: bool) -> egui::Response {
    if let Some(image) = title_image(ui, text, size, bold) {
        return ui.add(image.max_width(ui.available_width().max(1.0)).tint(color));
    }
    let label = RichText::new(text).size(size).color(color);
    ui.add(egui::Label::new(if bold { label.strong() } else { label }).truncate())
}

pub(super) fn member_row(ui: &mut egui::Ui, lang: Language, title: &str, description: &str, action_key: &'static str, enabled: bool, on_click: impl FnOnce()) {
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 120.0).max(1.0);
        ui.allocate_ui_with_layout(Vec2::new(width, 38.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_min_width(width);
            ui.set_max_width(width);
            bounded_title(ui, title, 14.0, INK, false).on_hover_text(title);
            bounded_title(ui, description, 12.0, MUTED, false).on_hover_text(description);
        });
        let resp = ui.add_enabled_ui(enabled, |ui| tr_button_sized(ui, [108.0, 28.0], lang, action_key)).inner;
        let resp = tr_disabled_hover(resp, lang, "Choose the window's Chrome profile before adding it.");
        if resp.clicked() {
            on_click();
            ui.ctx().request_repaint();
        }
    });
}

pub(super) fn selectable_title(ui: &mut egui::Ui, selected: bool, text: &str) -> egui::Response {
    if let Some(image) = title_image(ui, text, 14.0, false) {
        let image = image.max_width((ui.available_width() - 2.0 * ui.spacing().button_padding.x).max(1.0));
        return ui.add(Button::image(image.tint(INK)).selected(selected));
    }
    ui.selectable_label(selected, text)
}

pub(super) fn theme(ctx: &Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("Vazirmatn".into(), std::sync::Arc::new(egui::FontData::from_static(win::VAZIRMATN)));
    fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(1, "Vazirmatn".into());
    ctx.set_fonts(fonts);

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = PAGE;
    visuals.window_fill = PANEL;
    visuals.window_stroke = Stroke::new(1.0_f32, LINE);
    visuals.extreme_bg_color = Color32::from_rgb(16, 26, 30);
    visuals.faint_bg_color = Color32::from_rgb(28, 42, 47);
    visuals.code_bg_color = visuals.extreme_bg_color;
    visuals.selection.bg_fill = Color32::from_rgb(45, 80, 76);
    visuals.selection.stroke = Stroke::new(1.0_f32, MINT);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, INK);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    for (widget, fill, edge, text) in [
        (&mut visuals.widgets.inactive, [37, 54, 61], [91, 121, 125], INK),
        (&mut visuals.widgets.hovered, [49, 76, 79], [117, 179, 167], INK),
        (&mut visuals.widgets.active, [61, 93, 88], [141, 233, 208], INK),
        (&mut visuals.widgets.open, [41, 63, 68], [117, 179, 167], INK),
    ] {
        widget.bg_fill = Color32::from_rgb(fill[0], fill[1], fill[2]);
        widget.weak_bg_fill = widget.bg_fill;
        widget.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(edge[0], edge[1], edge[2]));
        widget.fg_stroke = Stroke::new(1.25_f32, text);
    }
    ctx.set_visuals(visuals);
    ctx.style_mut(|style| {
        style.spacing.item_spacing = Vec2::new(9.0,9.0);
        style.spacing.button_padding = Vec2::new(11.0,6.0);
        style.text_styles.insert(egui::TextStyle::Body,egui::FontId::proportional(14.0));
        style.text_styles.insert(egui::TextStyle::Monospace,egui::FontId::monospace(14.0));
    });
}
pub(super) fn panel<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)->R) -> R {
    Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32,LINE)).corner_radius(12.0f32)
        .inner_margin(Margin::same(15)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            contents(ui)
        }).inner
}
pub(super) fn mode_card(ui: &mut egui::Ui, lang: Language, active: Mode) -> Option<Mode> {
    let mut chosen = None;
    panel(ui, |ui| {
        tr_heading(ui, lang, "Full Screen Mode", 19.0);
        ui.horizontal_wrapped(|ui| {
            for mode in Mode::ALL {
                if tr_selectable(ui, active == mode, tr(lang, mode.label())).on_hover_text(mode.description()).clicked() { chosen = Some(mode); }
            }
        });
        tr_wrapped(ui, lang, active.description(), 13.0, MUTED);
        ui.add_space(7.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(),104.0),egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect,8.0,Color32::from_rgb(33,53,54));
        let inset = rect.shrink2(Vec2::new(13.0,12.0));
        let app_top = inset.top() + if active == Mode::Reserved { 23.0 } else { 8.0 };
        let app = egui::Rect::from_min_max(egui::pos2(inset.left(),app_top),inset.right_bottom());
        p.rect_filled(app,6.0,Color32::from_rgb(19,29,34));
        p.line_segment([egui::pos2(app.left(),app_top+20.0),egui::pos2(app.right(),app_top+20.0)],Stroke::new(1.0_f32,LINE));
        let width = ((inset.width() - 14.0) / 3.2).clamp(47.0,100.0);
        for (i, name) in ["Research","Writing","Tools"].into_iter().enumerate() {
            let tab = egui::Rect::from_min_size(egui::pos2(inset.left()+i as f32 * (width+4.0),inset.top()),Vec2::new(width,22.0));
            p.rect_filled(tab,5.0,if i == 0 { MINT } else { Color32::from_rgb(54,84,86) });
            p.text(tab.center(),egui::Align2::CENTER_CENTER,name,egui::FontId::proportional(11.0),
                if i == 0 { Color32::from_rgb(18,41,40) } else { INK });
        }
        for row in 0..2 {
            let y = app.top() + 31.0 + row as f32 * 9.0;
            if y < inset.bottom() {
                p.line_segment([egui::pos2(app.left()+12.0,y),
                    egui::pos2(app.left()+app.width() * (0.69 - row as f32 * 0.21),y)],
                    Stroke::new(2.0_f32,Color32::from_rgb(37,58,63)));
            }
        }
    });
    chosen
}
pub(super) fn editable_title(ui: &mut egui::Ui, lang: Language, value: &mut String, hint_key: &'static str, width: f32) -> bool {
    let hint = tr(lang, hint_key);
    let id = ui.make_persistent_id(hint_key);
    if ui.memory(|memory| memory.has_focus(id)) {
        let changed = ui.add(egui::TextEdit::singleline(value).id(id).desired_width(width).hint_text(hint_key)).changed();
        if win::has_rtl_text(value) {
            title_label(ui, &short_label(value, 48), 14.0, MUTED, false);
        }
        changed
    } else {
        let caption = if value.is_empty() { hint } else { value };
        if selectable_title(ui, false, &short_label(caption, 26))
            .on_hover_ui(|ui| {
                title_label(ui, caption, 14.0, INK, false);
                tr_label(ui, lang, "Click to edit", 12.5, MUTED, false);
            }).clicked() {
            ui.memory_mut(|memory| memory.request_focus(id));
        }
        false
    }
}

pub(super) fn group_controls(ui: &mut egui::Ui, lang: Language, index: usize, total: usize) -> (Option<usize>, bool, bool) {
    let up = move_button(ui, lang, true, index > 0).clicked();
    let down = move_button(ui, lang, false, index + 1 < total).clicked();
    let reset = tr_button(ui, lang, "Reset member names").clicked();
    let remove = tr_button(ui, lang, "Remove").clicked();
    (if up { Some(index - 1) } else if down { Some(index + 1) } else { None }, reset, remove)
}

pub(super) fn move_button(ui: &mut egui::Ui, lang: Language, up: bool, enabled: bool) -> egui::Response {
    let label_key = if up { "Move up" } else { "Move down" };
    let blocked_key = if up { "Move up · Already first" } else { "Move down · Already last" };
    let response = ui.add_enabled(enabled, Button::new("").min_size(Vec2::new(30.0, 28.0)));
    let response = tr_disabled_hover(tr_hover(response, lang, label_key), lang, blocked_key);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, tr(lang, label_key)));
    let center = response.rect.center();
    let direction = if up { -1.0 } else { 1.0 };
    let tip = center + Vec2::new(0.0, 6.0 * direction);
    let arrow = if enabled { INK } else { Color32::from_rgb(105, 129, 134) };
    let stroke = Stroke::new(1.8_f32, arrow);
    let paint = ui.painter();
    paint.line_segment([center - Vec2::new(0.0, 6.0 * direction), tip], stroke);
    for side in [-1.0, 1.0] {
        paint.line_segment([tip + Vec2::new(4.5 * side, -4.5 * direction), tip], stroke);
    }
    if response.has_focus() {
        paint.rect_stroke(response.rect.expand(1.0), 4.0, Stroke::new(2.0_f32, MINT), egui::StrokeKind::Inside);
    }
    response
}

pub(super) fn draft_shortcut_issue(value: &str, shortcuts: &[String], editing: usize) -> Option<win::ShortcutIssue> {
    if value.trim().is_empty() { return None; }
    let Some(key) = win::parse_shortcut(value) else { return Some(win::ShortcutIssue::Invalid); };
    shortcuts.iter().enumerate().position(|(index, previous)| index != editing && win::parse_shortcut(previous) == Some(key))
        .map(win::ShortcutIssue::Duplicate)
}

pub(super) fn window_source(ui: &mut egui::Ui, lang: Language, windows: &[Window], label_key: &'static str, status: &mut String) -> Option<Window> {
    let mut selected = None;
    let width = (ui.available_width() - 125.0).clamp(150.0, 235.0);
    tr_combo(ui, ("window_list", label_key), Some(width), tr(lang, label_key), |ui| {
        if windows.is_empty() { tr_label(ui, lang, "No open windows", 13.0, MUTED, false); }
        for window in windows {
            if selectable_title(ui, false, &short_label(&window.title, 55))
                .on_hover_ui(|ui| { title_label(ui, &window.title, 14.0, INK, false); }).clicked() {
                selected = Some(window.clone());
            }
        }
    });
    let pick_resp = tr_hover(
        tr_button(ui, lang, "Pick window"),
        lang,
        "Click the target window with the crosshair. Press Esc or right-click to cancel.",
    );
    if pick_resp.clicked() {
        match win::pick_window() {
            Ok(window) => selected = window,
            Err(error) => *status = error,
        }
    }
    if selected.is_some() { status.clear(); }
    selected
}

fn rule_summary(lang: Language, rule: &Rule) -> String {
    let mut conditions: Vec<_> = [
        ("Application", &rule.process), ("Arguments", &rule.arguments),
        ("Window title", &rule.title), ("Window class", &rule.class), ("Windows app ID", &rule.app_id),
    ].into_iter().filter(|(_, field)| !field.value.trim().is_empty()).map(|(name, field)| {
        let field_name = tr(lang, name);
        let op_name = tr(lang, field.operator.label());
        format!("{field_name} {op_name} {}", short_label(&field.value, 100))
    }).collect();
    if rule.identity.as_ref().is_some_and(|identity| !identity.is_empty()) {
        conditions.push(tr(lang, "Only the selected application or Chrome profile").into());
    }
    if conditions.is_empty() { return tr(lang, "Add a match condition to activate this rule.").into(); }
    conditions.join(" · ")
}

pub(super) fn rules(ui: &mut egui::Ui, lang: Language, label_key: &'static str, rules: &mut Vec<Rule>, windows: &[Window], status: &mut String) -> bool {
    let mut changed = false;
    ui.push_id(label_key, |ui| {
        ui.horizontal_wrapped(|ui| {
            tr_heading(ui, lang, label_key, 17.5);
            if tr_small_button(ui, lang, "Add rule").clicked() {
                rules.push(Rule { name: tr_rule_default_name(lang, rules.len() + 1), enabled: false, ..Rule::default() });
                changed = true;
            }
        });
        let total = rules.len();
        let mut delete = None;
        let mut movement = None;
        if rules.is_empty() { tr_label(ui, lang, "No rules", 13.0, MUTED, false); }
        for (index, rule) in rules.iter_mut().enumerate() {
            ui.push_id(index, |ui| {
                let title = if rule.name.trim().is_empty() { tr_rule_default_name(lang, index + 1) } else { rule.name.clone() };
                let id = ui.make_persistent_id("rule");
                let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
                ui.horizontal_wrapped(|ui| {
                    title_label(ui, &title, 14.0, INK, true);
                    let rule_status = if !rule.enabled { "Disabled" } else if !rule.has_conditions() { "Enabled · no match conditions" } else { "Enabled" };
                    tr_label(ui, lang, rule_status, 13.0, MUTED, false);
                    if tr_small_button(ui, lang, if state.is_open() { "Done editing" } else { "Edit" }).clicked() {
                        state.toggle(ui);
                        state.store(ui.ctx());
                    }
                    if tr_small_button(ui, lang, "Remove").clicked() { delete = Some(index); }
                });
                title_label(ui, &rule_summary(lang, rule), 13.0, MUTED, false);
                state.show_body_unindented(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        changed |= tr_checkbox(ui, lang, &mut rule.enabled, "Enabled").changed();
                        changed |= editable_title(ui, lang, &mut rule.name, "Rule name", 150.0);
                        if move_button(ui, lang, true, index > 0).clicked() { movement = Some((index, index - 1)); }
                        if move_button(ui, lang, false, index + 1 < total).clicked() { movement = Some((index, index + 1)); }
                    });
                    let mut process_selected = false;
                    for (name, field, capture) in [
                        ("Application", &mut rule.process, WindowProperty::Application),
                        ("Arguments", &mut rule.arguments, WindowProperty::Arguments),
                        ("Window title", &mut rule.title, WindowProperty::Title),
                        ("Window class", &mut rule.class, WindowProperty::Class),
                        ("Windows app ID", &mut rule.app_id, WindowProperty::AppId),
                    ] {
                        ui.push_id(name, |ui| {
                            tr_label(ui, lang, name, 13.5, INK, true);
                            ui.horizontal_wrapped(|ui| {
                                tr_combo(ui, ("comparison", index, name), Some(170.0), tr(lang, field.operator.label()), |ui| {
                                    for operator in Operator::ALL {
                                        if tr_selectable(ui, field.operator == operator, tr(lang, operator.label())).clicked() {
                                            field.operator = operator;
                                            changed = true;
                                        }
                                    }
                                });
                                let width = ui.available_width().max(120.0);
                                changed |= ui.add(egui::TextEdit::singleline(&mut field.value).desired_width(width).hint_text("Any value")).changed();
                            });
                            ui.horizontal_wrapped(|ui| {
                                if matches!(capture, WindowProperty::Application) && tr_button(ui, lang, "Browse").clicked() {
                                    match win::choose_file(win::FileDialog::Executable) {
                                        Ok(Some(path)) if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("exe")) => {
                                            field.value = path.to_string_lossy().into_owned();
                                            field.operator = Operator::Equal;
                                            process_selected = true;
                                            changed = true;
                                            status.clear();
                                        }
                                        Ok(Some(_)) => *status = tr(lang, "Choose a Windows application with an .exe extension.").into(),
                                        Ok(None) => {}
                                        Err(error) => *status = error,
                                    }
                                }
                                if let Some(window) = window_source(ui, lang, windows, "From open window", status) {
                                    if let Some(value) = capture.value(window) {
                                        field.value = value;
                                        field.operator = Operator::Equal;
                                        process_selected |= matches!(capture, WindowProperty::Application);
                                        changed = true;
                                    } else {
                                        *status = tr_missing_property(lang, name);
                                    }
                                }
                            });
                            if !field.valid() { tr_label(ui, lang, "Invalid regular expression", 12.5, WARNING, false); }
                        });
                    }
                    if process_selected { rule.identity = None; }
                    if rule.identity.is_some() && tr_small_button(ui, lang, "Match any profile of this application").clicked() {
                        rule.identity = None;
                        changed = true;
                    }
                });
                ui.separator();
            });
        }
        if let Some((from,to)) = movement { rules.swap(from,to); changed = true; }
        if let Some(index) = delete { rules.remove(index); changed = true; }
    });
    changed
}

enum WindowProperty { Application, Arguments, Title, Class, AppId }

impl WindowProperty {
    fn value(&self, window: Window) -> Option<String> {
        match self {
            Self::Application => Some(window.exe).filter(|value| !value.is_empty()),
            Self::Arguments => window.args_known.then_some(window.arguments),
            Self::Title => Some(window.title),
            Self::Class => Some(window.class).filter(|value| !value.is_empty()),
            Self::AppId => Some(window.app_id).filter(|value| !value.is_empty()),
        }
    }
}

pub(super) fn opacity(ui: &mut egui::Ui, lang: Language, value: &mut u8, label_key: &'static str, description_key: &'static str) -> bool {
    let mut percent = (((*value as u16 * 100 + 127) / 255) as u8)
        .min(if *value == 255 { 100 } else { 99 });
    let changed = slider_row(ui, lang, label_key, description_key, |ui| {
        ui.add(egui::Slider::new(&mut percent, 0..=100).suffix("%"))
    });
    if changed { *value = ((percent as u16 * 255 + 50) / 100) as u8; }
    changed
}

