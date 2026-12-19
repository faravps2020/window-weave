use crate::{model::*, platform as win};
use std::{collections::{BTreeMap, BTreeSet}, path::{Path, PathBuf}};

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum App {
    Explorer, XYplorer, WinRar, SevenZip, Word, Excel, PowerPoint, Acrobat,
    Chrome, Edge, Firefox, Brave, VsCode, Cursor, Kiro, Terminal, PowerShell,
    ChatGpt, Claude, Gemini, Antigravity, Craft, OpenCode,
}

impl App {
    const ALL: [Self; 23] = [
        Self::Explorer, Self::XYplorer, Self::WinRar, Self::SevenZip,
        Self::Word, Self::Excel, Self::PowerPoint, Self::Acrobat,
        Self::Chrome, Self::Edge, Self::Firefox, Self::Brave, Self::VsCode, Self::Cursor,
        Self::Kiro, Self::Terminal, Self::PowerShell, Self::ChatGpt, Self::Claude,
        Self::Gemini, Self::Antigravity, Self::Craft, Self::OpenCode,
    ];
    pub const OFFICE: [Self; 3] = [Self::Word, Self::Excel, Self::PowerPoint];
    pub const DEVELOPMENT: [Self; 5] = [Self::VsCode, Self::Cursor, Self::Kiro, Self::Terminal, Self::PowerShell];
    pub const AGENTS: [Self; 6] = [Self::ChatGpt, Self::Claude, Self::Gemini, Self::Antigravity, Self::Craft, Self::OpenCode];

