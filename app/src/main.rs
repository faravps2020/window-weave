#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod model;
#[cfg(windows)]
mod backup;
#[cfg(windows)]
mod diagnostics;
#[cfg(windows)]
mod i18n;
#[cfg(windows)]
mod manager;
#[cfg(windows)]
mod platform;
#[cfg(windows)]
mod rename;
#[cfg(windows)]
mod suggestions;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod update;
#[cfg(test)]
mod acceptance;

#[cfg(windows)]
fn main() -> eframe::Result<()> {
    use eframe::egui::{ViewportBuilder, WindowLevel};
    use std::{cell::{Cell, RefCell}, path::PathBuf, rc::Rc};
    use std::sync::Arc;

    let mut screenshot = None;
    let mut explicit_config = None;
    let mut portable = false;
    let mut background = false;
    let mut sync_startup = false;
    let mut relaunch = false;
    #[cfg(debug_assertions)]
    let mut diagnostics_crash = false;
    let mut args = std::env::args_os().skip(1);
    while let Some(argument) = args.next() {
        match argument.to_str() {
            Some("--screenshot") => screenshot = args.next().map(PathBuf::from).or_else(|| usage()),
            Some("--config") => explicit_config = args.next().map(PathBuf::from).or_else(|| usage()),
            Some("--portable") => portable = true,
            Some("--background") => background = true,
            Some("--sync-startup") => sync_startup = true,
            Some("--relaunch") => relaunch = true,
            #[cfg(debug_assertions)]
            Some("--diagnostics-crash") => diagnostics_crash = true,
            Some("--help") => { println!("Window Weave [--portable] [--config FILE] [--background] [--relaunch] [--screenshot PNG]"); return Ok(()); }
            _ => { usage::<()>(); }
        }
    }
    let default_config = explicit_config.is_none() && !portable;
    let live = screenshot.is_none() || explicit_config.is_some();
    let config = explicit_config.unwrap_or_else(|| {
        if portable {
            std::env::current_exe().ok().and_then(|path| path.parent().map(|path| path.join("window-weave.json")))
                .unwrap_or_else(|| PathBuf::from("window-weave.json"))
        } else {
            std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
                .join("Window Weave").join("settings.json")
        }
    });
    let config = if config.is_absolute() { config } else { std::env::current_dir().unwrap_or_default().join(config) };
    if sync_startup {
        if !default_config || screenshot.is_some() || background { usage::<()>(); }
        let startup = match std::fs::read(&config) {
            Ok(data) => serde_json::from_slice::<model::Settings>(&data).ok().map(|settings| settings.startup),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(model::Settings::default().startup),
            Err(_) => None,
        };
        if startup.is_some_and(|enabled| platform::start_with_windows(enabled).is_ok()) { return Ok(()); }
        std::process::exit(1);
    }
    let _instance = if live {
        let acquired = if relaunch {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
            loop {
                if let Some(instance) = platform::Instance::acquire(&config, false) { break Some(instance); }
                if std::time::Instant::now() >= deadline { break None; }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        } else {
            platform::Instance::acquire(&config, !background)
        };
        let Some(instance) = acquired else { return Ok(()); };
        Some(instance)
    } else { None };
    if live { diagnostics::start(&config); }
    #[cfg(debug_assertions)]
    if diagnostics_crash { panic!("Window Weave diagnostics test"); }
    platform::initialize_dpi();
    let manager = live.then(|| Rc::new(RefCell::new(manager::Manager::with_startup(config, default_config))));
    let icon = Arc::new(eframe::icon_data::from_png_bytes(include_bytes!("../assets/window-weave-256.png"))
        .expect("decode the embedded Window Weave icon"));
    let mut in_tray = background && screenshot.is_none();
    let result = loop {
        if in_tray {
            let Some(manager) = &manager else { break Ok(()); };
            let driver = Rc::clone(manager);
            platform::run_ticks(move || {
                if let Ok(mut manager) = driver.try_borrow_mut() { manager.tick(false); }
            });
            let opened = platform::wait_for_settings(|| {
                let manager = manager.borrow();
                manager.request_settings || manager.edit_group.is_some() ||
                    manager.profile_picker.is_some() || manager.request_quit
            });
            platform::stop_ticks();
            if !opened || manager.borrow().request_quit { break Ok(()); }
        }

        let mut viewport = ViewportBuilder::default()
            .with_icon(Arc::clone(&icon))
            .with_inner_size([1000.0, 710.0]).with_min_inner_size([610.0, 420.0]);
        if screenshot.is_some() {
            viewport = viewport.with_active(false).with_window_level(WindowLevel::AlwaysOnBottom);
        }
        let options = eframe::NativeOptions { viewport, vsync: true, ..eframe::NativeOptions::default() };
        let visible = Rc::new(Cell::new(true));
        let (state, panel, capture) = (manager.clone(), Rc::clone(&visible), screenshot.clone());
        let result = eframe::run_native("Window Weave", options, Box::new(move |creation| {
            Ok(Box::new(ui::App::new(&creation.egui_ctx, state, panel, capture)))
        }));
        if result.is_err() || visible.get() { break result; }
        in_tray = true;
    };
    drop(manager);
    if live { diagnostics::finish(result.is_ok()); }
    result
}

#[cfg(windows)]
fn usage<T>() -> T {
    eprintln!("Window Weave [--portable] [--config FILE] [--background] [--screenshot PNG]");
    std::process::exit(2);
}

#[cfg(not(windows))]
fn main() { eprintln!("Window Weave requires Windows."); }
