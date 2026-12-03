//! Black-box tests against the actual Cargo-built executable.
use std::{fs, path::PathBuf, process::{Command, Output}, sync::atomic::{AtomicU64, Ordering}};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        loop {
            let p = std::env::temp_dir().join(format!("atto-env-cli-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            match fs::create_dir(&p) {
                Ok(()) => return Self(p),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_atto-env")).current_dir(&self.0).args(args).output().unwrap()
    }
}
impl Drop for Temp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
fn ok(o: Output) -> String { assert_eq!(o.status.code(), Some(0), "{:?}", o); assert!(o.stderr.is_empty()); String::from_utf8(o.stdout).unwrap() }
fn reject(o: Output) { assert_eq!(o.status.code(), Some(2), "{:?}", o); assert!(o.stdout.is_empty()); assert!(!o.stderr.is_empty()); }
#[test] fn help_version_do_not_mutate() {
    let t = Temp::new(); assert!(ok(t.run(&["--help"])).contains("metadata only"));
    assert!(ok(t.run(&["--version"])).starts_with("atto-env "));
    assert_eq!(fs::read_dir(&t.0).unwrap().count(), 0);
}
#[test] fn default_and_named_lifecycle() {
    let t = Temp::new(); ok(t.run(&["init"])); ok(t.run(&["create"])); ok(t.run(&["create", "alpha"]));
    assert_eq!(ok(t.run(&["list"])), "alpha\ndefault\n");
    assert_eq!(ok(t.run(&["inspect"])), ok(t.run(&["status", "default"])));
    assert!(ok(t.run(&["inspect", "alpha"])).contains("state=unmaterialized"));
}
#[test] fn duplicate_preserves_bytes() {
    let t = Temp::new(); ok(t.run(&["init"])); ok(t.run(&["create"]));
    let p = t.0.join("atto.env.toml"); let m = t.0.join(".atto/envs/default/environment.meta");
    let before = (fs::read(&p).unwrap(), fs::read(&m).unwrap());
    reject(t.run(&["init"])); reject(t.run(&["create", "default"]));
    assert_eq!(before, (fs::read(p).unwrap(), fs::read(m).unwrap()));
}
#[test] fn invalid_commands_and_paths_do_not_mutate() {
    let t = Temp::new();
    for args in [&["exec", "--", "echo"][..], &["develop"], &["create", "../outside"], &["create", "a", "b"], &["create", "con"], &["init", "extra"], &["--unknown"]] { reject(t.run(args)); }
    assert_eq!(fs::read_dir(&t.0).unwrap().count(), 0);
}
#[test] fn read_operations_never_create_registry() {
    let t = Temp::new(); for cmd in ["list", "inspect", "status"] { reject(t.run(&[cmd])); }
    assert_eq!(fs::read_dir(&t.0).unwrap().count(), 0);
}
#[test] fn corrupted_marker_fails_without_partial_listing() {
    let t = Temp::new(); ok(t.run(&["create", "a"])); ok(t.run(&["create", "z"]));
    fs::write(t.0.join(".atto/envs/z/environment.meta"), b"bad").unwrap();
    reject(t.run(&["list"])); reject(t.run(&["status", "z"]));
    assert!(ok(t.run(&["inspect", "a"])).contains("unmaterialized"));
}
#[test] fn registry_file_is_not_overwritten() {
    let t = Temp::new(); let p = t.0.join(".atto"); fs::write(&p, b"sentinel").unwrap();
    reject(t.run(&["create"])); assert_eq!(fs::read(p).unwrap(), b"sentinel");
}
#[cfg(unix)]
#[test] fn non_utf8_argument_rejected() {
    use std::os::unix::ffi::OsStrExt;
    let t = Temp::new();
    reject(Command::new(env!("CARGO_BIN_EXE_atto-env")).current_dir(&t.0).arg("create").arg(std::ffi::OsStr::from_bytes(b"a\xff")).output().unwrap());
    assert_eq!(fs::read_dir(&t.0).unwrap().count(), 0);
}
#[test] fn metadata_lock_workflow() {
    let t = Temp::new(); reject(t.run(&["verify-lock"])); ok(t.run(&["init"])); ok(t.run(&["lock"]));
    assert_eq!(ok(t.run(&["verify-lock"])), "metadata snapshot matches; toolchains unmaterialized\n");
    reject(t.run(&["lock"])); reject(t.run(&["lock", "extra"]));
    fs::write(t.0.join("atto.env.lock"), b"corrupted").unwrap(); reject(t.run(&["verify-lock"]));
}