    pub fn name(self) -> &'static str {
        match self {
            Self::Explorer => "File Explorer", Self::XYplorer => "XYplorer", Self::WinRar => "WinRAR",
            Self::SevenZip => "7-Zip", Self::Word => "Word", Self::Excel => "Excel",
            Self::PowerPoint => "PowerPoint", Self::Acrobat => "Adobe Acrobat Reader",
            Self::Chrome => "Chrome", Self::Edge => "Edge", Self::Firefox => "Firefox", Self::Brave => "Brave",
            Self::VsCode => "VS Code", Self::Cursor => "Cursor", Self::Kiro => "Kiro",
            Self::Terminal => "Windows Terminal", Self::PowerShell => "PowerShell",
            Self::ChatGpt => "ChatGPT", Self::Claude => "Claude", Self::Gemini => "Gemini",
            Self::Antigravity => "Antigravity", Self::Craft => "Craft Anything", Self::OpenCode => "OpenCode",
        }
    }

    fn images(self) -> &'static [&'static str] {
        match self {
            Self::Explorer => &["explorer.exe"], Self::XYplorer => &["xyplorer.exe"],
            Self::WinRar => &["winrar.exe"], Self::SevenZip => &["7zfm.exe", "7zg.exe"],
            Self::Word => &["winword.exe"], Self::Excel => &["excel.exe"], Self::PowerPoint => &["powerpnt.exe"],
            Self::Acrobat => &["acrord32.exe"], Self::Chrome => &["chrome.exe"], Self::Edge => &["msedge.exe"],
            Self::Firefox => &["firefox.exe"], Self::Brave => &["brave.exe"],
            Self::VsCode => &["code.exe", "code - insiders.exe"], Self::Cursor => &["cursor.exe"],
            Self::Kiro => &["kiro.exe"], Self::Terminal => &["windowsterminal.exe", "wt.exe"],
            Self::PowerShell => &["powershell.exe", "powershell_ise.exe", "pwsh.exe"],
            Self::ChatGpt => &["chatgpt.exe"], Self::Claude => &["claude.exe"],
            Self::Gemini => &["gemini.exe"], Self::Antigravity => &["antigravity.exe"],
            Self::Craft => &["craft-anything.exe", "craftanything.exe", "craft anything.exe"],
            Self::OpenCode => &["opencode-desktop.exe", "opencode.exe"],
        }
    }

    fn shell_name(self, label: &str) -> bool {
        let aliases: &[&str] = match self {
            Self::SevenZip => &["7-Zip File Manager"],
            Self::Word => &["Microsoft Word", "Word 2016"],
            Self::Excel => &["Microsoft Excel", "Excel 2016"],
            Self::PowerPoint => &["Microsoft PowerPoint", "PowerPoint 2016"],
            Self::Acrobat => &["Adobe Acrobat Reader DC", "Acrobat Reader", "Adobe Reader"],
            Self::Chrome => &["Google Chrome"],
            Self::Edge => &["Microsoft Edge"],
            Self::Brave => &["Brave Browser"],
            Self::VsCode => &["Visual Studio Code", "Visual Studio Code - Insiders"],
            Self::Terminal => &["Terminal", "Terminal Preview", "Windows Terminal Preview"],
            Self::PowerShell => &["Windows PowerShell", "PowerShell 7", "Windows PowerShell ISE"],
            Self::OpenCode => &["OpenCode Desktop"],
            _ => &[],
        };
        std::iter::once(self.name()).chain(aliases.iter().copied()).any(|name| label.eq_ignore_ascii_case(name))
    }

    fn locations(self) -> &'static [&'static str] {
        match self {
            Self::Explorer => &["explorer.exe"],
            Self::XYplorer => &["XYplorer/XYplorer.exe"],
            Self::WinRar => &["WinRAR/WinRAR.exe"],
            Self::SevenZip => &["7-Zip/7zFM.exe"],
            Self::Word => &["Microsoft Office/root/Office16/WINWORD.EXE", "Microsoft Office/Office16/WINWORD.EXE"],
            Self::Excel => &["Microsoft Office/root/Office16/EXCEL.EXE", "Microsoft Office/Office16/EXCEL.EXE"],
            Self::PowerPoint => &["Microsoft Office/root/Office16/POWERPNT.EXE", "Microsoft Office/Office16/POWERPNT.EXE"],
            Self::Acrobat => &["Adobe/Acrobat Reader DC/Reader/AcroRd32.exe"],
            Self::Chrome => &["Google/Chrome/Application/chrome.exe"],
            Self::Edge => &["Microsoft/Edge/Application/msedge.exe"],
            Self::Firefox => &["Mozilla Firefox/firefox.exe"],
            Self::Brave => &["BraveSoftware/Brave-Browser/Application/brave.exe"],
            Self::VsCode => &["Microsoft VS Code/Code.exe", "Programs/Microsoft VS Code/Code.exe"],
            Self::Cursor => &["Cursor/Cursor.exe", "Programs/cursor/Cursor.exe"],
            Self::Kiro => &["Kiro/Kiro.exe", "Programs/Kiro/Kiro.exe"],
            Self::Terminal => &["Microsoft/WindowsApps/wt.exe"],
            Self::PowerShell => &["System32/WindowsPowerShell/v1.0/powershell.exe", "PowerShell/7/pwsh.exe"],
            Self::Claude => &["Programs/Claude/Claude.exe", "AnthropicClaude/claude.exe"],
            Self::Antigravity => &["Antigravity/Antigravity.exe", "Programs/Antigravity/Antigravity.exe"],
            Self::Craft => &["Programs/Craft Anything/Craft Anything.exe", "Programs/craft-anything/craft-anything.exe"],
            Self::OpenCode => &["Programs/OpenCode/OpenCode.exe", "Programs/OpenCode/opencode-desktop.exe"],
            Self::ChatGpt | Self::Gemini => &[],
        }
    }

    fn browser(self) -> bool { matches!(self, Self::Chrome | Self::Edge | Self::Brave) }

    fn matches_image(self, path: &str) -> bool {
        let filename = path.rsplit(['\\', '/']).next().unwrap_or_default();
        self.images().iter().any(|image| filename.eq_ignore_ascii_case(image))
    }
}

pub struct FoundApp {
    pub app: App,
    pub detected: bool,
    pub profiles: Vec<Profile>,
    pub rules: Vec<Rule>,
    paths: BTreeSet<String>,
    shell_ids: BTreeSet<String>,
}

impl FoundApp {
    fn matches_application(&self, window: &Window) -> bool {
        self.shell_ids.contains(&window.app_id.to_lowercase()) ||
            self.app.matches_image(&window.exe) &&
            (self.app != App::Explorer || matches!(window.class.as_str(), "CabinetWClass" | "ExploreWClass")) &&
            (!self.app.browser() || !window.app_id.to_ascii_lowercase().contains("_crx_"))
    }

    pub fn includes(&self, window: &Window) -> bool {
        self.matches_application(window) || self.rules.iter().any(|rule| rule.matches(window))
    }

