use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::{Path, PathBuf}};

pub type WindowId = usize;
pub type GroupId = u64;
pub type Desktop = [u8; 16];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
    pub minimized: bool,
}

impl Bounds {
    pub fn right(self) -> i32 { self.x.saturating_add(self.width) }
    pub fn bottom(self) -> i32 { self.y.saturating_add(self.height) }
    pub fn same_rect(self, other: Self, tolerance: u32) -> bool {
        self.x.abs_diff(other.x) <= tolerance && self.y.abs_diff(other.y) <= tolerance &&
            self.width.abs_diff(other.width) <= tolerance && self.height.abs_diff(other.height) <= tolerance &&
            self.right().abs_diff(other.right()) <= tolerance && self.bottom().abs_diff(other.bottom()) <= tolerance
    }
    pub fn usable(self) -> bool {
        self.width >= 32 && self.height >= 32 && (self.x, self.y) != (-32000, -32000) &&
            self.x.checked_add(self.width).is_some() && self.y.checked_add(self.height).is_some()
    }
    pub fn contains(self, point: (i32, i32)) -> bool {
        point.0 >= self.x && point.0 < self.right() && point.1 >= self.y && point.1 < self.bottom()
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum TabAlignment { #[default] Left, Center, Right }
impl TabAlignment {
    pub const ALL: [Self; 3] = [Self::Left, Self::Center, Self::Right];
    pub fn label(self) -> &'static str {
        match self { Self::Left => "Left", Self::Center => "Center", Self::Right => "Right" }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Language { #[default] English, Persian, German, French, Spanish }
impl Language {
    pub const ALL: [Self; 5] = [Self::English, Self::Persian, Self::German, Self::French, Self::Spanish];
    pub fn label(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Persian => "فارسی (Persian)",
            Self::German => "Deutsch",
            Self::French => "Français",
            Self::Spanish => "Español",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Mode { #[default] Adaptive, Overlay, Reserved }
impl Mode {
    pub const ALL: [Self; 3] = [Self::Adaptive, Self::Overlay, Self::Reserved];
    pub fn label(self) -> &'static str {
        match self {
            Self::Adaptive => "Adaptive",
            Self::Overlay => "Always visible",
            Self::Reserved => "Open row",
        }
    }
    pub fn description(self) -> &'static str {
        match self {
            Self::Adaptive => "Use the hover preferences below for single tabs and tabs at the screen edge.",
            Self::Overlay => "Keep tabs visible, including when a window is maximized or fullscreen.",
            Self::Reserved => "Start the active window below the tab row and leave the unused space open.",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Colors { Neutral, Custom, System, #[default] PerApp }
impl Colors {
    pub fn label(self) -> &'static str {
        match self { Self::Neutral => "Neutral", Self::Custom => "Custom", Self::System => "Windows accent", Self::PerApp => "Each application" }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Operator {
    #[default] Equal, Starts, Ends, Contains, Regex, NotEqual, NotStarts, NotEnds, NotContains, NotRegex,
}
impl Operator {
    pub const ALL: [Self; 10] = [Self::Equal, Self::Starts, Self::Ends, Self::Contains, Self::Regex,
        Self::NotEqual, Self::NotStarts, Self::NotEnds, Self::NotContains, Self::NotRegex];
    pub fn label(self) -> &'static str {
        match self {
            Self::Equal => "Equals", Self::Starts => "Starts with", Self::Ends => "Ends with",
            Self::Contains => "Contains", Self::Regex => "Matches regex",
            Self::NotEqual => "Does not equal", Self::NotStarts => "Does not start with",
            Self::NotEnds => "Does not end with", Self::NotContains => "Does not contain",
            Self::NotRegex => "Does not match regex",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Field {
    pub operator: Operator,
    pub value: String,
}
impl Field {
    pub fn matches(&self, actual: &str) -> bool {
        if self.value.is_empty() { return true; }
        let expected = self.value.to_lowercase();
        match self.operator {
            Operator::Regex | Operator::NotRegex => {
                let Ok(pattern) = RegexBuilder::new(&self.value).case_insensitive(true).build() else { return false; };
                pattern.is_match(actual) ^ (self.operator == Operator::NotRegex)
            }
            other => {
                let actual = actual.to_lowercase();
                match other {
                    Operator::Equal => actual == expected,
                    Operator::Starts => actual.starts_with(&expected),
                    Operator::Ends => actual.ends_with(&expected),
                    Operator::Contains => actual.contains(&expected),
                    Operator::NotEqual => actual != expected,
                    Operator::NotStarts => !actual.starts_with(&expected),
                    Operator::NotEnds => !actual.ends_with(&expected),
                    Operator::NotContains => !actual.contains(&expected),
                    _ => unreachable!(),
                }
            }
        }
    }
    fn is_empty(&self) -> bool { self.value.is_empty() }

    pub fn valid(&self) -> bool {
        !matches!(self.operator, Operator::Regex | Operator::NotRegex) ||
            RegexBuilder::new(&self.value).case_insensitive(true).build().is_ok()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub name: String,
    pub enabled: bool,
    pub process: Field,
    pub arguments: Field,
    pub title: Field,
    pub class: Field,
    #[serde(skip_serializing_if = "Field::is_empty")]
    pub app_id: Field,
    pub identity: Option<String>,
}
impl Default for Rule {
    fn default() -> Self {
        Self { name: String::new(), enabled: true, process: Field::default(), arguments: Field::default(),
            title: Field::default(), class: Field::default(), app_id: Field::default(), identity: None }
    }
}
impl Rule {
    pub fn application(window: &Window) -> Self {
        Self {
            name: window.app().to_owned(), process: Field { value: window.exe.clone(), operator: Operator::Equal },
            ..Self::default()
        }
    }
    pub fn has_conditions(&self) -> bool {
        self.identity.as_ref().is_some_and(|identity| !identity.trim().is_empty()) ||
            [&self.process, &self.arguments, &self.title, &self.class, &self.app_id].iter().any(|field| !field.value.trim().is_empty())
    }

    pub fn matches(&self, window: &Window) -> bool {
        let process = if self.process.value.contains(['\\', '/', ':']) { &window.exe } else { window.app() };
        self.enabled && self.has_conditions() && self.process.matches(process) &&
            (self.arguments.value.is_empty() || window.args_known && self.arguments.matches(&window.arguments)) &&
            self.title.matches(&window.title) && self.class.matches(&window.class) && self.app_id.matches(&window.app_id) &&
            self.identity.as_ref().is_none_or(|key| window.key().as_ref() == Some(key))
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub data: String,
    pub directory: String,
    pub label: String,
}
impl Profile {
    pub fn key(&self) -> String {
        format!("chrome:{}|{}", normalized_path(&self.data), self.directory.to_lowercase())
    }
}
pub fn normalized_path(path: &str) -> String {
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    path.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}
pub fn chrome_profiles(data: &Path) -> Vec<Profile> {
    let state = std::fs::read(data.join("Local State")).ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    let cache = state.as_ref().and_then(|state| state.pointer("/profile/info_cache")).and_then(|cache| cache.as_object());
    let Some(cache) = cache else { return Vec::new(); };
    cache.iter().filter(|(directory, _)| valid_profile_directory(directory)).map(|(directory, info)| Profile {
        data: data.to_string_lossy().into_owned(),
        directory: directory.clone(),
        label: info.get("name").and_then(|name| name.as_str()).unwrap_or(directory).to_owned(),
    }).collect()
}
pub fn valid_profile_directory(directory: &str) -> bool {
    !directory.trim().is_empty() && directory != "." && directory != ".." &&
        !directory.contains(['\\', '/', ':', '|', '\0'])
}

pub fn chrome_profile_from_id(data: &Path, default_data: &Path, shell_id: &str, choices: &[Profile]) -> Option<Profile> {
    let root_name = data.file_name()?.to_string_lossy();
    let default_root = normalized_path(&data.to_string_lossy()) == normalized_path(&default_data.to_string_lossy());
    let suffix_for = |directory: &str| -> String {
        format!(".{root_name}.{directory}").chars()
            .filter(|letter| letter.is_ascii_alphanumeric() || *letter == '.').collect()
    };
    let mut matches = choices.iter().filter(|profile| {
        if default_root && profile.directory.eq_ignore_ascii_case("Default") {
            // Stable Chrome's default browser ID has no profile suffix.
            shell_id.eq_ignore_ascii_case("Chrome") || shell_id.strip_prefix("Chrome.")
                .is_some_and(|suffix| suffix.len() >= 8 && !suffix.contains('.') && suffix.chars().all(|c| c.is_ascii_alphanumeric()))
        } else {
            shell_id.to_ascii_lowercase().ends_with(&suffix_for(&profile.directory).to_ascii_lowercase())
        }
    });
    let matched = matches.next()?.clone();
    matches.next().is_none().then_some(matched)
}

#[derive(Clone, Debug, Default)]
pub struct Window {
    pub id: WindowId,
    pub pid: u32,
    pub thread: u32,
    pub process_started: u64,
    pub desktop: Desktop,
    pub title: String,
    pub exe: String,
    pub arguments: String,
    pub args_known: bool,
    pub class: String,
    pub frame: Bounds,
    pub normal: Bounds,
    pub monitor: Bounds,
    pub work: Bounds,
    pub dpi: u32,
    pub eligible: bool,
    pub current: bool,
    pub visible: bool,
    pub fullscreen: bool,
    pub app_id: String,
    pub profile: Option<Profile>,
    pub profile_choices: Vec<Profile>,
    pub browser_data: PathBuf,
    pub launch_args: Vec<String>,
}
impl Window {
    pub fn app(&self) -> &str { self.exe.rsplit(['\\', '/']).next().unwrap_or("") }
    pub fn chrome(&self) -> bool { self.app().eq_ignore_ascii_case("chrome.exe") }
    pub fn app_label(&self) -> String {
        if self.chrome() {
            return self.profile.as_ref().map(|profile| format!("Chrome · {}", profile.label)).unwrap_or_else(|| "Chrome".into());
        }
        let stem = self.app().strip_suffix(".exe").or_else(|| self.app().strip_suffix(".EXE")).unwrap_or(self.app());
        if stem.eq_ignore_ascii_case("explorer") { "Explorer".into() } else { stem.to_owned() }
    }
    pub fn key(&self) -> Option<String> {
        if self.chrome() { return self.profile.as_ref().map(Profile::key); }
        if self.exe.is_empty() || !Path::new(&self.exe).is_absolute() { return None; }
        Some(format!("exe:{}", normalized_path(&self.exe)))
    }
}

pub fn identity_exe_name(identity: &str) -> Option<&str> {
    let path = identity.strip_prefix("exe:")?;
    let file = path.rsplit(['\\', '/']).next().unwrap_or("");
    (!file.is_empty()).then_some(file)
}

pub fn truncate_tab_title(text: &str, max_chars: u16) -> String {
    let limit = max_chars as usize;
    if limit == 0 { return text.to_owned(); }
    let mut chars = text.chars();
    let _: String = chars.by_ref().take(limit).collect();
    if chars.next().is_none() { return text.to_owned(); }
    if limit <= 1 { return "…".into(); }
    let clipped: String = text.chars().take(limit - 1).collect();
    format!("{}…", clipped.trim_end())
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum MemberMatch {
    /// Matches exact path/identity first, then falls back to the executable name across updates.
    #[default]
    Smart,
    /// Matches only the exact saved executable path or browser profile.
    Location,
    /// Matches any window whose executable file name matches the saved application.
    AppName,
}
impl MemberMatch {
    pub const ALL: [Self; 3] = [Self::Smart, Self::AppName, Self::Location];
    pub fn is_default(&self) -> bool { *self == Self::Smart }
    pub fn label(self) -> &'static str {
        match self {
            Self::Smart => "Smart (path or update)",
            Self::AppName => "App name",
            Self::Location => "Exact path",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum MemberLabel {
    /// Uses custom name when set, otherwise the live window title / location.
    #[default]
    Smart,
    /// Shows the clean application name (e.g. ChatGPT).
    AppName,
    /// Shows the live window title or folder location.
    LocationOrTitle,
    /// Combines application/custom name and live window title when distinct.
    AppAndTitle,
}
impl MemberLabel {
    pub const ALL: [Self; 4] = [Self::Smart, Self::AppName, Self::LocationOrTitle, Self::AppAndTitle];
    pub fn is_default(&self) -> bool { *self == Self::Smart }
    pub fn label(self) -> &'static str {
        match self {
            Self::Smart => "Smart (custom / title)",
            Self::AppName => "App name",
            Self::LocationOrTitle => "Window title / location",
            Self::AppAndTitle => "Smart (app + title)",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Sort { #[default] Manual, Created, Joined, Application, Title, Inclusion }
impl Sort {
    pub const ALL: [Self; 6] = [Self::Manual, Self::Created, Self::Joined, Self::Application, Self::Title, Self::Inclusion];
    pub fn label(self) -> &'static str {
        match self { Self::Manual => "Manual order", Self::Created => "Window opening order", Self::Joined => "Group joining order",
            Self::Application => "Application", Self::Title => "Tab title", Self::Inclusion => "Inclusion rules" }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedMember {
    pub identity: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub by_executable: bool,
    #[serde(default, skip_serializing_if = "MemberMatch::is_default")]
    pub match_mode: MemberMatch,
    #[serde(default, skip_serializing_if = "MemberLabel::is_default")]
    pub label_mode: MemberLabel,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub window: WindowId,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pid: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub process_started: u64,
    pub title: String,
    pub name: Option<String>,
}
fn is_zero<T: Default + PartialEq>(value: &T) -> bool { *value == T::default() }

impl SavedMember {
    pub fn matches_app_update(&self, window: &Window) -> bool {
        !window.chrome() && self.match_mode != MemberMatch::Location
            && identity_exe_name(&self.identity).is_some_and(|exe| window.app().eq_ignore_ascii_case(exe))
    }
    pub fn display_title(&self, window: &Window) -> String {
        let custom = self.name.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let app = window.app_label();
        let title = window.title.trim();
        match self.label_mode {
            MemberLabel::Smart => custom.map(str::to_owned).unwrap_or_else(|| if !title.is_empty() { title.to_owned() } else { app }),
            MemberLabel::AppName => app,
            MemberLabel::LocationOrTitle => if !title.is_empty() { title.to_owned() } else { custom.map(str::to_owned).unwrap_or(app) },
            MemberLabel::AppAndTitle => {
                let base = custom.unwrap_or(&app);
                if title.is_empty() || title.eq_ignore_ascii_case(base) || title.to_ascii_lowercase().contains(&base.to_ascii_lowercase()) {
                    if title.is_empty() { base.to_owned() } else if custom.is_some() { format!("{base} · {title}") } else { title.to_owned() }
                } else {
                    format!("{base} · {title}")
                }
            }
        }
    }
    pub fn unbind(&mut self) {
        self.window = 0;
        self.pid = 0;
        self.process_started = 0;
    }
    pub fn is_window(&self, window: &Window) -> bool {
        self.window == window.id && self.pid == window.pid && self.process_started == window.process_started
    }
    pub fn bind(&mut self, window: &Window) {
        self.window = window.id;
        self.pid = window.pid;
        self.process_started = window.process_started;
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedOrderItem {
    /// Window identity key (e.g. Chrome profile key) or document key (`exe:...|title:...`).
    pub key: String,
    /// Display label saved for this profile or recurring window/file.
    pub label: String,
    /// Optional case-insensitive title substring for multi-document apps such as Excel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub match_title: Option<String>,
}
impl SavedOrderItem {
    pub fn matches(&self, window: &Window) -> bool {
        if let Some(needle) = self.match_title.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
            let needle = needle.to_ascii_lowercase();
            let exe_ok = self.key.strip_prefix("exe:")
                .and_then(|rest| rest.split("|title:").next())
                .is_none_or(|exe| {
                    let win_exe = normalized_path(&window.exe);
                    win_exe == exe || identity_exe_name(&format!("exe:{exe}"))
                        .is_some_and(|name| window.app().eq_ignore_ascii_case(name))
                });
            exe_ok && window.title.to_lowercase().contains(&needle)
        } else {
            window.key().as_deref() == Some(self.key.as_str())
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedGroup {
    pub id: GroupId,
    pub name: String,
    pub enabled: bool,
    pub rules: Vec<Rule>,
    pub members: Option<Vec<SavedMember>>,
    #[serde(skip_serializing_if = "is_zero")]
    pub include_rules_with_members: bool,
    pub member_names: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub priority_order: Vec<SavedOrderItem>,
    pub use_legacy_names: bool,
    pub position: Option<Bounds>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab_bar_mode: Option<Mode>,
    pub sort: Sort,
    pub descending: bool,
}
impl Default for SavedGroup {
    fn default() -> Self {
        Self { id: 0, name: "New group".into(), enabled: true, rules: Vec::new(), members: None, include_rules_with_members: false,
            member_names: BTreeMap::new(), priority_order: Vec::new(), use_legacy_names: true, position: None, tab_bar_mode: None,
            sort: Sort::Inclusion, descending: false }
    }
}
impl SavedGroup {
    pub fn rule_index(&self, window: &Window) -> Option<usize> {
        if !self.enabled { return None; }
        let members = self.members.as_deref().unwrap_or_default();
        members.iter().position(|member| member.is_window(window))
            .or_else(|| self.inclusion_rules().iter().position(|rule| rule.matches(window))
                .map(|index| members.len() + index))
    }

    pub fn priority_index(&self, window: &Window) -> Option<usize> {
        self.priority_order.iter().position(|item| item.matches(window))
    }

    pub fn inclusion_rules(&self) -> &[Rule] {
        if self.members.is_none() || self.include_rules_with_members { &self.rules } else { &[] }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Behavior {
    pub show_single_windows: bool,
    pub hide_single: bool, pub hide_edge: bool, pub adjacent: bool, pub tooltips: bool, pub preview: bool,
    pub reorder: bool, pub double_rename: bool, pub middle_close: bool, pub file_activate: bool,
}
impl Default for Behavior {
    fn default() -> Self {
        Self { show_single_windows: false, hide_single: true, hide_edge: true, adjacent: true, tooltips: true, preview: true,
            reorder: true, double_rename: true, middle_close: true, file_activate: true }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub max_width: u16,
    #[serde(default)]
    pub max_title_chars: u16,
    pub icons: bool, pub colors: Colors, pub custom: [u8; 3], pub custom_inactive: [u8; 3],
    pub active: u8, pub inactive: u8, pub hover: u8, pub drag_tab: u8,
    pub drag_opacity: u8, pub drag_size: u16, pub new_button: bool, pub hide_mixed_add: bool,
    pub hide_single_add: bool, pub close_button: bool,
}
impl Default for Appearance {
    fn default() -> Self {
        Self { max_width: 200, max_title_chars: 0, icons: true, colors: Colors::PerApp, custom: [255, 140, 0], custom_inactive: [255; 3],
            active: 245, inactive: 220, hover: 255, drag_tab: 255, drag_opacity: 128, drag_size: 300,
            new_button: true, hide_mixed_add: true, hide_single_add: false, close_button: false }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Previous, Next, First, Last, Rename, New, AddUngrouped, AddAll, Close, CloseOther, CloseAll,
    CloseApplication, Left, Right, Detach, DetachAll, Extract, Split, SortManual, SortCreated,
    SortJoined, SortApplication, SortTitle, SortRules, Ascending, Descending, Restore, RestoreAll, GroupWith,
}
pub const SHORTCUTS: &[(Action, &str, &str)] = &[
    (Action::Previous,"Previous tab","Ctrl+Win+PgUp"), (Action::Next,"Next tab","Ctrl+Win+PgDown"),
    (Action::First,"First tab","Ctrl+Win+Home"), (Action::Last,"Last tab","Ctrl+Win+End"),
    (Action::Rename,"Rename tab","Win+F2"), (Action::New,"New tab","Ctrl+Win+T"),
    (Action::AddUngrouped,"Add ungrouped windows of this app","Ctrl+Win+Plus"),
    (Action::AddAll,"Add all windows of this app","Ctrl+Win+Shift+Plus"),
    (Action::Close,"Close tab","Ctrl+Win+W"), (Action::CloseOther,"Close other tabs","Ctrl+Win+Alt+W"),
    (Action::CloseAll,"Close group","Ctrl+Win+Shift+W"),
    (Action::CloseApplication,"Close this app’s tabs","Ctrl+Win+Shift+Alt+W"),
    (Action::Left,"Move tab left","Ctrl+Win+Alt+PgUp"), (Action::Right,"Move tab right","Ctrl+Win+Alt+PgDown"),
    (Action::Detach,"Detach tab","Ctrl+Win+Minus"), (Action::DetachAll,"Detach all tabs","Ctrl+Win+Shift+Minus"),
    (Action::Extract,"Extract this application","Ctrl+Win+Slash"), (Action::Split,"Split by application","Ctrl+Win+Shift+Slash"),
    (Action::SortManual,"Use manual order",""), (Action::SortCreated,"Sort by window opening",""),
    (Action::SortJoined,"Sort by group joining",""), (Action::SortApplication,"Sort by application",""),
    (Action::SortTitle,"Sort by tab title",""), (Action::SortRules,"Sort by inclusion rule",""),
    (Action::Ascending,"Sort ascending",""), (Action::Descending,"Sort descending",""),
    (Action::Restore,"Restore group position","Ctrl+Win+I"), (Action::RestoreAll,"Restore all group positions","Ctrl+Win+Shift+I"),
    (Action::GroupWith,"Group with another window","Ctrl+Win+G"),
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mode: Mode,
    pub alignment: TabAlignment,
    pub language: Language,
    pub behavior: Behavior,
    pub appearance: Appearance,
    pub allow: Vec<Rule>,
    pub deny: Vec<Rule>,
    pub groups: Vec<SavedGroup>,
    pub names: BTreeMap<String, String>,
    pub chrome_aliases: BTreeMap<String, Profile>,
    pub hotkeys: bool,
    pub shortcuts: Vec<String>,
    pub startup: bool,
    pub tray: bool,
    pub auto_update: bool,
    pub update_feed: String,
    pub update_checked: u64,
}
impl Default for Settings {
    fn default() -> Self {
        Self { mode: Mode::Adaptive, alignment: TabAlignment::Left, language: Language::English,
            behavior: Behavior::default(), appearance: Appearance::default(),
            allow: Vec::new(), deny: Vec::new(), groups: Vec::new(), names: BTreeMap::new(),
            chrome_aliases: BTreeMap::new(), hotkeys: true,
            shortcuts: SHORTCUTS.iter().map(|(_, _, shortcut)| (*shortcut).into()).collect(),
            startup: true, tray: true, auto_update: true, update_feed: String::new(), update_checked: 0 }
    }
}
impl Settings {
    pub fn next_group(&self) -> GroupId {
        let max = self.groups.iter().map(|group| group.id).max().unwrap_or(0);
        max.checked_add(1).unwrap_or_else(|| {
            (1..max).find(|id| self.groups.iter().all(|group| group.id != *id))
                .expect("available group ID")
        })
    }
    pub fn allowed(&self, window: &Window) -> bool {
        if self.allow.iter().any(|rule| rule.matches(window)) { return true; }
        window.eligible && !self.deny.iter().any(|rule| rule.matches(window))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_tab_title_limits_chars_cleanly() {
        assert_eq!(truncate_tab_title("Downloads - File Explorer", 0), "Downloads - File Explorer");
        assert_eq!(truncate_tab_title("Downloads", 12), "Downloads");
        assert_eq!(truncate_tab_title("Downloads - File Explorer", 10), "Downloads…");
        assert_eq!(truncate_tab_title("Downloads", 1), "…");
    }

    #[test]
    fn member_label_formats_custom_app_location_and_combined_titles() {
        let window = Window {
            exe: r"C:\Program Files\WindowsApps\OpenAI.ChatGPT_2.0\app\ChatGPT.exe".into(),
            title: "Project Plan".into(),
            ..Window::default()
        };
        let mut member = SavedMember {
            identity: window.key().unwrap(),
            name: Some("ChatGPT jjj".into()),
            title: "Project Plan".into(),
            ..SavedMember::default()
        };
        assert_eq!(member.display_title(&window), "ChatGPT jjj");
        member.label_mode = MemberLabel::AppName;
        assert_eq!(member.display_title(&window), "ChatGPT");
        member.label_mode = MemberLabel::LocationOrTitle;
        assert_eq!(member.display_title(&window), "Project Plan");
        member.label_mode = MemberLabel::AppAndTitle;
        assert_eq!(member.display_title(&window), "ChatGPT jjj · Project Plan");
        member.name = None;
        assert_eq!(member.display_title(&window), "ChatGPT · Project Plan");
    }

    #[test]
    fn member_match_detects_updated_exe_but_skips_location_and_chrome() {
        let old_exe = r"exe:c:\users\u\appdata\local\chatgpt\app-1.0\chatgpt.exe";
        let updated = Window {
            id: 10,
            exe: r"C:\Users\u\AppData\Local\ChatGPT\app-2.0\ChatGPT.exe".into(),
            eligible: true,
            ..Window::default()
        };
        let mut member = SavedMember { identity: old_exe.into(), ..SavedMember::default() };
        assert!(member.matches_app_update(&updated));
        member.match_mode = MemberMatch::Location;
        assert!(!member.matches_app_update(&updated));
    }

    #[test]
    fn saved_order_item_matches_chrome_profiles_and_excel_workbooks() {
        let profile = Profile { data: "data".into(), directory: "Profile 2".into(), label: "FaraVPs".into() };
        let chrome_item = SavedOrderItem {
            key: profile.key(),
            label: "FaraVPs".into(),
            match_title: None,
        };
        let chrome_win = Window {
            exe: r"C:\Program Files\Google\Chrome\Application\chrome.exe".into(),
            profile: Some(profile),
            title: "New Tab - Google Chrome".into(),
            ..Window::default()
        };
        let other_chrome = Window {
            profile: Some(Profile { data: "data".into(), directory: "Profile 3".into(), label: "Jose".into() }),
            ..chrome_win.clone()
        };
        assert!(chrome_item.matches(&chrome_win));
        assert!(!chrome_item.matches(&other_chrome));

        let excel_item = SavedOrderItem {
            key: r"exe:c:\program files\microsoft office\root\office16\excel.exe|title:budget.xlsx".into(),
            label: "Budget.xlsx".into(),
            match_title: Some("Budget.xlsx".into()),
        };
        let excel_win = Window {
            exe: r"C:\Program Files\Microsoft Office\root\Office16\EXCEL.EXE".into(),
            title: "Budget.xlsx - Excel".into(),
            ..Window::default()
        };
        let other_excel = Window {
            title: "Report.xlsx - Excel".into(),
            ..excel_win.clone()
        };
        assert!(excel_item.matches(&excel_win));
        assert!(!excel_item.matches(&other_excel));
    }
}