#[test] fn exec_requires_complete_matching_metadata_and_absolute_program() {
    let t = Temp::new();
    let binary = env!("CARGO_BIN_EXE_atto-env");
    let args = ["exec", "--", binary, "--version"];
    reject(t.run(&args));
    ok(t.run(&["init"])); ok(t.run(&["lock"]));
    reject(t.run(&args)); // no registered environment
    ok(t.run(&["create"]));
    assert!(ok(t.run(&args)).starts_with("atto-env "));
    reject(t.run(&["exec", "--", "atto-env", "--version"]));
    reject(t.run(&["exec", binary, "--version"]));
    fs::write(t.0.join("atto.env.lock"), b"wrong").unwrap();
    reject(t.run(&args));
}

#[cfg(unix)]
#[test] fn exec_preserves_native_args_status_and_drops_ambient_environment() {
    use std::os::unix::ffi::OsStrExt;
    let t = Temp::new();
    ok(t.run(&["init"])); ok(t.run(&["lock"])); ok(t.run(&["create"]));
    let script = t.0.join("probe.sh");
    fs::write(&script, b"[ \"${ATTO_ENV_SENTINEL+x}\" != x ] || exit 91\n[ \"$ATTO_ENV_NAME\" = default ] || exit 92\n[ \"$ATTO_ENV_RESOLUTION\" = unmaterialized ] || exit 93\n[ \"$PWD\" = \"$ATTO_ENV_ROOT\" ] || exit 94\nprintf '<%s>\\n' \"$@\"\nexit 17\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_atto-env")).current_dir(&t.0)
        .env("ATTO_ENV_SENTINEL", "must-not-propagate")
        .args(["exec", "--", "/bin/sh"]).arg(&script)
        .args(["--", "", "a b"]).arg(std::ffi::OsStr::from_bytes(b"x\xff"))
        .output().unwrap();
    assert_eq!(out.status.code(), Some(17));
    assert_eq!(out.stdout, b"<-->\n<>\n<a b>\n<x\xff>\n");
    assert!(out.stderr.is_empty());
}

#[test]
fn develop_requires_matching_metadata_and_explicit_command() {
    let t = Temp::new();
    let bin = env!("CARGO_BIN_EXE_atto-env");
    assert!(ok(t.run(&["develop", "--help"])).contains("--command"));
    assert_eq!(fs::read_dir(&t.0).unwrap().count(), 0);
    reject(t.run(&["develop"]));
    reject(t.run(&["develop", "--command"]));
    reject(t.run(&["develop", "--command", "atto-env", "--version"]));
    reject(t.run(&["develop", "--command", bin, "--version"]));
    ok(t.run(&["init"]));
    ok(t.run(&["lock"]));
    reject(t.run(&["develop", "--command", bin, "--version"]));
    ok(t.run(&["create"]));
    assert_eq!(ok(t.run(&["develop", "--command", bin, "--version"])),
               ok(t.run(&["exec", "--", bin, "--version"])));
    fs::write(t.0.join("atto.env.lock"), b"wrong").unwrap();
    reject(t.run(&["develop", "--command", bin, "--version"]));
}

#[cfg(unix)]
#[test]
fn develop_preserves_native_argument_values_and_status() {
    use std::os::unix::ffi::OsStrExt;
    let t = Temp::new();
    ok(t.run(&["init"])); ok(t.run(&["lock"])); ok(t.run(&["create"]));
    let out = Command::new(env!("CARGO_BIN_EXE_atto-env")).current_dir(&t.0)
        .env("ATTO_ENV_SENTINEL", "must-not-propagate")
        .args(["develop", "--command", "/bin/sh", "-c",
               "[ \"${ATTO_ENV_SENTINEL+x}\" != x ] || exit 91; printf '<%s>\\n' \"$@\"; exit 17", "probe", "--", "", "a b"])
        .arg(std::ffi::OsStr::from_bytes(b"x\xff"))
        .output().unwrap();
    assert_eq!(out.status.code(), Some(17));
    assert_eq!(out.stdout, b"<-->\n<>\n<a b>\n<x\xff>\n");
    assert!(out.stderr.is_empty());
}