    pub fn listed_in(&self, group: &SavedGroup, windows: &[Window]) -> bool {
        if group.members.iter().flatten().any(|member| {
            if self.app == App::Chrome {
                member.identity.starts_with("chrome:")
            } else {
                member.identity.strip_prefix("exe:").is_some_and(|path| self.app.matches_image(path))
            }
        }) {
            return true;
        }
        group.inclusion_rules().iter().any(|rule| {
            if rule.process.operator == Operator::Equal && self.app.matches_image(&rule.process.value) ||
                self.app == App::Chrome && rule.identity.as_ref().is_some_and(|id| id.starts_with("chrome:")) {
                return true;
            }
            // Count a disabled rule as an assignment the user may re-enable.
            let mut enabled = rule.clone();
            enabled.enabled = true;
            let matches = |window: &Window| enabled.matches(window);
            windows.iter().filter(|window| self.includes(window)).any(matches) ||
                self.probes(rule).any(|window| matches(&window))
        })
    }

    fn probes<'a>(&'a self, rule: &'a Rule) -> impl Iterator<Item = Window> + 'a {
        let rule_path = &rule.process.value;
        let rule_path = (rule.process.operator == Operator::Equal && self.app.matches_image(rule_path))
            .then_some(rule_path.as_str());
        let class = if self.app == App::Explorer { "CabinetWClass" } else { "" };
        let exe_probes = self.paths.iter().map(String::as_str).chain(self.app.images().iter().copied())
            .chain(rule_path).flat_map(move |exe| {
                std::iter::once(None).chain(self.profiles.iter().map(Some)).map(move |profile| Window {
                    exe: exe.into(), class: class.into(), profile: profile.cloned(), ..Window::default()
                })
            });
        let shell_probes = self.shell_ids.iter().map(|app_id| Window { app_id: app_id.clone(), ..Window::default() });
        exe_probes.chain(shell_probes)
    }
}

pub type Discovery = BTreeMap<App, FoundApp>;

pub fn discover(windows: &[Window], saved_profiles: Vec<Profile>) -> Discovery {
    let roots: Vec<_> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "LOCALAPPDATA", "SystemRoot"]
        .into_iter().filter_map(std::env::var_os).map(PathBuf::from).collect();
    let shell = win::installed_shell_apps();
    App::ALL.into_iter().map(|app| {
        let shell_matches: Vec<_> = shell.iter().filter(|(name, _)| app.shell_name(name)).collect();
        let shell_ids = shell_matches.iter().filter(|(_, id)| !id.is_empty())
            .map(|(_, id)| id.to_lowercase()).collect();
        let mut found = FoundApp { app, detected: false, profiles: Vec::new(), rules: Vec::new(), paths: BTreeSet::new(), shell_ids };
        let registered = app.images().iter().flat_map(|exe| win::registered_executable(exe));
        let common = roots.iter().flat_map(|root| app.locations().iter().map(move |relative| root.join(relative)))
            .filter(|path| path.is_file());
        found.paths.extend(registered.chain(common).map(|path| path.to_string_lossy().into_owned()));
        let open: Vec<_> = windows.iter().filter(|window| found.matches_application(window)).collect();
        found.detected = !open.is_empty() || !found.paths.is_empty() || !shell_matches.is_empty();
        found.paths.extend(open.iter().map(|window| window.exe.clone())
            .filter(|path| Path::new(path).is_absolute() && app.matches_image(path)));
        if app == App::Chrome {
            let profiles: BTreeMap<_, _> = saved_profiles.iter().cloned().chain(win::default_chrome_profiles())
                .chain(open.iter().flat_map(|window| window.profile_choices.iter().chain(window.profile.iter())).cloned())
                .map(|profile| (profile.key(), profile)).collect();
            found.profiles = profiles.into_values().collect();
        }
        found.rules = application_rules(app, &found.profiles, &found.shell_ids);
        (app, found)
    }).collect()
}

