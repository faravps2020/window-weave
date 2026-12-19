use crate::model::{valid_profile_directory, Settings, SHORTCUTS};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const FORMAT: &str = "window-weave-settings";
const VERSION: u32 = 1;
const MAX_BACKUP_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Backup {
    format: String,
    version: u32,
    settings: Settings,
}

pub fn suggested_name() -> String {
    use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};
    let mut time: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut time); }
    format!("window-weave-settings_{:04}-{:02}-{:02}_{:02}-{:02}.json",
        time.wYear, time.wMonth, time.wDay, time.wHour, time.wMinute)
}

pub fn export(path: &Path, settings: &Settings) -> Result<PathBuf, String> {
    let bytes = serde_json::to_vec_pretty(&snapshot(settings)).map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_BACKUP_BYTES { return Err("The settings exceed the 32 MB backup limit.".into()); }
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS}, Storage::FileSystem::MoveFileW};
    stage_bytes(path, &bytes, |staged| {
        let source: Vec<_> = staged.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut destination = path.to_owned();
        let mut suffix = 2;
        loop {
            let target: Vec<_> = destination.as_os_str().encode_wide().chain(Some(0)).collect();
            if unsafe { MoveFileW(source.as_ptr(), target.as_ptr()) } != 0 { return Ok(destination); }
            let error = std::io::Error::last_os_error();
            if !error.raw_os_error().is_some_and(|code| code as u32 == ERROR_ALREADY_EXISTS || code as u32 == ERROR_FILE_EXISTS) {
                return Err(error);
            }
            let mut name = path.file_stem().unwrap_or_default().to_os_string();
            name.push(format!("_{suffix}"));
            if let Some(extension) = path.extension() { name.push("."); name.push(extension); }
            destination.set_file_name(name);
            suffix += 1;
        }
    })
}

pub fn recovery_copy(config: &Path, settings: &Settings) -> Result<PathBuf, String> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let mut name = config.file_stem().unwrap_or_default().to_os_string();
    name.push(format!(".before-import-{stamp}.json"));
    let path = config.with_file_name(name);
    export(&path, settings)
}

pub fn import(path: &Path) -> Result<Settings, String> {
    let mut bytes = Vec::new();
    File::open(path).and_then(|file| file.take(MAX_BACKUP_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_BACKUP_BYTES { return Err("The backup file exceeds 32 MB.".into()); }
    let document: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Invalid backup JSON. {error}"))?;
    if document.get("format").and_then(|value| value.as_str()) != Some(FORMAT) {
        return Err("Select a Window Weave settings backup.".into());
    }
    if document.get("version").and_then(|value| value.as_u64()) != Some(u64::from(VERSION)) {
        return Err("This backup version is unsupported.".into());
    }
    let backup: Backup = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Invalid backup settings. {error}"))?;
    let canonical = serde_json::to_value(snapshot(&backup.settings)).map_err(|error| error.to_string())?;
    if document != canonical {
        return Err("The backup has missing, unrecognized, or nonportable settings.".into());
    }
    let settings = backup.settings;
    let mut ids = HashSet::new();
    if settings.shortcuts.len() != SHORTCUTS.len() ||
        !(84..=420).contains(&settings.appearance.max_width) ||
        !(128..=640).contains(&settings.appearance.drag_size) ||
        settings.chrome_aliases.iter().any(|(key, profile)| {
            key.is_empty() || !Path::new(&profile.data).is_absolute() || profile.data.contains(['|', '\0']) ||
                !valid_profile_directory(&profile.directory)
        }) ||
        settings.groups.iter().any(|group| {
            group.id == 0 || !ids.insert(group.id) ||
                group.position.is_some_and(|position| position.width <= 0 || position.height <= 0) ||
                group.members.iter().flatten().any(|member| member.identity.is_empty())
        }) {
        return Err("The backup contains invalid group or preference values.".into());
    }
    Ok(settings)
}

fn snapshot(settings: &Settings) -> Backup {
    let mut settings = settings.clone();
    settings.shortcuts.resize_with(SHORTCUTS.len(), String::new);
    for member in settings.groups.iter_mut().flat_map(|group| group.members.iter_mut().flatten()) {
        member.unbind();
    }
    Backup { format: FORMAT.into(), version: VERSION, settings }
}

pub fn write_json(path: &Path, data: &impl Serialize) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(data).map_err(|error| error.to_string())?;
    stage_bytes(path, &bytes, |scratch| fs::rename(scratch, path))
}

fn stage_bytes<T>(path: &Path, bytes: &[u8], publish: impl FnOnce(&Path) -> std::io::Result<T>) -> Result<T, String> {
    let write = || -> std::io::Result<T> {
        if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let scratch = path.with_file_name(format!(".window-weave-{}-{stamp}.tmp", std::process::id()));
        let mut file = OpenOptions::new().write(true).create_new(true).open(&scratch)?;
        let staged = file.write_all(bytes).and_then(|_| file.sync_all());
        drop(file);
        let result = staged.and_then(|_| publish(&scratch));
        if result.is_err() { let _ = fs::remove_file(scratch); }
        result
    };
    write().map_err(|error| error.to_string())
}
