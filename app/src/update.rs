use std::{path::Path, process::Command, sync::mpsc::{self, Receiver}, time::{SystemTime, UNIX_EPOCH}};
use serde::Deserialize;
use std::os::windows::{ffi::OsStringExt, process::CommandExt};
use windows_sys::Win32::System::{SystemInformation::GetSystemDirectoryW, Threading::CREATE_NO_WINDOW};

#[derive(Deserialize)]
pub struct Release { pub version: String, pub url: String }
pub fn unix_time() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() }
pub fn check(feed: String) -> Receiver<Result<Release, String>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(read(&feed));
    });
    receiver
}
fn read(feed: &str) -> Result<Release, String> {
    let body = if feed.starts_with("https://") {
        let mut system = vec![0u16; 260];
        let length = unsafe { GetSystemDirectoryW(system.as_mut_ptr(), system.len() as u32) } as usize;
        if length == 0 || length >= system.len() { return Err("Windows could not locate its HTTPS client.".into()); }
        let curl = std::path::PathBuf::from(std::ffi::OsString::from_wide(&system[..length])).join("curl.exe");
        let mut command = Command::new(curl);
        command.creation_flags(CREATE_NO_WINDOW);
        command.args(["-q", "--fail", "--silent", "--show-error", "--max-time", "12", "--max-filesize", "65536",
            "--proto", "=https", "--", feed]);
        let output = command.output().map_err(|e| e.to_string())?;
        if !output.status.success() { return Err("The release feed could not be reached.".into()); }
        output.stdout
    } else {
        let path = Path::new(feed);
        if !path.is_absolute() { return Err("Enter an HTTPS URL or an absolute path to a release file.".into()); }
        if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > 65536 { return Err("The release file is too large.".into()); }
        std::fs::read(path).map_err(|e| e.to_string())?
    };
    let release: Release = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    if version(&release.version).is_none() || !release.url.starts_with("https://") {
        return Err("The release feed needs a numeric version and an HTTPS download page.".into());
    }
    Ok(release)
}
fn version(text: &str) -> Option<[u64;3]> {
    let mut parts = text.split('.');
    let version = [parts.next()?.parse().ok()?,parts.next()?.parse().ok()?,parts.next()?.parse().ok()?];
    parts.next().is_none().then_some(version)
}
pub fn available(release: &Release) -> bool {
    version(&release.version) > version(env!("CARGO_PKG_VERSION"))
}