fn application_rules(app: App, profiles: &[Profile], shell_ids: &BTreeSet<String>) -> Vec<Rule> {
    let eq = |value: &str| Field { value: value.into(), operator: Operator::Equal };
    let rule = |exe| Rule { name: app.name().into(), process: eq(exe), ..Rule::default() };
    if app == App::Explorer {
        return ["CabinetWClass", "ExploreWClass"].into_iter().map(|class| Rule {
            class: eq(class), ..rule("explorer.exe")
        }).collect();
    }
    let exclude_web_apps = || Field { value: "_crx_".into(), operator: Operator::NotContains };
    if app == App::Chrome && !profiles.is_empty() {
        return profiles.iter().map(|profile| Rule {
            name: format!("Chrome · {}", profile.label),
            identity: Some(profile.key()), app_id: exclude_web_apps(), ..rule("chrome.exe")
        }).collect();
    }
    let mut rules: Vec<_> = app.images().iter().map(|exe| {
        let mut rule = rule(exe);
        if app.browser() { rule.app_id = exclude_web_apps(); }
        rule
    }).collect();
    if !app.browser() {
        rules.extend(shell_ids.iter().map(|id| Rule {
            name: app.name().into(), app_id: eq(id), ..Rule::default()
        }));
    }
    rules
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Proposal {
    Single(App), Office, Development, Agents, AgentHarness(GroupId),
}

impl Proposal {
    pub fn title(self) -> &'static str {
        match self {
            Self::Single(app) => app.name(), Self::Office => "Office", Self::Development => "Development tools",
            Self::Agents => "AI Agents", Self::AgentHarness(_) => "Add to Agent Harness",
        }
    }
    pub fn apps(&self) -> &[App] {
        match self {
            Self::Single(app) => std::slice::from_ref(app), Self::Office => &App::OFFICE,
            Self::Development => &App::DEVELOPMENT, Self::Agents | Self::AgentHarness(_) => &App::AGENTS,
        }
    }
    pub fn destination(self) -> Option<GroupId> {
        match self {
            Self::AgentHarness(id) => Some(id),
            _ => None,
        }
    }
}

pub fn is_agent_harness(group: &SavedGroup) -> bool {
    group.name.trim().eq_ignore_ascii_case("Agent Harness")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_rules_only_match_folder_windows() {
        let rules = application_rules(App::Explorer, &[], &BTreeSet::new());
        let mut window = Window { exe: r"C:\Windows\explorer.exe".into(), ..Window::default() };
        for class in ["CabinetWClass", "ExploreWClass", "Shell_TrayWnd", "Progman", "WorkerW"] {
            window.class = class.into();
            assert_eq!(rules.iter().any(|rule| rule.matches(&window)), matches!(class, "CabinetWClass" | "ExploreWClass"));
        }
    }

    #[test]
    fn chrome_rules_keep_profile_keys_and_leave_installed_web_apps_available() {
        let profile = Profile {
            data: r"C:\Profiles\Chrome\User Data".into(), directory: "Profile 3".into(), label: "Ai Dev".into(),
        };
        let rules = application_rules(App::Chrome, std::slice::from_ref(&profile), &BTreeSet::new());
        let mut window = Window { exe: r"C:\Apps\chrome.exe".into(), profile: Some(profile.clone()), ..Window::default() };
        assert_eq!(rules[0].identity.as_deref(), Some(profile.key().as_str()));
        assert!(rules[0].matches(&window));
        window.app_id = "Chrome._crx_gemini".into();
        assert!(!rules[0].matches(&window));
        let ids = [window.app_id.to_lowercase()].into();
        assert!(application_rules(App::Gemini, &[], &ids).iter().any(|rule| rule.matches(&window)));
        window.profile = None;
        window.app_id.clear();
        assert!(!rules[0].matches(&window));
    }

    #[test]
    fn application_rules_round_trip_with_existing_agent_harness_members() {
        let mut saved = SavedGroup {
            id: 7, name: "Agent Harness".into(), members: Some(vec![
                SavedMember { identity: r"exe:c:\apps\kiro.exe".into(), by_executable: false,
                    name: Some("My Kiro tab".into()), title: "Kiro".into(), ..SavedMember::default() },
            ]),
            rules: application_rules(App::ChatGpt, &[], &BTreeSet::new()), ..SavedGroup::default()
        };
        let window = Window { id: 42, exe: r"C:\Apps\ChatGPT.exe".into(), ..Window::default() };
        assert_eq!(saved.rule_index(&window), None);
        saved.include_rules_with_members = true;
        let json = serde_json::to_string(&saved).unwrap();
        let reopened: SavedGroup = serde_json::from_str(&json).unwrap();
        assert_eq!(reopened.rule_index(&window), Some(1));
        assert_eq!(reopened.members.as_ref().unwrap()[0].name.as_deref(), Some("My Kiro tab"));
    }
}
