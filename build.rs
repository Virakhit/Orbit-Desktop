use std::{env, fs, path::PathBuf, process::Command};

// Use the Windows SDK already required by the native MSVC build. Cargo can
// run outside a Developer Prompt, where rc.exe isn't necessarily on PATH.
fn resource_compiler() -> PathBuf {
    let sdk = env::var_os("WindowsSdkDir").map(PathBuf::from).or_else(|| {
        env::var_os("ProgramFiles(x86)").map(|p| PathBuf::from(p).join("Windows Kits/10"))
    });
    sdk.and_then(|dir| {
        fs::read_dir(dir.join("bin"))
            .ok()?
            .flatten()
            .map(|entry| entry.path().join("x64/rc.exe"))
            .filter(|p| p.is_file())
            .max()
    })
    .unwrap_or_else(|| "rc.exe".into())
}

fn main() {
    println!("cargo:rerun-if-changed=assets/orbit.ico");
    println!("cargo:rerun-if-env-changed=WindowsSdkDir");
    if env::var("TARGET").as_deref() != Ok("x86_64-pc-windows-msvc") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let script = out.join("orbit.rc");
    let resource = out.join("orbit.res");
    fs::copy("assets/orbit.ico", out.join("orbit.ico")).unwrap();
    fs::write(&script, "1 ICON \"orbit.ico\"\n").unwrap();
    let status = Command::new(resource_compiler())
        .current_dir(&out)
        .args(["/nologo", "/fo", "orbit.res", "orbit.rc"])
        .status()
        .expect("Install the Windows SDK resource compiler (rc.exe)");
    assert!(
        status.success(),
        "Failed to compile the Orbit application icon"
    );
    println!(
        "cargo:rustc-link-arg-bin=orbit-desktop={}",
        resource.display()
    );
}
