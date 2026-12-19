use crate::model::*;
use std::{path::{Path,PathBuf}, time::{SystemTime,UNIX_EPOCH}};

fn sample_dir(purpose: &str) -> PathBuf {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis();
    let dir = std::env::current_dir().unwrap().join("target").join("acceptance")
        .join(format!("{purpose}-{}-{stamp}",std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn chrome_identity_uses_both_directories_and_rejects_collisions() {
    let data = sample_dir("chrome-identity").join("User Data");
    std::fs::create_dir_all(&data).unwrap();
    let mut cache = serde_json::Map::new();
    for index in 1..=4 { cache.insert(format!("Profile {index}"),serde_json::json!({"name":format!("Persona {index}")})); }
    std::fs::write(data.join("Local State"),serde_json::json!({"profile":{"info_cache":cache}}).to_string()).unwrap();
    let profiles = chrome_profiles(&data);
    assert_eq!(profiles.len(),4);
    let mut settings = Settings::default();
    let data_name = data.file_name().unwrap().to_string_lossy().replace(' ',"");
    for round in 1..=2 {
        for index in 1..=4 {
            let app_id = format!("Chrome.{data_name}.Profile{index}");
            let profile = chrome_profile_from_id(&data, Path::new("unrelated"),&app_id,&profiles).unwrap();
            assert_eq!(profile.directory,format!("Profile {index}"));
            settings.names.insert(profile.key(),format!("Handle {index} / revision {round}"));
        }
    }
    let restored: Settings = serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
    for index in (1..=4).rev() {
        let app_id = format!("Chrome.{data_name}.Profile{index}");
        let profile = chrome_profile_from_id(&data,Path::new("unrelated"),&app_id,&profiles).unwrap();
        assert_eq!(restored.names[&profile.key()],format!("Handle {index} / revision 2"));
        let different = Profile { data: format!("{} alternate",profile.data), ..profile.clone() };
        assert_ne!(profile.key(),different.key());
    }
    assert!(chrome_profile_from_id(&data,Path::new("unrelated"),"Chrome",&profiles).is_none());
    let collision = vec![profiles[0].clone(), Profile { directory: "Profile1".into(), ..profiles[0].clone() }];
    assert!(chrome_profile_from_id(&data,Path::new("unrelated"),"Chrome.UserData.Profile1",&collision).is_none());
}

#[test]
fn matching_supports_four_fields_and_ten_comparisons() {
    let cases = [
        (Operator::Equal,"alpha beta"),(Operator::Starts,"ALPHA"),(Operator::Ends,"beta"),
        (Operator::Contains,"ha b"),(Operator::Regex,r"^ALPHA\s+beta$"),
        (Operator::NotEqual,"gamma"),(Operator::NotStarts,"beta"),(Operator::NotEnds,"alpha"),
        (Operator::NotContains,"gamma"),(Operator::NotRegex,r"gamma$"),
    ];
    for (operator,value) in cases {
        assert!(Field { operator,value:value.into() }.matches("Alpha Beta"),"{operator:?}");
    }
    assert!(!Field { operator:Operator::NotRegex,value:"[".into() }.matches("Alpha Beta"));
    let mut window = Window { exe:r"C:\A\tool.exe".into(), title:"Document 1".into(),
        class:"AppFrame".into(),arguments:"--workspace fixtures".into(), args_known:true,eligible:true,..Window::default() };
    let mut rule = Rule::application(&window);
    rule.arguments = Field { operator:Operator::Contains,value:"fixtures".into() };
    rule.title = Field { operator:Operator::Starts,value:"Document".into() };
    rule.class = Field { operator:Operator::Equal,value:"appframe".into() };
    assert!(rule.matches(&window));
    window.args_known=false;
    assert!(!rule.matches(&window));
    window.args_known=true;
    window.exe=r"C:\B\tool.exe".into();
    assert!(!rule.matches(&window));
}


#[test]
fn exceptions_allow_wins_and_empty_rules_are_inert() {
    let notepad = Window { exe: r"C:\Windows\notepad.exe".into(), eligible: true, ..Window::default() };
    let explorer = Window { exe: r"C:\Windows\explorer.exe".into(), eligible: true, ..Window::default() };
    let settings = &mut Settings::default();
    settings.deny.push(Rule::default());
    assert!(settings.allowed(&notepad));
    let matching = Rule {
        process: Field { operator: Operator::Equal, value: "notepad.exe".into() }, ..Rule::default()
    };
    settings.deny.push(matching.clone());
    settings.allow.push(Rule::default());
    assert!(!settings.allowed(&notepad));
    assert!(settings.allowed(&explorer));
    settings.allow.push(matching);
    assert!(settings.allowed(&notepad));
    settings.allow[1].enabled = false;
    assert!(!settings.allowed(&notepad));
}

#[cfg(windows)]
#[test]
fn settings_backup_preserves_preferences_and_stable_identity() {
    let directory = sample_dir("settings-backup");
    let file = directory.join("backup.json");
    let profile = Profile {
        data: directory.join("User Data").to_string_lossy().into_owned(),
        directory: "Profile 1".into(),
        label: "Trader".into(),
    };
    let identity = profile.key();
    let rule = Rule {
        process: Field { operator: Operator::Ends, value: "chrome.exe".into() },
        identity: Some(identity.clone()),
        ..Rule::default()
    };
    let mut settings = Settings {
        mode: Mode::Reserved,
        allow: vec![rule.clone()],
        deny: vec![Rule { enabled: false, ..Rule::default() }],
        ..Settings::default()
    };
    settings.behavior.middle_close = false;
    settings.chrome_aliases.insert("chrome.user-data.profile1".into(), profile);
    settings.names.insert(identity.clone(), "Trader".into());
    settings.shortcuts[1] = "Ctrl+Win+Alt+PgDown".into();
    settings.groups = vec![
        SavedGroup { id: 1, rules: vec![rule], member_names: [(identity.clone(), "FaraVPs".into())].into(), ..SavedGroup::default() },
        SavedGroup {
            id: 2,
            members: Some(vec![SavedMember {
                identity, by_executable: false, name: Some("Trader".into()), title: "New Tab".into(), window: 17, pid: 21, process_started: 3, ..SavedMember::default()
            }]),
            ..SavedGroup::default()
        },
    ];
    crate::backup::export(&file, &settings).unwrap();
    let duplicate = crate::backup::export(&file, &settings).unwrap();
    assert_eq!(duplicate, directory.join("backup_2.json"));
    let imported = crate::backup::import(&file).unwrap();
    settings.groups[1].members.as_mut().unwrap()[0].unbind();
    assert_eq!(serde_json::to_value(imported).unwrap(), serde_json::to_value(settings).unwrap());

    let mut incomplete: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    incomplete["settings"].as_object_mut().unwrap().remove("groups");
    std::fs::write(&file, serde_json::to_vec(&incomplete).unwrap()).unwrap();
    assert!(crate::backup::import(&file).is_err());
}

#[test]
fn saved_groups_inherit_tab_bar_mode_and_preserve_overrides_in_backups() {
    let previous: Settings = serde_json::from_str(r#"{"mode":"Reserved","groups":[{"id":3,"name":"Agent Harness"}]}"#).unwrap();
    assert_eq!(previous.mode, Mode::Reserved);
    assert_eq!(previous.groups[0].tab_bar_mode, None);

    let directory = sample_dir("tab-mode-backup");
    let backup = directory.join("backup.json");
    let mut settings = previous;
    for mode in Mode::ALL.map(Some).into_iter().chain([None]) {
        settings.groups[0].tab_bar_mode = mode;
        let exported = crate::backup::export(&backup, &settings).unwrap();
        assert_eq!(crate::backup::import(&exported).unwrap().groups[0].tab_bar_mode, mode);
    }
}

#[cfg(windows)]
mod desktop {
    use super::*;
    use crate::{backup, manager::Manager, platform as win};
    use std::{process::{Child, Command}, thread::sleep, time::{Duration,Instant}};

    fn wait<T>(label: &str, mut probe: impl FnMut() -> Option<T>) -> T {
        let timeout=Instant::now()+Duration::from_secs(30);
        loop {
            win::test_pump();
            if let Some(result)=probe() { return result; }
            assert!(Instant::now()<timeout,"Timed out while waiting for {label}");
            sleep(Duration::from_millis(100));
        }
    }

    struct Cleanup(Vec<WindowId>);
    impl Drop for Cleanup {
        fn drop(&mut self) { for id in self.0.drain(..) { if win::alive(id) { win::close(id); } } }
    }

    fn fixture_windows(manager: &mut Manager, marker: &str) -> Vec<Window> {
        wait("the two fixture windows",|| {
            manager.tick(false);
            let list: Vec<_>=manager.windows().into_iter().filter(|window| window.title.contains(marker)).collect();
            (list.len()==2).then_some(list)
        })
    }

    #[test]
    #[ignore = "opens two Windows applications on the interactive desktop"]
    fn mixed_app_group_rejoins_after_closing_and_reopening() {
        let directory = sample_dir("mixed");
        let marker = directory.file_name().unwrap().to_string_lossy();
        let document = directory.join(format!("{marker}.txt"));
        let picture = directory.join(format!("{marker}.png"));
        std::fs::write(&document, b"Window Weave acceptance fixture").unwrap();
        image::save_buffer(
            &picture,
            &[141, 233, 208, 255],
            1,
            1,
            image::ColorType::Rgba8,
        )
        .unwrap();
        let launch = || {
            Command::new("notepad.exe").arg(&document).spawn().unwrap();
            if let Err(error) = Command::new("mspaint.exe").arg(&picture).spawn() {
                eprintln!("Paint fixture could not open ({error}). Using a PowerShell window.");
                Command::new("powershell.exe")
                    .args([
                        "-NoProfile",
                        "-NonInteractive",
                        "-Command",
                        concat!(
                            "Add-Type -AssemblyName System.Windows.Forms; ",
                            "$form = New-Object System.Windows.Forms.Form; ",
                            "$form.Text = $env:WINDOW_WEAVE_TEST_WINDOW_TITLE; ",
                            "[void]$form.ShowDialog()",
                        ),
                    ])
                    .env("WINDOW_WEAVE_TEST_WINDOW_TITLE", &*marker)
                    .spawn()
                    .expect("open the PowerShell fixture window");
            }
        };
        let config = directory.join("settings.json");
        let mut manager = Manager::new(config.clone());
        let fixture_rule = Rule {
            title: Field { operator: Operator::Contains, value: marker.to_string() },
            ..Rule::default()
        };
        manager.settings.allow.push(fixture_rule.clone());
        manager.settings.deny.push(Rule {
            process: Field { operator: Operator::Regex, value: ".*".into() },
            ..Rule::default()
        });
        manager.settings.tray = false;
        manager.settings.hotkeys = false;
        manager.apply_settings();
        launch();
        let first = fixture_windows(&mut manager, &marker);
        assert_ne!(
            normalized_path(&first[0].exe),
            normalized_path(&first[1].exe)
        );
        let mut cleanup = Cleanup(first.iter().map(|window| window.id).collect());
        for (id, name) in [(1, "First match"), (2, "Second match")] {
            manager.settings.groups.push(SavedGroup {
                id, name: name.into(), rules: vec![fixture_rule.clone()], ..SavedGroup::default()
            });
        }
        manager.apply_settings();
        for expected in ["First match", "Second match"] {
            wait(expected, || {
                manager.tick(false);
                cleanup.0.iter().all(|id| manager.group_label(*id) == Some(expected)).then_some(())
            });
            manager.settings.groups.swap(0, 1);
            manager.apply_settings();
        }
        manager.settings.groups.clear();
        manager.apply_settings();
        manager.make_persistent(&cleanup.0, "Agent Harnesses".into(), true).expect("saved group");
        wait("both original windows to share the saved group", || {
            manager.tick(false);
            cleanup
                .0
                .iter()
                .all(|id| manager.group_label(*id) == Some("Agent Harnesses"))
                .then_some(())
        });
        for &id in &cleanup.0 {
            win::close(id);
        }
        wait("both application windows to close", || {
            cleanup.0.iter().all(|id| !win::alive(*id)).then_some(())
        });
        drop(manager);
        let mut manager = Manager::new(config);
        launch();
        let reopened = fixture_windows(&mut manager, &marker);
        cleanup.0 = reopened.iter().map(|window| window.id).collect();
        wait("both reopened applications to rejoin", || {
            manager.tick(false);
            let members = manager.group_windows(cleanup.0[0]);
            cleanup
                .0
                .iter()
                .all(|id| {
                    members.contains(id) && manager.group_label(*id) == Some("Agent Harnesses")
                })
                .then_some(())
        });
        for round in 1..=2 {
            for (index, &id) in cleanup.0.iter().enumerate() {
                manager.name(id, &format!("Application {index}, revision {round}"));
            }
        }
        assert_eq!(manager.title(cleanup.0[1]), "Application 1, revision 2");
    }


    #[test]
    #[ignore = "uses three real Chrome windows and native caption close on Windows"]
    fn chrome_caption_close_selects_neighbor() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SC_CLOSE, SC_MINIMIZE, SC_RESTORE};

        let chrome = chrome_binary();
        let directory = sample_dir("chrome-caption-close");
        if std::env::var_os("WINDOW_WEAVE_TRACE_LAYOUT").is_some() {
            crate::diagnostics::start(&directory.join("settings.json"));
        }
        let config = directory.join("settings.json");
        let mut manager = Manager::new(config.clone());
        manager.settings.tray = false;
        manager.settings.hotkeys = false;
        manager.settings.mode = Mode::Reserved;
        manager.settings.appearance.close_button = true;
        manager.settings.allow.push(Rule {
            arguments: Field { operator: Operator::Contains, value: directory.display().to_string() },
            ..Rule::default()
        });
        manager.settings.deny.push(Rule {
            process: Field { operator: Operator::Regex, value: ".*".into() }, ..Rule::default()
        });
        manager.apply_settings();
        let mut cleanup = Cleanup(Vec::new());
        let mut browsers = Vec::new();
        for (index, title) in ["FaraVPs", "Trader", "AI Dev", "Outside"].into_iter().enumerate() {
            let data = directory.join(title).join("User Data");
            let profile = index as u32 + 1;
            let mut browser = run_chrome(&chrome, &data, profile, &[]);
            cleanup.0.push(profile_window(&mut manager, &mut browser, &data, profile).id);
            browsers.push(browser);
        }
        let [fara, trader, ai, outside]: [WindowId; 4] = cleanup.0.clone().try_into().unwrap();
        let work = manager.window(ai).unwrap().work;
        for (index, id) in [fara, trader, ai, outside].into_iter().enumerate() {
            win::show_state(id, Some(false));
            win::move_visual(id, Bounds { x: work.x + 45 + (index as i32 * 80), y: work.y + 90,
                width: (work.width - 350).max(450), height: 490, ..Bounds::default() });
        }
        manager.tick(false);
        let saved = manager.make_persistent(&[fara, trader, ai], "Chrome fixtures".into(), false).unwrap();
        for (id, name) in [(fara, "FaraVPs"), (trader, "Trader"), (ai, "AI Dev")] { manager.name(id, name); }
        manager.select(ai);
        let expected = wait_transition("the initial AI Dev bar", &mut manager, |manager| manager.test_bar_area(ai));
        let input_desktop = win::foreground() != 0;
        eprintln!("Native foreground routing available: {input_desktop}");
        if input_desktop {
            win::select_after_close(ai);
            wait("AI Dev is foreground", || (win::foreground() == ai).then_some(()));
        }
        let frame = win::frame(ai).unwrap();
        win::test_window_command(outside, SC_MINIMIZE);
        win::test_window_command(ai, SC_CLOSE);
        wait("AI Dev native close", || (!win::alive(ai)).then_some(()));
        // Windows may activate a different managed window before inventory observes the destroyed HWND.
        win::test_window_command(outside, SC_RESTORE);
        win::select(outside);
        if input_desktop {
            win::select_after_close(outside);
            wait("outside window gets foreground first", || (win::foreground() == outside).then_some(()));
        }
        wait_transition("Trader and the two-tab bar after native close", &mut manager, |manager| {
            ((!input_desktop || win::foreground() == trader) && !win::test_is_masked(trader) &&
                manager.group_windows(trader) == [fara, trader] &&
                manager.test_bar_area(trader).is_some_and(|bar| bar.x == expected.x && bar.y == expected.y) &&
                win::frame(trader).is_some_and(|next| next.same_rect(frame, 1))).then_some(())
        });
        assert_eq!(manager.test_hover_overlays(), (None, false));

        let mut reopened_browser = run_chrome(&chrome, &directory.join("AI Dev").join("User Data"), 3, &[]);
        let reopened = profile_window(&mut manager, &mut reopened_browser, &directory.join("AI Dev").join("User Data"), 3).id;
        cleanup.0.push(reopened);
        assert_eq!(manager.title(reopened), "AI Dev");
        manager.select(reopened);
        wait_transition("reopened AI Dev is selected", &mut manager, |manager| manager.test_bar_area(reopened));
        manager.test_click_close(reopened);
        wait_transition("Close Tab selects Trader and restores its bar", &mut manager, |manager| {
            (!win::alive(reopened) && !win::test_is_masked(trader) &&
                manager.group_windows(trader) == [fara, trader] && manager.test_bar_area(trader).is_some()).then_some(())
        });

        win::test_window_command(fara, SC_CLOSE);
        wait_transition("inactive close keeps Trader", &mut manager, |manager| {
            ((!input_desktop || win::foreground() == trader) && manager.group_windows(trader) == [trader]).then_some(())
        });
        assert!(manager.test_bar_id(trader).is_none(), "the single remaining member should have no tab bar");
        win::test_window_command(trader, SC_CLOSE);
        wait_transition("the last window closes", &mut manager, |manager| {
            (!win::alive(trader) && manager.window(trader).is_none()).then_some(())
        });
        drop(manager);
        let restored = Manager::new(config);
        let members = restored.settings.groups.iter().find(|group| group.id == saved).unwrap()
            .members.as_ref().unwrap();
        assert_eq!(members.iter().map(|member| member.name.as_deref()).collect::<Vec<_>>(),
            [Some("FaraVPs"), Some("Trader"), Some("AI Dev")]);
    }



    #[test]
    #[ignore = "tests Chrome overlay double-click and the native Unicode editor on Windows"]
    fn chrome_rename_native_editor_keeps_logical_text() {
        use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::SC_CLOSE};
        let chrome = chrome_binary();
        let directory = sample_dir("chrome-rename");
        let config = directory.join("settings.json");
        let data = directory.join("User Data");
        let mut first = Manager::new(config.clone());
        first.settings.tray = false;
        first.settings.hotkeys = false;
        first.settings.mode = Mode::Reserved;
        first.settings.behavior.show_single_windows = true;
        first.settings.deny.push(Rule {
            process: Field { operator: Operator::Regex, value: ".*".into() }, ..Rule::default()
        });
        first.settings.allow.push(Rule {
            arguments: Field { operator: Operator::Contains, value: directory.display().to_string() },
            ..Rule::default()
        });
        first.apply_settings();
        let mut browser = run_chrome(&chrome, &data, 3, &[]);
        let target = profile_window(&mut first, &mut browser, &data, 3).id;
        let _cleanup = Cleanup(vec![target]);
        wait_transition("the profile's tab bar", &mut first, |manager| manager.test_bar_id(target));
        let samples = ["پروفایل سوم Chrome ۳", "ایجنت‌های من", "گزارش ۱۴۰۵ (AI Dev)"];
        for (index, sample) in samples.into_iter().enumerate() {
            first.test_double_click_rename(target);
            first.tick(false);
            let editor = first.test_rename_editor().expect("opened by WM_LBUTTONDBLCLK");
            editor.test_type(sample);
            assert_eq!(editor.test_text(), sample);
            editor.test_move_and_replace(sample);
            assert_eq!(editor.test_text(), sample);
            if index == 1 {
                editor.test_key(VK_ESCAPE);
                win::test_pump();
                first.tick(false);
                assert!(first.test_rename_editor().is_none());
                assert_eq!(first.title(target), samples[0]);
            } else {
                if index == 0 { editor.test_button(true); } else { editor.test_key(VK_RETURN); }
                win::test_pump();
                first.tick(false);
                assert_eq!(first.title(target), sample);
                assert!(first.test_rename_editor().is_none());
                assert!(first.test_bar_label(target, sample));
            }
        }
        first.open_rename(target);
        first.test_rename_editor().unwrap().test_button(false);
        win::test_pump();
        first.tick(false);
        assert!(first.test_rename_editor().is_none());
        first.open_rename(target);
        win::select(target);
        first.tick(false);
        assert!(first.test_rename_editor().is_some());
        win::test_window_command(target, SC_CLOSE);
        wait_transition("editor closes with its target", &mut first, |manager| {
            (!win::alive(target) && manager.test_rename_editor().is_none()).then_some(())
        });
        wait("Chrome exits", || browser.try_wait().unwrap().map(|_| ()));
        drop(first);
        let mut second = Manager::new(config);
        let mut browser = run_chrome(&chrome, &data, 3, &[]);
        let reopened = profile_window(&mut second, &mut browser, &data, 3).id;
        let _cleanup = Cleanup(vec![reopened]);
        assert_eq!(second.title(reopened), samples[2]);
        second.open_rename(reopened);
        assert_eq!(second.test_rename_editor().unwrap().test_text(), samples[2]);
    }


    fn regression_manager(config: PathBuf, marker: &str) -> Manager {
        let mut manager = Manager::new(config);
        manager.settings.tray = false;
        manager.settings.hotkeys = false;
        manager.settings.behavior.show_single_windows = true;
        manager.settings.deny.push(Rule {
            process: Field { operator: Operator::Regex, value: ".*".into() }, ..Rule::default()
        });
        manager.settings.allow.push(Rule {
            title: Field { operator: Operator::Starts, value: marker.into() }, ..Rule::default()
        });
        manager.apply_settings();
        manager
    }

    #[test]
    #[ignore = "child entry point for the four native Win32 application fixtures"]
    fn four_app_fixture_entry() {
        if let Some(title) = std::env::var_os("WINDOW_WEAVE_FIXTURE_TITLE") {
            let bias = std::env::var("WINDOW_WEAVE_FIXTURE_OFFSET").unwrap().parse().unwrap();
            win::test_layout_fixture(&title.to_string_lossy(), bias);
        }
    }

    struct FixtureProcesses(Vec<Child>);
    impl Drop for FixtureProcesses {
        fn drop(&mut self) {
            for child in &mut self.0 { let _ = child.kill(); let _ = child.wait(); }
        }
    }

    #[test]
    #[ignore = "uses four separate native Win32 processes and a settings restart"]
    fn mixed_geometry_and_saved_selection_edits() {
        let directory = sample_dir("mixed-position-members");
        let config = directory.join("settings.json");
        let marker = directory.file_name().unwrap().to_str().unwrap();
        let mut manager = regression_manager(config.clone(), marker);
        let mut children = FixtureProcesses(Vec::new());
        for (index, name) in ["Workspace", "Reference", "Editor", "Assistant"].into_iter().enumerate() {
            let executable = directory.join(format!("fixture-{index}.exe"));
            let current = std::env::current_exe().unwrap();
            std::fs::hard_link(&current, &executable).or_else(|_| std::fs::copy(&current, &executable).map(|_| ())).unwrap();
            children.0.push(Command::new(executable)
                .args(["four_app_fixture_entry", "--ignored", "--nocapture", "--test-threads=1"])
                .env("WINDOW_WEAVE_FIXTURE_TITLE", format!("{marker} {index} {name}"))
                .env("WINDOW_WEAVE_FIXTURE_OFFSET", index.to_string())
                .stdout(std::process::Stdio::null()).spawn().unwrap());
        }
        let windows = wait("all four fixture applications", || {
            manager.tick(false);
            let mut candidates: Vec<_> = manager.windows().into_iter().filter(|window| window.title.starts_with(marker)).collect();
            candidates.sort_by(|left, right| left.title.cmp(&right.title));
            (candidates.len() == 4).then_some(candidates)
        });
        assert!(windows.windows(2).all(|pair| pair[0].key() != pair[1].key()));
        let tabs: Vec<_> = windows.iter().map(|window| window.id).collect();

        for (created_with_position, disable) in [(false, false), (true, false), (true, true)] {
            let id = manager.make_persistent(&tabs, "Agent Harness".into(), created_with_position).unwrap();
            if disable { manager.set_default_position(id, None); }
            let initial = manager.position_snapshot(id).unwrap();
            let saved = manager.settings.groups.iter().find(|group| group.id == id).unwrap();
            assert_eq!(saved.position.is_some(), created_with_position && !disable);
            let mut first = std::collections::HashMap::new();
            for _ in 0..6 {
                for &tab in &tabs {
                    manager.select(tab);
                    let (frame, bar) = wait_transition("native fixture layout settles", &mut manager, |manager| {
                        Some((win::frame(tab)?, manager.test_bar_area(tab)?))
                    });
                    assert_eq!((bar.x, bar.y + bar.height), (frame.x, frame.y));
                    assert!(frame.x.abs_diff(initial.x) <= 2 && frame.y.abs_diff(initial.y) <= 2);
                    assert_eq!(first.entry(tab).or_insert((frame.x, frame.y, frame.width, frame.height, bar.x, bar.y)),
                        &(frame.x, frame.y, frame.width, frame.height, bar.x, bar.y));
                    assert_eq!(manager.position_snapshot(id), Some(initial));
                }
            }
            eprintln!("position fixture created={created_with_position} disabled={disable}: {first:?}");
        }

        let group = manager.settings.groups.iter().find(|group| group.name == "Agent Harness").unwrap().id;
        manager.name(tabs[0], "گزارش ۱۴۰۵ (AI Dev)");
        manager.action(tabs[0], Action::Right);
        manager.select(tabs[0]);
        let foreground = win::foreground();
        manager.remove_saved_member(group, 3);
        assert!(win::alive(tabs[3]) && manager.group_label(tabs[3]).is_none());
        assert_eq!(manager.test_selected(tabs[0]), tabs[0]);
        assert_eq!(win::foreground(), foreground);
        manager.add_saved_member(group, &windows[3], None);
        assert_eq!(manager.group_label(tabs[3]), Some("Agent Harness"));
        assert_eq!(manager.test_selected(tabs[0]), tabs[0]);
        assert_eq!(win::foreground(), foreground);
        for _ in 0..4 {
            for &tab in &tabs {
                manager.select(tab);
                manager.tick(false);
                assert_eq!(manager.test_selected(tab), tab);
                if tab != tabs[3] && win::foreground() == tabs[3] {
                    panic!("the fourth member became foreground after another tab was selected");
                }
            }
        }
        manager.select(tabs[0]);
        manager.remove_saved_member(group, 3);
        let source = manager.make_persistent(&[tabs[3]], "Other saved selection".into(), false).unwrap();
        manager.name(tabs[3], "ایجنت‌های من");
        let window = manager.window(tabs[3]).unwrap().clone();
        manager.add_saved_member(group, &window, None);
        assert!(manager.status.contains("source group"));
        let origin = manager.member_source(tabs[3], group).unwrap();
        assert_eq!(origin.1, "Other saved selection");
        manager.add_saved_member(group, &window, Some(origin.0));
        assert_eq!(manager.group_label(tabs[3]), Some("Agent Harness"));
        assert_eq!(manager.test_selected(tabs[0]), tabs[0]);
        manager.add_saved_member(group, &window, None);
        assert!(manager.status.contains("already"));
        assert!(manager.settings.groups.iter().find(|group| group.id == source).unwrap().members.as_ref().unwrap().is_empty());
        drop(manager);
        let mut manager = Manager::new(config);
        wait_transition("saved selection and order restored", &mut manager, |manager| {
            (manager.group_windows(tabs[0]) == [tabs[1], tabs[0], tabs[2], tabs[3]]).then_some(())
        });
        assert_eq!(manager.title(tabs[0]), "گزارش ۱۴۰۵ (AI Dev)");
        assert_eq!(manager.title(tabs[3]), "ایجنت‌های من");

        manager.remove_saved_member(group, 3);
        assert!(manager.group_label(tabs[3]).is_none());
        let executable = PathBuf::from(&windows[3].exe);
        let _ = children.0[3].kill();
        children.0[3].wait().unwrap();
        assert!(manager.add_executable_member(group, &executable, None));
        assert!(manager.settings.groups.iter().find(|saved| saved.id == group).unwrap()
            .members.as_ref().unwrap().iter().any(|member| member.by_executable && member.window == 0));
        assert!(!manager.add_executable_member(group, &executable, None));
        let child = Command::new(&executable)
            .args(["four_app_fixture_entry", "--ignored", "--nocapture", "--test-threads=1"])
            .env("WINDOW_WEAVE_FIXTURE_TITLE", format!("{marker} 3 Path-reopened"))
            .env("WINDOW_WEAVE_FIXTURE_OFFSET", "3")
            .stdout(std::process::Stdio::null()).spawn().unwrap();
        let pid = child.id();
        children.0.push(child);
        let reopened = wait_transition("closed executable rejoins once opened", &mut manager, |manager| {
            let window = manager.windows().into_iter().find(|window| window.pid == pid)?;
            (manager.group_label(window.id) == Some("Agent Harness")).then_some(window.id)
        });
        drop(manager);
        let mut manager = Manager::new(directory.join("settings.json"));
        wait_transition("executable membership restored", &mut manager, |manager| {
            (manager.group_label(reopened) == Some("Agent Harness")).then_some(())
        });
    }

    #[test]
    #[ignore = "checks single-window bars and saved members on the Windows desktop"]
    fn singleton_bar_is_optional_in_all_modes() {
        let directory = sample_dir("singleton-behavior");
        let marker = directory.file_name().unwrap().to_str().unwrap();
        let mut manager = regression_manager(directory.join("settings.json"), marker);
        manager.settings.behavior.show_single_windows = false;
        manager.settings.behavior.hide_single = false;
        manager.settings.behavior.hide_edge = false;
        let mut children = FixtureProcesses(Vec::new());
        for index in 0..2 {
            let binary = directory.join(format!("fixture-{index}.exe"));
            std::fs::hard_link(std::env::current_exe().unwrap(), &binary).unwrap();
            children.0.push(Command::new(binary)
                .args(["four_app_fixture_entry", "--ignored", "--test-threads=1"])
                .env("WINDOW_WEAVE_FIXTURE_TITLE", format!("{marker} {index}"))
                .env("WINDOW_WEAVE_FIXTURE_OFFSET", index.to_string())
                .stdout(std::process::Stdio::null()).spawn().unwrap());
        }
        let fixtures = fixture_windows(&mut manager, marker);
        let first = fixtures[0].id;
        let second = fixtures[1].id;
        let original = Bounds { x: fixtures[0].work.x + 80, y: fixtures[0].work.y,
            width: 900, height: 600, ..Bounds::default() };
        win::move_visual(first, original);
        wait_transition("the ungrouped window reaches its native position", &mut manager, |manager| {
            (manager.window(first)?.frame == original).then_some(())
        });
        for mode in Mode::ALL {
            manager.settings.mode = mode;
            manager.apply_settings();
            manager.tick(false);
            assert!(manager.test_bar_id(first).is_none());
            assert_eq!(win::frame(first), Some(original));

            manager.settings.behavior.show_single_windows = true;
            manager.apply_settings();
            wait_transition("the opted-in single window shows its bar", &mut manager, |manager| {
                manager.test_bar_area(first)
            });
            if mode == Mode::Reserved {
                assert_eq!(win::frame(first).unwrap().y, original.y + crate::manager::bar_height(fixtures[0].dpi));
            }
            manager.settings.behavior.show_single_windows = false;
            manager.apply_settings();
            wait_transition("turning the option off restores the native rectangle", &mut manager, |manager| {
                (manager.test_bar_id(first).is_none() && win::frame(first) == Some(original)).then_some(())
            });
        }
        let saved = manager.make_persistent(&[first, second], "Saved group".into(), false).unwrap();
        manager.select(first);
        wait_transition("a second member automatically shows the bar", &mut manager, |manager| manager.test_bar_id(first));
        win::close(second);
        wait_transition("the surviving member restores its native area", &mut manager, |manager| {
            (manager.group_windows(first) == [first] && manager.test_bar_id(first).is_none() &&
                win::frame(first) == Some(original)).then_some(())
        });
        let group = manager.settings.groups.iter().find(|group| group.id == saved).unwrap();
        assert_eq!(group.members.as_ref().unwrap().len(), 2);
        assert!(!win::test_is_masked(first));
    }

    fn chrome_binary() -> PathBuf {
        let chrome = std::env::var_os("WINDOW_WEAVE_TEST_CHROME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe")
            });
        assert!(
            chrome.is_file(),
            "Chrome must be installed for this acceptance test."
        );
        chrome
    }

    fn run_chrome(chrome: &Path, data: &Path, index: u32, extra_args: &[&str]) -> Child {
        Command::new(chrome)
            .arg(format!("--user-data-dir={}", data.display()))
            .arg(format!("--profile-directory=Profile {index}"))
            .args(extra_args)
            .args([
                "--new-window",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-sync",
                "--disable-background-networking",
                "--disable-background-mode",
                "--disable-default-apps",
                "--disable-gpu",
                "--disable-software-rasterizer",
                "--in-process-gpu",
                "chrome://newtab/",
            ])
            .spawn()
            .unwrap()
    }
    fn chrome_windows(
        manager: &mut Manager,
        browser: &mut Child,
        data: &Path,
        count: usize,
    ) -> Vec<Window> {
        let target = normalized_path(&data.to_string_lossy());
        wait("Chrome profiles and their window identifiers", || {
            if let Some(status) = browser.try_wait().expect("read the Chrome process status") {
                panic!("Chrome exited before {count} fixture window(s) appeared: {status}");
            }
            manager.tick(false);
            let list: Vec<_> = manager
                .windows()
                .into_iter()
                .filter(|window| {
                    window.chrome()
                        && normalized_path(&window.browser_data.to_string_lossy()) == target
                })
                .collect();
            (list.len() == count && list.iter().all(|window| window.profile.is_some()))
                .then_some(list)
        })
    }

    fn close_chrome_window(browser: &mut Child, window: WindowId) {
        win::close(window);
        wait(
            "the profile window to close and its Chrome process to exit",
            || (!win::alive(window) && browser.try_wait().unwrap().is_some()).then_some(()),
        );
    }

    #[test]
    #[ignore = "exercises Chrome's native window and bar placement"]
    fn chrome_bar_stays_visible_and_reserves_an_open_row() {
        let chrome = chrome_binary();
        let directory = sample_dir("chrome-bars");
        let data = directory.join("User Data");
        let mut manager = Manager::new(directory.join("settings.json"));
        manager.settings.mode = Mode::Overlay;
        manager.settings.behavior.show_single_windows = true;
        manager.apply_settings();
        let mut browser = run_chrome(&chrome, &data, 1, &[]);
        let window = chrome_windows(&mut manager, &mut browser, &data, 1)
            .pop()
            .unwrap();
        let _cleanup = Cleanup(vec![window.id]);
        let max = Bounds {
            maximized: true,
            ..window.normal
        };
        win::place(window.id, max, true);
        wait("a hittable overlay at the top of maximized Chrome", || {
            manager.tick(false);
            let current = manager
                .window(window.id)
                .filter(|current| current.frame.maximized)?;
            (manager.test_bar_area(window.id)?.y == current.monitor.y).then_some(())?;
            manager.test_tab_point(window.id, window.id)
        });

        manager.settings.mode = Mode::Reserved;
        manager.apply_settings();
        wait(
            "Chrome below the reserved bar with an uncovered right side",
            || {
                manager.tick(false);
                let current = manager.window(window.id)?;
                let area = manager.test_bar_area(window.id)?;
                let sample = (current.frame.right() - 12, area.y + area.height / 2);
                manager.test_tab_point(window.id, window.id)?;
                (current.frame.y >= area.bottom() - 2
                    && sample.0 >= area.right()
                    && !win::test_tab_at(sample))
                .then_some(())
            },
        );
        manager.settings.mode = Mode::Overlay;
        manager.apply_settings();
        close_chrome_window(&mut browser, window.id);

        let mut browser = run_chrome(&chrome, &data, 1, &["--start-fullscreen"]);
        let window = chrome_windows(&mut manager, &mut browser, &data, 1)
            .pop()
            .unwrap();
        let _cleanup = Cleanup(vec![window.id]);
        wait(
            "a hittable overlay at the top of full-screen Chrome",
            || {
                manager.tick(false);
                let current = manager
                    .window(window.id)
                    .filter(|current| current.fullscreen)?;
                (manager.test_bar_area(window.id)?.y == current.monitor.y).then_some(())?;
                manager.test_tab_point(window.id, window.id)
            },
        );
        close_chrome_window(&mut browser, window.id);
    }


    #[test]
    #[ignore = "checks Win32 transitions with two real Chrome profiles and a separate row hit target"]
    fn chrome_open_row_survives_group_switches() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SC_MINIMIZE, SC_RESTORE};

        let chrome = chrome_binary();
        let directory = sample_dir("chrome-open-row");
        if std::env::var_os("WINDOW_WEAVE_TRACE_LAYOUT").is_some() {
            crate::diagnostics::start(&directory.join("settings.json"));
        }
        let config = directory.join("settings.json");
        let mut manager = Manager::new(config.clone());
        manager.settings.mode = Mode::Reserved;
        manager.settings.allow.push(Rule {
            process: Field { operator: Operator::Equal, value: chrome.display().to_string() },
            arguments: Field { operator: Operator::Contains, value: directory.display().to_string() },
            ..Rule::default()
        });
        manager.settings.deny.push(Rule {
            process: Field { operator: Operator::Regex, value: ".*".into() }, ..Rule::default()
        });
        manager.settings.tray = false;
        manager.settings.hotkeys = false;
        manager.apply_settings();

        let first_data = directory.join("FaraVPs").join("User Data");
        let mut first_browser = run_chrome(&chrome, &first_data, 1, &[]);
        let first = profile_window(&mut manager, &mut first_browser, &first_data, 1);
        let mut cleanup = Cleanup(vec![first.id]);
        let second_data = directory.join("Trader").join("User Data");
        let mut second_browser = run_chrome(&chrome, &second_data, 2, &[]);
        let second = profile_window(&mut manager, &mut second_browser, &second_data, 2);
        cleanup.0.push(second.id);
        let saved = manager.make_persistent(&[first.id, second.id], "Chrome".into(), false).unwrap();
        manager.name(first.id, "FaraVPs");
        manager.name(second.id, "Trader");
        assert_eq!(manager.settings.groups.iter().find(|group| group.id == saved).unwrap().position, None);

        let monitors = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
            windows_sys::Win32::UI::WindowsAndMessaging::SM_CMONITORS
        ) };
        eprintln!("Win32 test desktop: {monitors} monitor(s), Chrome at {} DPI.", first.dpi);
        let outside = win::test_row_target(first.work);
        cleanup.0.push(outside);
        let row_x = first.work.right() - 24;
        let hit_body = (row_x, first.work.y + first.work.height * 2 / 3);
        win::move_visual(second.id, Bounds {
            x: second.work.x + second.work.width / 2, y: second.work.y,
            width: second.work.width / 2, height: 600, ..Bounds::default()
        });
        win::move_visual(first.id, Bounds {
            x: first.work.x + 100, y: first.work.y + 100, width: 720, height: 600, ..Bounds::default()
        });
        win::lower(second.id);
        win::lower(outside);
        manager.select(first.id);
        let original = win::frame(first.id).unwrap();
        let first_normal = manager.window(first.id).unwrap().normal;
        let second_normal = manager.window(second.id).unwrap().normal;

        win::show_state(first.id, Some(true));
        win::select(first.id);
        let mut front = first.id;
        let mut next = second.id;
        wait("Maximized Chrome and an outside window in the open row", || {
            open_chrome_row(&mut manager, front, outside, false)
        });
        let expected = manager.window(first.id).unwrap().frame;
        let row = manager.test_bar_area(first.id).unwrap();
        let row_points = [
            (row_x, row.y),
            (row_x, row.y + row.height / 2),
            (row_x, row.bottom() - 1),
        ];
        assert_eq!(manager.window(first.id).unwrap().normal, first_normal);
        manager.test_defer_inventory(Duration::from_secs(4));
        for index in 0..8 {
            let sampler = sample_switch(&manager, front, next, hit_body, row_points);
            manager.test_click_group_tab(front, next);
            std::mem::swap(&mut front, &mut next);
            wait_transition("rapid tab switch", &mut manager, |manager| {
                open_chrome_row(manager, front, outside, false)
            });
            check_transition(&directory, &format!("switch-{index}"), sampler, expected, Some(outside), None);
        }
        eprintln!("Eight Chrome tab switches preserved final geometry and the outside row hit target with inventory paused.");
        assert_eq!(front, first.id);
        assert_eq!(manager.window(second.id).unwrap().normal, second_normal);
        assert!(row_points.iter().all(|&point| win::test_window_at(point) == outside));

        let sampler = sample_transition(first.id, (original.x + 200, original.y + 200), row_points);
        win::test_window_command(first.id, SC_RESTORE);
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(3) && win::frame(first.id) != Some(original) {
            win::test_pump();
            manager.tick(false);
            sleep(Duration::from_millis(1));
        }
        let restored = manager.window(first.id).unwrap();
        eprintln!("Restore Down: expected {original:?}, frame {:?}, normal {:?}, fullscreen {}.",
            win::frame(first.id), restored.normal, win::chrome_fullscreen(first.id));
        check_transition(&directory, "restore-down", sampler, original, None, None);

        for maximized in [false, true] {
            let (frame, hit) = if maximized {
                win::show_state(first.id, Some(true));
                wait("Open row before minimizing Chrome", || {
                    open_chrome_row(&mut manager, first.id, outside, false)
                });
                (expected, hit_body)
            } else {
                (original, (original.x + original.width / 2, original.y + original.height / 2))
            };
            win::test_window_command(first.id, SC_MINIMIZE);
            wait("Chrome minimizes", || {
                manager.tick(false);
                manager.window(first.id)?.frame.minimized.then_some(())
            });
            let sampler = sample_transition(first.id, hit, row_points);
            // Use the same Win32 restore operation used by the shell, also on a non-input desktop.
            win::select(first.id);
            wait_transition("restore Chrome from minimized", &mut manager, |manager| {
                let window = manager.window(first.id)?;
                (window.frame == frame && (!maximized || win::test_window_at(hit) == first.id)).then_some(())
            });
            let phase = if maximized { "minimized-maximized" } else { "minimized-normal" };
            let native_maximized = maximized.then(|| Bounds { maximized: true, ..manager.window(first.id).unwrap().work });
            check_transition(&directory, phase, sampler, frame, maximized.then_some(outside), native_maximized);
        }

        win::test_f11(first.id);
        wait("F11 Chrome under its monitor's row", || {
            open_chrome_row(&mut manager, first.id, outside, true)
        });
        win::test_f11(first.id);
        wait("F11 returns to native Maximize under the work-area row", || {
            open_chrome_row(&mut manager, first.id, outside, false)
        });
        eprintln!("F11 entered and exited independently of native Maximize.");

        // Always visible uses inventory to observe the style change.
        manager.test_defer_inventory(Duration::ZERO);
        let bar_id = manager.test_bar_id(first.id).unwrap();
        let mut log = std::fs::OpenOptions::new().create(true).append(true)
            .open(directory.join("open-row-transitions.log")).unwrap();
        use std::io::Write;
        for mode in [Mode::Overlay, Mode::Reserved] {
            manager.settings.mode = mode;
            manager.apply_settings();
            for attempt in 0..3 {
                win::show_state(first.id, Some(true));
                wait_transition("Chrome maximizes before F11", &mut manager, |manager| {
                    manager.window(first.id).filter(|window| window.frame.maximized && !window.fullscreen)
                        .and_then(|_| manager.test_bar_area(first.id))
                });
                win::test_f11(first.id);
                wait_transition("Chrome enters F11", &mut manager, |manager| {
                    manager.window(first.id).filter(|window| window.fullscreen).map(|_| ())
                });
                let id = first.id;
                let sampler = sample_native(move || (
                    win::frame(id), win::outer_frame(id), win::normal_position(id),
                    win::chrome_fullscreen(id), win::still_visible(bar_id),
                    win::test_window_at((original.x + 200, original.y + 200)),
                    win::test_is_masked(id),
                ), None);
                // Dispatch Restore Down as soon as the native caption returns.
                let start = Instant::now();
                win::test_f11(id);
                while win::chrome_fullscreen(id) {
                    assert!(start.elapsed() < Duration::from_secs(3), "Chrome did not leave F11");
                    std::thread::yield_now();
                }
                win::test_window_command(id, SC_RESTORE);
                let restore_sent = start.elapsed();
                wait_transition("Restore Down immediately after F11", &mut manager, |manager| {
                    (win::frame(id) == Some(original) && manager.test_bar_id(id) == Some(bar_id)).then_some(())
                });
                let settled = Instant::now();
                while settled.elapsed() < Duration::from_millis(120) {
                    win::test_pump();
                    manager.tick(false);
                    sleep(Duration::from_millis(1));
                }
                let samples = sampler.finish();
                writeln!(log, "{mode:?} F11 exit + Restore Down attempt {attempt}, Restore Down sent {restore_sent:?}, expected {original:?}").unwrap();
                for (elapsed, sample) in &samples { writeln!(log, "  {elapsed:?} {sample:?}").unwrap(); }
                let mut restored = false;
                for (_, (frame, outer, _, _, bar_visible, _, masked)) in samples {
                    assert!(bar_visible && !masked, "Chrome or its tab bar was hidden during Restore Down");
                    restored |= frame == Some(original) && outer == Some(first_normal);
                    let expanded = outer.is_some_and(|bounds| bounds.width > first_normal.width &&
                        bounds.height > first_normal.height);
                    assert!(!restored || !expanded,
                        "Chrome returned to its maximized size after Restore Down, see {}", directory.display());
                }
                assert!(restored, "No native sample reached the restored Chrome bounds");
                assert_eq!(win::frame(id), Some(original));
                assert_eq!(win::normal_position(id), Some(first_normal));
                assert_eq!(manager.test_bar_id(id), Some(bar_id));
            }
        }
        eprintln!("Combined F11 exit and Restore Down: {}", directory.display());

        drop(manager);
        let mut reloaded = Manager::new(config);
        wait("both custom names after settings reload", || {
            reloaded.tick(false);
            (reloaded.title(first.id) == "FaraVPs" && reloaded.title(second.id) == "Trader").then_some(())
        });
        reloaded.reset_member_names(saved);
        assert_eq!(reloaded.title(first.id), reloaded.window(first.id).unwrap().title);
        assert_eq!(reloaded.title(second.id), reloaded.window(second.id).unwrap().title);
        eprintln!("Names survived reload and Reset member names restored both live captions.");
    }

    #[test]
    #[ignore = "samples native geometry while switching three restored Chrome windows"]
    fn chrome_normal_open_row_keeps_shared_geometry() {
        use std::io::Write;

        let chrome = chrome_binary();
        let directory = sample_dir("chrome-normal-open-row");
        if std::env::var_os("WINDOW_WEAVE_TRACE_LAYOUT").is_some() {
            crate::diagnostics::start(&directory.join("settings.json"));
        }
        let mut manager = Manager::new(directory.join("settings.json"));
        manager.settings.mode = Mode::Reserved;
        manager.settings.tray = false;
        manager.settings.hotkeys = false;
        manager.settings.allow.push(Rule {
            process: Field { operator: Operator::Equal, value: chrome.display().to_string() },
            arguments: Field { operator: Operator::Contains, value: directory.display().to_string() },
            ..Rule::default()
        });
        manager.settings.deny.push(Rule {
            process: Field { operator: Operator::Regex, value: ".*".into() }, ..Rule::default()
        });
        manager.apply_settings();

        let names = ["FaraVPs", "Trader", "New Tab"];
        let mut browsers = Vec::new();
        let mut cleanup = Cleanup(Vec::new());
        for (index, name) in names.iter().enumerate() {
            let data = directory.join(name).join("User Data");
            let profile = index as u32 + 1;
            let mut browser = run_chrome(&chrome, &data, profile, &[]);
            let window = profile_window(&mut manager, &mut browser, &data, profile);
            cleanup.0.push(window.id);
            browsers.push(browser);
        }
        let tabs: [WindowId; 3] = cleanup.0.clone().try_into().unwrap();
        let work = manager.window(tabs[0]).unwrap().work;
        let outside = win::test_row_target(work);
        cleanup.0.push(outside);
        win::lower(outside);
        for (index, tab) in tabs.into_iter().enumerate() {
            win::show_state(tab, Some(false));
            win::move_visual(tab, Bounds {
                x: work.x + [60, 80, 45][index], y: work.y + [56, 74, 94][index],
                width: [work.width - 150, work.width - 100, work.width - 125][index],
                height: [520, 560, 540][index], ..Bounds::default()
            });
        }
        manager.tick(false);
        let saved = manager.make_persistent(&tabs, "Chrome".into(), false).unwrap();
        assert!(manager.settings.groups.iter().any(|group| group.id == saved && group.position.is_none()));
        for (id, name) in tabs.into_iter().zip(names) { manager.name(id, name); }
        manager.select(tabs[2]);

        let mut front = tabs[2];
        let bar = wait_transition("the initial normal Open row", &mut manager, |manager| manager.test_bar_id(front));
        let initial_bar = win::outer_frame(bar).unwrap();
        let initial_frame = win::frame(front).unwrap();
        let open_x = work.right() - 180;
        let row_points = [initial_bar.y, initial_bar.y + initial_bar.height / 2, initial_bar.bottom() - 1]
            .map(|y| (open_x, y));
        let side_points = [(initial_frame.x - 10, initial_frame.y + 15), (initial_frame.right() + 10, initial_frame.y + 15)];
        let body = (initial_frame.x + initial_frame.width / 2, initial_frame.y + 160);
        let snapshot = move || {
            (win::outer_frame(bar), tabs.map(|id| (
                win::frame(id), win::outer_frame(id), win::normal_position(id), win::test_is_masked(id)
            )), row_points.map(win::test_window_at), side_points.map(win::test_window_at), win::test_window_at(body))
        };
        let mut log = std::fs::File::create(directory.join("normal-transitions.log")).unwrap();
        eprintln!("Normal Chrome at {} DPI. Transition traces: {}", manager.window(front).unwrap().dpi, directory.display());
        for cycle in 0..20 {
            for target in [tabs[0], tabs[1], tabs[2], tabs[1], tabs[0], tabs[2]] {
                let started = Instant::now();
                let sampler = sample_native(snapshot, None);
                manager.test_click_group_tab(front, target);
                wait_transition("a normal Chrome tab click", &mut manager, |manager| {
                    manager.test_bar_area(target).filter(|_| win::test_window_at(body) == target)
                });
                sleep(Duration::from_millis(18));
                let mut samples = sampler.finish();
                let settled = snapshot();
                if samples.last().is_none_or(|(_, last)| *last != settled) {
                    samples.push((started.elapsed(), settled));
                }
                writeln!(log, "cycle {cycle} {front:#x} -> {target:#x}").unwrap();
                for (elapsed, sample) in &samples { writeln!(log, "  {elapsed:?} {sample:?}").unwrap(); }
                assert_eq!(samples[0].1.4, front, "the original Chrome should receive body clicks");
                assert_eq!(samples.last().unwrap().1.4, target, "the selected Chrome should receive body clicks");
                let mut arrived = false;
                for (_, (area, windows, row_hits, side_hits, body_hit)) in samples {
                    assert!(area.unwrap().same_rect(initial_bar, 1), "the Open row moved");
                    assert_eq!(row_hits, [outside; 3], "Chrome intercepted the open part of the row");
                    assert!(side_hits.iter().all(|id| !tabs.contains(id)), "Chrome protruded at the sides");
                    for (frame, _, _, masked) in windows {
                        assert!(frame.unwrap().same_rect(initial_frame, 1), "Chrome changed size or position");
                        assert!(!masked, "a Chrome window was fully masked");
                    }
                    assert!(!arrived || body_hit != front, "the previous window returned after the switch");
                    arrived |= body_hit == target;
                }
                assert!(tabs.into_iter().all(|id| !win::test_is_masked(id)));
                front = target;
            }
        }
        eprintln!("120 switches in 20 cycles held the same Chrome frame and bar, with the row and sides clear.");

        // Use actual Chrome rectangles and exercise the WinEvent move/size path.
        let moved = Bounds { x: initial_frame.x + 24, y: initial_frame.y + 44, ..initial_frame };
        let resized = Bounds { width: moved.width - 104, height: moved.height + 70, ..moved };
        let near_edge = Bounds { y: work.y + 5, ..resized };
        for (label, intended) in [("move", moved), ("resize", resized), ("move near the work-area edge", near_edge)] {
            win::test_move_size(front, true);
            manager.tick(false);
            win::move_visual(front, intended);
            manager.tick(false);
            win::test_move_size(front, false);
            let expected = Bounds { y: intended.y.max(work.y + crate::manager::bar_height(manager.window(front).unwrap().dpi)), ..intended };
            wait_transition(label, &mut manager, |_| {
                tabs.into_iter().all(|id| win::frame(id).is_some_and(|frame| frame.same_rect(expected, 1))).then_some(())
            });
            let target = if front == tabs[0] { tabs[1] } else { tabs[0] };
            manager.test_click_group_tab(front, target);
            front = target;
            wait_transition(label, &mut manager, |manager| {
                manager.test_bar_area(front).filter(|bar| bar.x == expected.x && bar.bottom() == expected.y)
            });
            writeln!(log, "{label}: intended {intended:?}, shared {:?}", win::frame(front)).unwrap();
        }

        let laid_out = win::frame(front).unwrap();
        let native_return = win::normal_position_for_visual(front, near_edge);
        win::show_state(front, Some(true));
        wait_transition("maximize at the work-area edge", &mut manager, |manager| {
            manager.window(front).filter(|window| window.frame.maximized && win::normal_position(front) == native_return).map(|_| ())
        });
        win::test_window_command(front, windows_sys::Win32::UI::WindowsAndMessaging::SC_RESTORE);
        wait_transition("Restore Down keeps the original normal placement plus one Open row", &mut manager, |manager| {
            manager.window(front).filter(|window| window.frame == laid_out).map(|_| ())
        });
        manager.settings.mode = Mode::Overlay;
        manager.apply_settings();
        assert_eq!(win::normal_position(front), native_return);
        assert!(win::frame(front).unwrap().same_rect(near_edge, 1));
        manager.settings.mode = Mode::Reserved;
        manager.apply_settings();
        wait_transition("reopen the row at the same position", &mut manager, |manager| {
            manager.test_bar_area(front).filter(|_| win::frame(front) == Some(laid_out))
        });

        manager.settings.behavior.tooltips = true;
        manager.settings.appearance.max_width = 100;
        manager.name(tabs[1], "Trader with a deliberately long tab name for the tooltip");
        for enabled in [true, false] {
            manager.settings.behavior.preview = enabled;
            manager.apply_settings();
            let (x, y) = wait_transition("a hittable preview tab", &mut manager, |manager| manager.test_tab_point(front, tabs[1]));
            let point = (x + if enabled { 0 } else { 4 }, y);
            let expect_hover = (enabled.then_some(tabs[1]), true);
            manager.test_hover_message(front, Some(point));
            wait_transition("hover preview and tooltip", &mut manager, |manager| {
                (manager.test_hover_overlays() == expect_hover).then_some(())
            });
            manager.test_click_group_tab(front, tabs[1]);
            front = tabs[1];
            manager.tick(false);
            assert_eq!(manager.test_hover_overlays(), (None, false));
            manager.test_hover_message(front, Some(point)); // Mouse capture can repeat this position.
            sleep(Duration::from_millis(475));
            manager.tick(false);
            assert_eq!(manager.test_hover_overlays(), (None, false));

            manager.test_hover_message(front, Some((point.0 + 2, point.1)));
            wait_transition("fresh hover after the click", &mut manager, |manager| {
                (manager.test_hover_overlays() == expect_hover).then_some(())
            });
            manager.test_hover_message(front, None);
            manager.tick(false);
            assert_eq!(manager.test_hover_overlays(), (None, false));

            manager.test_hover_message(front, Some(point));
            wait_transition("fresh hover after leaving the tab", &mut manager, |manager| {
                (manager.test_hover_overlays() == expect_hover).then_some(())
            });
            manager.select(tabs[2]);
            front = tabs[2];
            manager.tick(false);
            assert_eq!(manager.test_hover_overlays(), (None, false));
            writeln!(log, "Preview {enabled}: native thumbnail and tooltip {:?}; both cleared on click, exit and activation.", expect_hover).unwrap();
        }
    }

    fn profile_window(manager: &mut Manager, browser: &mut Child, data: &Path, number: u32) -> Window {
        let mut window = wait("the isolated Chrome profile window", || {
            manager.tick(false);
            manager.windows().into_iter().find(|window| window.pid == browser.id() && window.chrome())
        });
        if window.profile.is_none() {
            let profile = Profile {
                data: data.display().to_string(), directory: format!("Profile {number}"),
                label: format!("Fixture {number}"),
            };
            manager.set_profile(window.id, profile, false);
            window = wait("the explicitly chosen Chrome profile", || {
                manager.tick(false);
                manager.window(window.id).filter(|window| window.profile.is_some()).cloned()
            });
        }
        window
    }

    #[test]
    #[ignore = "uses two Win32 fixture apps and a separate Chrome profile"]
    fn mixed_open_row_with_independent_chrome_mode() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SC_MINIMIZE, SC_RESTORE};

        let directory = sample_dir("mixed-open-row");
        if std::env::var_os("WINDOW_WEAVE_TRACE_LAYOUT").is_some() {
            crate::diagnostics::start(&directory.join("settings.json"));
        }
        let marker = directory.file_name().unwrap().to_str().unwrap();
        let mut manager = regression_manager(directory.join("settings.json"), marker);
        manager.settings.mode = Mode::Reserved;
        let mut children = FixtureProcesses(Vec::new());
        for index in 0..2 {
            let binary = directory.join(format!("fixture-{index}.exe"));
            std::fs::hard_link(std::env::current_exe().unwrap(), &binary).unwrap();
            children.0.push(Command::new(binary)
                .args(["four_app_fixture_entry", "--ignored", "--test-threads=1"])
                .env("WINDOW_WEAVE_FIXTURE_TITLE", format!("{marker} {index}"))
                .env("WINDOW_WEAVE_FIXTURE_OFFSET", index.to_string())
                .spawn().unwrap());
        }
        let fixtures = fixture_windows(&mut manager, marker);
        let [first, second] = [fixtures[0].id, fixtures[1].id];
        let saved = manager.make_persistent(&[first, second], "Agent Harness".into(), false).unwrap();
        let chrome = chrome_binary();
        manager.settings.allow.push(Rule {
            process: Field { operator: Operator::Equal, value: chrome.display().to_string() },
            arguments: Field { operator: Operator::Contains, value: directory.display().to_string() },
            ..Rule::default()
        });
        let data = directory.join("Browser");
        let mut browser = run_chrome(&chrome, &data, 1, &[]);
        let chrome = profile_window(&mut manager, &mut browser, &data, 1).id;
        let _cleanup = Cleanup(vec![chrome]);
        let chrome_group = manager.make_persistent(&[chrome], "Chrome".into(), false).unwrap();
        manager.settings.groups.iter_mut().find(|group| group.id == chrome_group).unwrap().tab_bar_mode = Some(Mode::Overlay);
        manager.apply_settings();
        manager.select(first);
        win::show_state(first, Some(true));
        let outside = win::test_row_target(fixtures[0].work);
        let _outside_cleanup = Cleanup(vec![outside]);
        win::lower(outside);
        wait_transition("mixed app maximize reserves an open row", &mut manager, |manager| open_chrome_row(manager, first, outside, false));
        let expected = win::frame(first).unwrap();
        let bar = manager.test_bar_area(first).unwrap();
        let x = fixtures[0].work.right() - 24;
        let body = (x, expected.y + expected.height / 2);
        let points = [(x, bar.y), (x, bar.y + bar.height / 2), (x, bar.bottom() - 1)];
        let mut front = first;
        let mut next = second;
        for index in 0..8 {
            let trace = sample_switch(&manager, front, next, body, points);
            manager.test_click_group_tab(front, next);
            std::mem::swap(&mut front, &mut next);
            wait_transition("mixed app tab handoff", &mut manager, |manager| open_chrome_row(manager, front, outside, false));
            check_transition(&directory, &format!("switch-{index}"), trace, expected, Some(outside), None);
            assert!(!win::test_is_masked(front) && !win::test_is_masked(next));
        }

        win::test_window_command(first, SC_RESTORE);
        let mut last = None;
        wait_transition("mixed app Restore Down", &mut manager, |manager| {
            let window = manager.window(first)?;
            let current = (window.frame, window.normal, manager.test_bar_area(first), window.fullscreen);
            if last.replace(current) != Some(current) { eprintln!("Mixed Restore Down {current:?}"); }
            (!window.frame.maximized && manager.test_bar_area(first)?.bottom().abs_diff(window.frame.y) <= 1).then_some(())
        });
        manager.test_defer_inventory(Duration::from_secs(4));
        win::test_move_size(first, true);
        manager.tick(false);
        let before_drag = win::frame(first).unwrap();
        let moved = Bounds { x: before_drag.x + 40, y: before_drag.y + 40, ..before_drag };
        win::move_visual(first, moved);
        wait_transition("mixed app bar follows drag with inventory paused", &mut manager, |manager| {
            let frame = win::frame(first)?;
            let bar = manager.test_bar_area(first)?;
            (frame.x != before_drag.x && bar.x == frame.x && bar.bottom() == frame.y).then_some(())
        });
        win::test_move_size(first, false);
        manager.test_defer_inventory(Duration::ZERO);
        manager.tick(false);

        win::show_state(first, Some(true));
        wait_transition("mixed app maximize again", &mut manager, |manager| open_chrome_row(manager, first, outside, false));
        win::test_window_command(first, SC_MINIMIZE);
        wait_transition("mixed app minimizes", &mut manager, |manager| manager.window(first)?.frame.minimized.then_some(()));
        win::select(first);
        wait_transition("mixed app restores to Open row", &mut manager, |manager| open_chrome_row(manager, first, outside, false));

        win::show_state(chrome, Some(true));
        wait_transition("Chrome stays in Always visible", &mut manager, |manager| {
            let window = manager.window(chrome)?;
            (window.frame.maximized && manager.test_bar_area(chrome)?.y == window.monitor.y &&
                window.frame.y == window.work.y && !window.fullscreen).then_some(())
        });
        win::test_f11(chrome);
        wait_transition("Chrome F11 keeps Always visible", &mut manager, |manager| {
            let window = manager.window(chrome)?;
            (window.fullscreen && window.frame.y == window.monitor.y &&
                manager.test_bar_area(chrome)?.y == window.monitor.y).then_some(())
        });
        manager.settings.groups.iter_mut().find(|group| group.id == saved).unwrap().tab_bar_mode = Some(Mode::Overlay);
        manager.apply_settings();
        wait_transition("mixed app changes mode without restarting", &mut manager, |manager| {
            let window = manager.window(first)?;
            (window.frame.y == window.work.y && !win::test_is_masked(second)).then_some(())
        });
        assert_eq!(manager.group_windows(first), [first, second]);
        assert!(manager.window(chrome).unwrap().fullscreen);

        manager.settings.groups.iter_mut().find(|group| group.id == saved).unwrap().tab_bar_mode = None;
        manager.apply_settings();
        win::test_fixture_fullscreen(first);
        wait_transition("internal fullscreen keeps a usable overlay", &mut manager, |manager| {
            let window = manager.window(first)?;
            let bar = manager.test_bar_area(first)?;
            (window.fullscreen && !window.frame.maximized &&
                window.frame.same_rect(window.monitor, 1) && bar.y == window.monitor.y).then_some(())
        });
    }

    fn open_chrome_row(
        manager: &mut Manager, front: WindowId, outside: WindowId, fullscreen: bool,
    ) -> Option<()> {
        manager.tick(false);
        let window = manager.window(front)?;
        let bar = manager.test_bar_area(front)?;
        let desktop = if fullscreen { window.monitor } else { window.work };
        if window.fullscreen != fullscreen ||
            (!fullscreen && !win::uses_custom_gpu_frame(window) && !window.frame.maximized) ||
            window.frame.x != desktop.x || window.frame.width != desktop.width ||
            window.frame.bottom() != desktop.bottom() || bar.x != desktop.x ||
            bar.y != desktop.y || window.frame.y != bar.bottom() || bar.width >= desktop.width / 2 {
            return None;
        }
        let x = desktop.right() - 24;
        if (bar.y..bar.bottom()).any(|y| win::test_window_at((x, y)) != outside) { return None; }
        if win::test_window_at((x, desktop.y + desktop.height * 2 / 3)) != front { return None; }
        Some(())
    }

    fn wait_transition<T>(label: &str, manager: &mut Manager, mut probe: impl FnMut(&mut Manager) -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            win::test_pump();
            manager.tick(false);
            if let Some(result) = probe(manager) { return result; }
            assert!(start.elapsed() < Duration::from_secs(3), "Timed out during {label}");
            sleep(Duration::from_millis(1));
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct TransitionSample {
        frame: Option<Bounds>,
        outer: Option<Bounds>,
        normal: Option<Bounds>,
        target_hittable: bool,
        row_hits: [WindowId; 3],
        handoff: Option<(WindowId, WindowId, WindowId, bool, WindowId)>,
    }

    struct TransitionTrace<T> {
        stop: std::sync::mpsc::Sender<()>,
        worker: std::thread::JoinHandle<Vec<(Duration, T)>>,
    }

    impl<T> TransitionTrace<T> {
        fn finish(self) -> Vec<(Duration, T)> {
            self.stop.send(()).unwrap();
            self.worker.join().unwrap()
        }
    }

    fn sample_native<T: Eq + Send + 'static>(
        sample: impl Fn() -> T + Send + 'static, interval: Option<Duration>,
    ) -> TransitionTrace<T> {
        let (stop, receiver) = std::sync::mpsc::channel();
        let (ready, started) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let start = Instant::now();
            let mut samples = Vec::new();
            let mut ready = Some(ready);
            loop {
                let current = sample();
                if samples.last().is_none_or(|(_, previous)| *previous != current) {
                    samples.push((start.elapsed(), current));
                }
                if let Some(ready) = ready.take() { let _ = ready.send(()); }
                let keep_sampling = if let Some(interval) = interval {
                    matches!(receiver.recv_timeout(interval), Err(std::sync::mpsc::RecvTimeoutError::Timeout))
                } else {
                    // Sleeping here can wait an entire Windows timer tick.
                    std::thread::yield_now();
                    matches!(receiver.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty))
                };
                if !keep_sampling { return samples; }
            }
        });
        started.recv().unwrap();
        TransitionTrace { stop, worker }
    }

    fn sample_transition(target: WindowId, body: (i32, i32), row_points: [(i32, i32); 3]) -> TransitionTrace<TransitionSample> {
        sample_native(move || TransitionSample {
            frame: win::frame(target),
            outer: win::outer_frame(target),
            normal: win::normal_position(target),
            target_hittable: win::test_window_at(body) == target,
            row_hits: row_points.map(win::test_window_at),
            handoff: None,
        }, Some(Duration::from_millis(1)))
    }

    fn sample_switch(manager: &Manager, source: WindowId, target: WindowId, body: (i32, i32), row_points: [(i32, i32); 3]) -> TransitionTrace<TransitionSample> {
        let bar = manager.test_bar_id(source).unwrap();
        sample_native(move || {
            let body_hit = win::test_window_at(body);
            TransitionSample {
                frame: win::frame(target),
                outer: win::outer_frame(target),
                normal: win::normal_position(target),
                target_hittable: body_hit == target,
                row_hits: row_points.map(win::test_window_at),
                handoff: Some((body_hit, source, target, win::still_visible(bar), win::foreground())),
            }
        }, Some(Duration::from_millis(1)))
    }

    fn check_transition(directory: &Path, label: &str, trace: TransitionTrace<TransitionSample>,
                        expected: Bounds, outside: Option<WindowId>, native_restore: Option<Bounds>) {
        use std::io::Write;
        sleep(Duration::from_millis(20));
        let samples = trace.finish();
        let mut log = std::fs::OpenOptions::new().create(true).append(true)
            .open(directory.join("open-row-transitions.log")).unwrap();
        writeln!(log, "{label} expected {expected:?}").unwrap();
        for (elapsed, sample) in &samples {
            writeln!(log, "{:>8.3} ms {sample:?}", elapsed.as_secs_f64() * 1000.0).unwrap();
        }
        // The first sample precedes the action. A visible window may keep those
        // bounds until the transition starts, then it must appear at the destination.
        let (_, initial) = samples[0];
        let mut arrived = false;
        for (_, sample) in &samples[1..] {
            if let Some(outside) = outside {
                assert_eq!(sample.row_hits, [outside; 3],
                    "{label} intercepted the right side of the Open row, see {}", directory.display());
            }
            if let Some((hit, source, target, visible_bar, _)) = sample.handoff {
                assert!(visible_bar && (hit == source || hit == target),
                    "{label} lost the bar or both windows during the switch, see {}", directory.display());
            }
            if !sample.target_hittable {
                continue;
            }
            if sample.frame == Some(expected) {
                arrived = true;
            } else {
                let native_handoff = native_restore.is_some_and(|bounds| sample.frame == Some(bounds));
                assert!(!arrived && (native_handoff || initial.target_hittable && sample.frame == initial.frame),
                    "{label} showed incorrect bounds before settling, see {}", directory.display());
            }
        }
        assert!(arrived, "{label} did not reach its expected native geometry, see {}", directory.display());
    }

    #[test]
    #[ignore = "requires keyboard and mouse input on the active desktop"]
    fn chrome_overlay_click_switches_windows() {
        let chrome = chrome_binary();
        let directory = sample_dir("chrome-click");
        let data = directory.join("User Data");
        let mut manager = Manager::new(directory.join("settings.json"));
        let mut browser = run_chrome(&chrome, &data, 1, &[]);
        let first = chrome_windows(&mut manager, &mut browser, &data, 1)
            .pop()
            .unwrap();
        let source = first.id;
        let mut cleanup = Cleanup(vec![source]);
        manager.select(source);
        wait("Chrome to receive keyboard input", || {
            (win::foreground() == source).then_some(())
        });
        win::test_key(b'N', true);
        let second = chrome_windows(&mut manager, &mut browser, &data, 2)
            .into_iter()
            .find(|window| window.id != source)
            .unwrap()
            .id;
        cleanup.0.push(second);

        manager.settings.mode = Mode::Overlay;
        manager.apply_settings();
        manager.group_selected(&cleanup.0);
        manager.select(source);
        let mut fill = first.normal;
        fill.maximized = true;
        win::place(source, fill, true);
        let target = wait(
            "an always visible clickable tab on maximized Chrome",
            || {
                manager.tick(false);
                let window = manager
                    .window(source)
                    .filter(|window| window.frame.maximized)?;
                (manager.test_bar_area(source)?.y == window.monitor.y).then_some(())?;
                manager.test_tab_point(source, second)
            },
        );
        win::test_click(target);
        wait(
            "the maximized bar click to activate the second window",
            || {
                manager.tick(false);
                (win::foreground() == second).then_some(())
            },
        );
        manager.select(source);
        wait("the first Chrome window to receive keyboard input", || {
            (win::foreground() == source).then_some(())
        });
        win::test_key(0x7a, false);
        let target = wait("a clickable tab above F11 Chrome", || {
            manager.tick(false);
            let window = manager.window(source).filter(|window| window.fullscreen)?;
            (manager.test_bar_area(source)?.y == window.monitor.y).then_some(())?;
            manager.test_tab_point(source, second)
        });
        win::test_click(target);
        wait("the F11 bar click to activate the second window", || {
            manager.tick(false);
            (win::foreground() == second).then_some(())
        });
    }

    #[test]
    #[ignore = "reopens four Chrome profiles on the interactive desktop"]
    fn four_chrome_profile_names_survive_reopening() {
        let chrome = chrome_binary();
        let directory = sample_dir("chrome-names");
        let data = directory.join("User Data");
        let config = directory.join("settings.json");

        for reopen in [false, true] {
            let mut manager = Manager::new(config.clone());
            let order = if reopen { [4, 3, 2, 1] } else { [1, 2, 3, 4] };
            for index in order {
                let mut browser = run_chrome(&chrome, &data, index, &[]);
                let window = chrome_windows(&mut manager, &mut browser, &data, 1)
                    .pop()
                    .unwrap();
                let _cleanup = Cleanup(vec![window.id]);
                let profile = format!("Profile {index}");
                assert_eq!(window.profile.as_ref().unwrap().directory, profile);
                assert_eq!(
                    normalized_path(&window.exe),
                    normalized_path(&chrome.to_string_lossy())
                );
                assert!(window.title.starts_with("New Tab"));
                if reopen {
                    assert_eq!(manager.title(window.id), format!("{profile} revision 2"));
                } else {
                    for round in 1..=2 {
                        manager.name(window.id, &format!("{profile} revision {round}"));
                    }
                }
                close_chrome_window(&mut browser, window.id);
            }
        }
    }

    fn chrome_debug_request(data: &Path, route: &str) -> Option<String> {
        let port: u16 = std::fs::read_to_string(data.join("DevToolsActivePort"))
            .ok()?.lines().next()?.trim().parse().ok()?;
        let response = Command::new("curl.exe").args([
            "--fail", "--silent", "--max-time", "2", &format!("http://127.0.0.1:{port}{route}"),
        ]).output().ok()?;
        response.status.success().then(|| String::from_utf8_lossy(&response.stdout).into_owned())
    }

    fn activate_page(data: &Path, file: &str) {
        wait("Chrome to activate the matching tab", || {
            let body = chrome_debug_request(data, "/json/list")?;
            let tabs: Vec<serde_json::Value> = serde_json::from_str(&body).ok()?;
            let tab = tabs.iter().find(|tab| tab["url"].as_str().is_some_and(|url| url.ends_with(file)))?;
            chrome_debug_request(data, &format!("/json/activate/{}", tab["id"].as_str()?))
        });
    }

    fn change_chrome_caption(data: &Path, file: &str, id: WindowId, fallback: &str) -> String {
        let original = win::window_title(id).expect("initial Chrome caption");
        activate_page(data, file);
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if let Some(title) = win::window_title(id).filter(|title| *title != original) { return title; }
            sleep(Duration::from_millis(50));
        }
        // GPU-constrained desktops can activate the tab while Chrome's renderer leaves its caption blank.
        eprintln!("Chrome activated {file} without a new caption; checking title tracking via WM_SETTEXT.");
        win::test_set_caption(id, fallback);
        wait("the fixture Chrome window caption to change", || win::window_title(id).filter(|title| *title != original))
    }

    #[test]
    #[ignore = "opens three isolated Chrome profiles and exercises their native window captions"]
    fn selected_chrome_tabs_keep_individual_names_and_reset_only_their_group() {
        const RESEARCH: &str = "پژوهش — Chrome";
        let chrome = chrome_binary();
        let directory = sample_dir("selected-chrome");
        let config = directory.join("settings.json");
        let data = [1, 2, 3].map(|number| directory.join(format!("Profile{number}")).join("User Data"));
        let pages = [(RESEARCH, "research.html"), ("Draft — Chrome", "draft.html")].map(|(title, file)| {
            let path = directory.join(file);
            std::fs::write(&path, format!(r#"<meta charset="utf-8"><title>{title}</title>"#)).unwrap();
            format!("file:///{}", path.to_string_lossy().replace('\\', "/").replace(' ', "%20"))
        });
        let launch = |index: usize| {
            let position = format!("--window-position={},{}", 40 + 340 * index, 100 + 170 * index);
            run_chrome(&chrome, &data[index], index as u32 + 1, &[
                "--remote-debugging-port=0", &position, "--window-size=420,320", &pages[0], &pages[1],
            ])
        };

        let mut manager = Manager::new(config.clone());
        manager.settings.mode = Mode::Overlay;
        let mut browsers = [launch(0), launch(1), launch(2)];
        let first = chrome_windows(&mut manager, &mut browsers[0], &data[0], 1).remove(0);
        let second = chrome_windows(&mut manager, &mut browsers[1], &data[1], 1).remove(0);
        let other = chrome_windows(&mut manager, &mut browsers[2], &data[2], 1).remove(0);
        let mut cleanup = Cleanup(vec![first.id, second.id, other.id]);
        assert_eq!(first.exe, second.exe);
        assert_ne!(first.key(), second.key());
        for id in cleanup.0.iter().copied() { assert_eq!(manager.group_windows(id), [id]); }

        manager.test_drop_onto(first.id, second.id);
        assert!(manager.group_windows(first.id).contains(&second.id));
        manager.group_selected(&[first.id, other.id]);
        assert_eq!(manager.group_windows(second.id), [second.id]);
        assert!(manager.group_windows(first.id).contains(&other.id));

        manager.group_selected(&[first.id, second.id]);
        manager.name(first.id, "پژوهش قبلی");
        manager.name(first.id, RESEARCH);
        manager.name(second.id, "نوشتن — Chrome");
        let group = manager.make_persistent(&[first.id, second.id], "مرورگرها".into(), false).unwrap();
        let other_group = manager.make_persistent(&[other.id], "Other group".into(), false).unwrap();
        manager.name(other.id, "Keep this name");
        let draft = change_chrome_caption(&data[0], "/draft.html", first.id, "Draft — Chrome");
        wait("Chrome to report its new caption while the tab name stays fixed", || {
            manager.tick(false);
            manager.window(first.id).filter(|window| window.title == draft).map(|_| ())
        });
        assert_eq!(manager.title(first.id), RESEARCH);
        assert_eq!(manager.title(second.id), "نوشتن — Chrome");

        drop(manager);
        let mut manager = Manager::new(config.clone());
        wait("the saved group to rejoin after Window Weave restarts", || {
            manager.tick(false);
            (manager.group_windows(first.id).contains(&second.id) && manager.title(first.id) == RESEARCH).then_some(())
        });
        for (browser, id) in browsers.iter_mut().zip(cleanup.0.iter().copied()) {
            close_chrome_window(browser, id);
        }
        drop(manager);

        let mut manager = Manager::new(config.clone());
        let mut browsers = [launch(2), launch(1), launch(0)];
        let other = chrome_windows(&mut manager, &mut browsers[0], &data[2], 1).remove(0);
        let second = chrome_windows(&mut manager, &mut browsers[1], &data[1], 1).remove(0);
        let first = chrome_windows(&mut manager, &mut browsers[2], &data[0], 1).remove(0);
        cleanup.0 = vec![other.id, second.id, first.id];
        assert_eq!(manager.title(first.id), RESEARCH);
        assert_eq!(manager.title(second.id), "نوشتن — Chrome");
        assert_eq!(manager.title(other.id), "Keep this name");
        let members = manager.group_windows(first.id);
        assert_eq!(members.len(), 2);
        assert!(members.contains(&second.id));
        assert_eq!(manager.group_windows(other.id), [other.id]);

        manager.name(first.id, "FaraVPs");
        manager.name(second.id, "Trader");
        manager.settings.mode = Mode::Reserved;
        manager.settings.appearance.colors = Colors::Neutral;
        manager.settings.groups.iter_mut().find(|item| item.id == group).unwrap().position =
            Some(Bounds { x: 80, y: 130, width: 420, height: 320, ..Bounds::default() });
        manager.set_shortcut(0, "Ctrl+Alt+Shift+F9");
        let exported = directory.join("backup.json");
        manager.export_settings(&exported).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&exported).unwrap()).unwrap();
        assert_eq!(json["version"], 1);
        let member = &json["settings"]["groups"][0]["members"][0];
        for field in ["window", "pid", "process_started"] { assert!(member.get(field).is_none()); }

        manager.reset_member_names(group);
        manager.settings.mode = Mode::Adaptive;
        manager.set_shortcut(0, "");
        let invalid = directory.join("invalid.json");
        let before = std::fs::read(&config).unwrap();
        std::fs::write(&invalid, b"{").unwrap();
        assert!(backup::import(&invalid).is_err());
        let mut incompatible = json;
        incompatible["version"] = 999.into();
        std::fs::write(&invalid, serde_json::to_vec(&incompatible).unwrap()).unwrap();
        assert!(backup::import(&invalid).is_err());
        assert_eq!(before, std::fs::read(&config).unwrap());

        let recovery = manager.restore_settings(backup::import(&exported).unwrap()).unwrap();
        let recovered = backup::import(&recovery).unwrap();
        assert_eq!(recovered.mode, Mode::Adaptive);
        assert!(recovered.shortcuts[0].is_empty());
        drop(manager);
        let mut manager = Manager::new(config.clone());
        assert_eq!(manager.settings.mode, Mode::Reserved);
        assert_eq!(manager.settings.appearance.colors, Colors::Neutral);
        assert_eq!(manager.settings.shortcuts[0], "Ctrl+Alt+Shift+F9");
        assert_eq!(manager.settings.groups.iter().find(|item| item.id == group).unwrap().position.unwrap().x, 80);
        wait("the imported group and names after restarting", || {
            manager.tick(false);
            (manager.group_windows(first.id).contains(&second.id) &&
                manager.title(first.id) == "FaraVPs" && manager.title(second.id) == "Trader").then_some(())
        });

        let members = manager.group_windows(first.id);
        manager.reset_member_names(group);
        assert_eq!(manager.title(first.id), manager.window(first.id).unwrap().title);
        assert_eq!(manager.title(second.id), manager.window(second.id).unwrap().title);
        assert_eq!(manager.group_windows(first.id), members);
        assert_eq!(manager.group_label(first.id), Some("مرورگرها"));
        assert_eq!(manager.title(other.id), "Keep this name");

        let research = change_chrome_caption(&data[0], "/research.html", first.id, RESEARCH);
        wait("the reset tab to follow the live research title", || {
            manager.tick(false);
            (manager.title(first.id) == research).then_some(())
        });
        let (size, pixels) = win::title_mask(RESEARCH, 16, true).expect("Vazirmatn title image");
        assert!(size[0] > size[1]);
        assert!(pixels.chunks_exact(4).any(|pixel| pixel[3] > 200));

        let mut reopened = Manager::new(config);
        reopened.tick(false);
        assert_eq!(reopened.group_label(first.id), Some("مرورگرها"));
        assert_eq!(reopened.title(first.id), reopened.window(first.id).unwrap().title);
        assert_eq!(reopened.title(other.id), "Keep this name");
        assert_ne!(group, other_group);
    }

}
