use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=window-weave.rc");
    println!("cargo:rerun-if-changed=assets/window-weave.ico");
    println!("cargo:rerun-if-env-changed=RC");
    println!("cargo:rerun-if-changed=release-date.txt");
    let date = fs::read_to_string("release-date.txt").expect("read release date");
    println!("cargo:rustc-env=WINDOW_WEAVE_RELEASE_DATE={}", date.trim());
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let parts = ["MAJOR", "MINOR", "PATCH"].map(|part| {
        env::var(format!("CARGO_PKG_VERSION_{part}")).unwrap()
    });
    let numbers = format!("{},{},{},0", parts[0], parts[1], parts[2]);
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let resource = out.join("window-weave.res");
    let header = out.join("window-weave-version.h");
    fs::write(&header, format!(
        "#define WEAVE_VERSION {numbers}\n#define WEAVE_VERSION_TEXT \"{version}\"\n"
    )).expect("write version header");

    let compiler = resource_compiler();
    let status = Command::new(&compiler)
        .args(["/nologo", "/I"]).arg(&out)
        .arg("/fo").arg(&resource)
        .arg("window-weave.rc")
        .status()
        .unwrap_or_else(|error| panic!("Could not start Windows resource compiler {compiler:?}: {error}"));
    assert!(status.success(), "Windows resource compiler failed: {status}");
    println!("cargo:rustc-link-arg-bin=window-weave={}", resource.display());
}

fn resource_compiler() -> PathBuf {
    if let Some(compiler) = env::var_os("RC") {
        return compiler.into();
    }
    if let Some(paths) = env::var_os("PATH") {
        if let Some(compiler) = env::split_paths(&paths).map(|path| path.join("rc.exe")).find(|path| path.is_file()) {
            return compiler;
        }
    }
    let arch = match env::var("HOST").unwrap_or_default().split('-').next() {
        Some("i686") => "x86",
        Some("aarch64") => "arm64",
        _ => "x64",
    };
    let sdk = env::var_os("WindowsSdkDir").map(PathBuf::from).or_else(|| {
        let program_files = env::var_os("ProgramFiles(x86)").map(PathBuf::from).or_else(|| {
            let system_root = PathBuf::from(env::var_os("SystemRoot")?);
            Some(system_root.parent()?.join("Program Files (x86)"))
        })?;
        Some(program_files.join("Windows Kits/10"))
    });
    if let Some(sdk) = sdk {
        if let Ok(versions) = fs::read_dir(sdk.join("bin")) {
            if let Some(compiler) = versions.flatten().filter_map(|entry| {
                let version = entry.file_name().to_str()?
                    .split('.').map(str::parse::<u32>).collect::<Result<Vec<_>, _>>().ok()?;
                let compiler = entry.path().join(arch).join("rc.exe");
                compiler.is_file().then_some((version, compiler))
            }).max_by(|left, right| left.0.cmp(&right.0)).map(|(_, compiler)| compiler) {
                return compiler;
            }
        }
    }
    PathBuf::from("rc.exe")
}
