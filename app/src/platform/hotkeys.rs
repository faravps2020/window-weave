use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShortcutIssue { Invalid, Duplicate(usize), Windows(u32) }

pub fn parse_shortcut(value: &str) -> Option<(u32, u32)> {
    let value = value.trim();
    let spelled_out;
    let value = if let Some(prefix) = value.strip_suffix("++") {
        spelled_out = format!("{prefix}+Plus");
        &spelled_out
    } else { value };
    let mut modifiers = 0;
    let mut key = None;
    for token in value.split('+').map(str::trim).map(str::to_ascii_uppercase) {
        let (flag, code) = match token.as_str() {
            "CTRL" | "CONTROL" => (MOD_CONTROL, 0), "SHIFT" => (MOD_SHIFT, 0),
            "ALT" => (MOD_ALT, 0), "WIN" => (MOD_WIN, 0),
            "PGUP" => (0, 0x21), "PGDOWN" | "PGDN" => (0, 0x22), "END" => (0,0x23), "HOME" => (0,0x24),
            "LEFT" => (0, 0x25), "UP" => (0, 0x26), "RIGHT" => (0, 0x27), "DOWN" => (0, 0x28),
            "SPACE" => (0, 0x20), "ENTER" => (0, 0x0d), "TAB" => (0, 0x09),
            "PLUS" => (0, 0xbb), "MINUS" | "-" => (0, 0xbd), "SLASH" | "/" => (0,0xbf),
            other if other.len() == 1 && other.as_bytes()[0].is_ascii_alphanumeric() => (0, other.as_bytes()[0] as u32),
            other if other.starts_with('F') => {
                let number = other[1..].parse::<u32>().ok().filter(|number| (1..=24).contains(number))?;
                (0, 0x70 + number - 1)
            }
            _ => return None,
        };
        if modifiers & flag != 0 { return None; }
        modifiers |= flag;
        if code != 0 && key.replace(code).is_some() { return None; }
    }
    key.filter(|_| modifiers != 0).map(|key| (modifiers, key))
}


#[cfg(test)]
mod shortcut_tests {
    use super::*;

    #[test]
    fn shortcut_parser_requires_one_key_and_distinct_modifiers() {
        assert_eq!(parse_shortcut("Ctrl++"), parse_shortcut("Control+Plus"));
        assert_eq!(parse_shortcut("Ctrl+Win+Alt+PgDown"), parse_shortcut("Win+Alt+Control+PgDn"));
        for invalid in ["", "A", "Ctrl", "Ctrl+", "Ctrl+Control+F1", "Ctrl+F1+F2", "Ctrl+Win+Alt+F25"] {
            assert_eq!(parse_shortcut(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn chip_palette_adapts_contrast_for_light_and_dark_tabs() {
        let light = Chip {
            hit: Hit::Tab(1), width: 160, text: "Explorer".into(), exe: String::new(),
            color: [232, 235, 240], alpha: 255, selected: true,
        };
        let (fill_light, _, accent_light) = chip_palette(&light, false);
        assert!(rgb_luma(fill_light) < 145);
        assert_eq!(accent_light, [137, 241, 214]);

        let dark = Chip {
            hit: Hit::Tab(2), width: 160, text: "Antigravity".into(), exe: String::new(),
            color: [40, 55, 65], alpha: 255, selected: false,
        };
        let (fill_dark, _, _) = chip_palette(&dark, false);
        assert!(rgb_luma(fill_dark) < rgb_luma(fill_light));
    }

    #[test]
    #[ignore = "registers temporary shortcuts on the Windows desktop"]
    fn registrations_keep_other_shortcuts_active() {
        let mut platform = Overlays::new();
        let mut shortcuts = vec![String::new(); SHORTCUTS.len()];
        shortcuts[1] = "Ctrl+Shift+Alt+F8".into();
        platform.shortcuts(true, &shortcuts);
        let registered = platform.registered_hotkeys[1];
        assert!(registered.is_some());

        shortcuts[0] = "Alt+Control+Shift+F8".into();
        platform.shortcuts(true, &shortcuts);
        assert_eq!(platform.shortcut_issue(0), Some(ShortcutIssue::Duplicate(1)));
        assert_eq!(platform.registered_hotkeys[1], registered);

        let (modifiers, key) = parse_shortcut("Ctrl+Shift+Alt+F10").unwrap();
        unsafe { assert_ne!(RegisterHotKey(null_mut(), 47, modifiers, key), 0); }
        shortcuts[0] = "Ctrl+Shift+Alt+F10".into();
        platform.shortcuts(true, &shortcuts);
        unsafe { UnregisterHotKey(null_mut(), 47); }
        assert_eq!(platform.shortcut_issue(0), Some(ShortcutIssue::Windows(ERROR_HOTKEY_ALREADY_REGISTERED)));
        assert_eq!(platform.registered_hotkeys[1], registered);

        shortcuts[0] = "Ctrl+Shift+Alt+F10+".into();
        platform.shortcuts(true, &shortcuts);
        assert_eq!(platform.shortcut_issue(0), Some(ShortcutIssue::Invalid));
        assert_eq!(platform.registered_hotkeys[1], registered);

        let close = SHORTCUTS.iter().position(|(action, _, _)| *action == Action::CloseApplication).unwrap();
        shortcuts[close] = SHORTCUTS[close].2.into();
        platform.shortcuts(true, &shortcuts);
        eprintln!("Close this app's tabs [Ctrl+Win+Shift+Alt+W]: {:?}",
            platform.shortcut_issue(close).map_or("registered".into(), |issue| format!("{issue:?}")));
    }
}
