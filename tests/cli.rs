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
    for args in [&["exec", "--", "echo"][..], &["develop"], &["create", "../outside"], &["create", "a", "b"], &["create", "con"], &["init", "extra", "operand"], &["--unknown"]] { reject(t.run(args)); }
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

#[test] fn named_manifest_selects_default_registry_operations() {
    let t = Temp::new(); ok(t.run(&["init", "verification"])); ok(t.run(&["create"]));
    assert_eq!(ok(t.run(&["list"])), "verification\n");
    assert_eq!(ok(t.run(&["status"])), ok(t.run(&["inspect", "verification"])));
    ok(t.run(&["lock"]));
    assert!(ok(t.run(&["exec", "--", env!("CARGO_BIN_EXE_atto-env"), "--version"])).starts_with("atto-env "));
    reject(t.run(&["init", "another"]));
}
#[test] fn corrupt_manifest_blocks_implicit_selection_without_mutation() {
    let t = Temp::new(); reject(t.run(&["init", "../bad"]));
    assert_eq!(fs::read_dir(&t.0).unwrap().count(), 0);
    fs::write(t.0.join("atto.env.toml"), b"invalid").unwrap();
    for cmd in ["create", "status", "inspect"] { reject(t.run(&[cmd])); }
    assert!(!t.0.join(".atto").exists());
    assert_eq!(fs::read(t.0.join("atto.env.toml")).unwrap(), b"invalid");
}
#[cfg(unix)]
#[test] fn linked_manifest_blocks_implicit_selection() {
    let t = Temp::new(); std::os::unix::fs::symlink(t.0.join("absent"), t.0.join("atto.env.toml")).unwrap();
    reject(t.run(&["create"])); assert!(!t.0.join(".atto").exists());
}

#[test]
fn memory_plan_is_canonical_and_read_only() {
    let t = Temp::new();
    for backend in ["rs", "java", "llvm", "forge", "wasm", "net", "cranelift", "js"] {
        let out = ok(t.run(&["plan", backend, "65536", "131072", "4294967296"]));
        assert_eq!(out, format!("atto-memory-plan-v1\nbackend={backend}\nstack_bytes=65536\ncontinuation_bytes=131072\nheap32_bytes=4294967296\ntotal_bytes=4295163904\nresolution=unmaterialized\nenforcement=unverified\n"));
    }
    assert_eq!(fs::read_dir(&t.0).unwrap().count(), 0);
}
#[test]
fn memory_plan_rejects_unrepresentable_or_unknown_values_without_writes() {
    let t = Temp::new();
    for args in [
        ["plan","rs","0","0","4294967297"],
        ["plan","rs","18446744073709551615","1","0"],
        ["plan","rs","01","0","0"],
        ["plan","hdl","0","0","0"],
        ["plan","LLVM","0","0","0"],
    ] { reject(t.run(&args)); }
    reject(t.run(&["plan","rs","0","0"]));
    assert_eq!(fs::read_dir(&t.0).unwrap().count(), 0);
}

#[test]
fn profile_init_and_lock_never_claim_enforcement_or_launch() {
    let t=Temp::new();
    ok(t.run(&["init-profile","verification","llvm","65536","131072","4294967296"]));
    ok(t.run(&["create"]));
    ok(t.run(&["lock"]));
    assert!(ok(t.run(&["verify-lock"])).contains("unmaterialized"));
    let lock=fs::read_to_string(t.0.join("atto.env.lock")).unwrap();
    assert!(lock.starts_with("atto-env-lock-v2\nname=verification\n"));
    assert!(lock.ends_with("enforcement=unverified\n"));
    let out=t.run(&["exec","--",env!("CARGO_BIN_EXE_atto-env"),"--version"]);
    assert_eq!(out.status.code(),Some(2));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("enforcement adapter"));
}
#[test]
fn invalid_profile_never_creates_manifest() {
    let t=Temp::new();
    for args in [
        ["init-profile","../bad","rs","1","2","3"],
        ["init-profile","test","hdl","1","2","3"],
        ["init-profile","test","rs","1","2","4294967297"],
        ["init-profile","test","rs","18446744073709551615","1","0"],
    ] { reject(t.run(&args)); }
    assert_eq!(fs::read_dir(&t.0).unwrap().count(),0);
}

#[test]
fn artifact_import_verify_and_corruption() {
    let t=Temp::new();
    let digest="ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    reject(t.run(&["artifact","verify",digest]));
    assert_eq!(fs::read_dir(&t.0).unwrap().count(),0);
    fs::write(t.0.join("fixture"),b"abc").unwrap();
    for _ in 0..2 {
        assert!(ok(t.run(&["artifact","import",digest,"fixture"])).contains("toolchain not materialized"));
    }
    assert!(ok(t.run(&["artifact","verify",digest])).contains("bytes verified"));
    let blob=t.0.join(".atto/store/sha256").join(digest);
    assert_eq!(fs::read(&blob).unwrap(),b"abc");
    fs::write(&blob,b"wrong").unwrap();
    reject(t.run(&["artifact","verify",digest]));
    reject(t.run(&["artifact","import",digest,"fixture"]));
    assert_eq!(fs::read(&blob).unwrap(),b"wrong");
}
#[test]
fn artifact_mismatch_and_invalid_digest_do_not_publish() {
    let t=Temp::new();
    let digest="ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    fs::write(t.0.join("fixture"),b"wrong").unwrap();
    reject(t.run(&["artifact","import","../bad","fixture"]));
    assert!(!t.0.join(".atto").exists());
    reject(t.run(&["artifact","import",digest,"fixture"]));
    assert_eq!(fs::read_dir(t.0.join(".atto/store/sha256")).unwrap().count(),0);
    assert_eq!(fs::read(t.0.join("fixture")).unwrap(),b"wrong");
}

#[test]
fn offline_sync_checks_locked_cached_bytes_without_materializing() {
    let t=Temp::new();
    let source="aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let digest="ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let sync=["sync","--locked","--offline"];
    reject(t.run(&sync));
    assert_eq!(fs::read_dir(&t.0).unwrap().count(),0);
    ok(t.run(&["init-toolchain","verification","llvm","1","2","3","1.2.3",source,digest,"x86_64-unknown-linux-gnu","wasm32-unknown-unknown","runtime-v1","ref32-v1"]));
    ok(t.run(&["create"])); ok(t.run(&["lock"])); reject(t.run(&sync));
    assert!(!t.0.join(".atto/store").exists());
    fs::write(t.0.join("fixture"),b"abc").unwrap();
    ok(t.run(&["artifact","import",digest,"fixture"]));
    let lock=t.0.join("atto.env.lock");let before=fs::read(&lock).unwrap();
    assert!(ok(t.run(&sync)).contains("toolchain not materialized"));
    assert_eq!(fs::read(&lock).unwrap(),before);
    assert!(ok(t.run(&["inspect"])).contains("state=unmaterialized"));
    reject(t.run(&["exec","--",env!("CARGO_BIN_EXE_atto-env"),"--version"]));
    fs::write(t.0.join(".atto/store/sha256").join(digest),b"wrong").unwrap(); reject(t.run(&sync));
    assert_eq!(fs::read(&lock).unwrap(),before);
    reject(t.run(&["sync","--locked"]));
}
#[test]
fn invalid_toolchain_pin_never_creates_manifest() {
    let t=Temp::new();
    reject(t.run(&["init-toolchain","verification","llvm","1","2","3","1.2.3","bad","bad","host","target","runtime-v1","ref32-v1"]));
    assert_eq!(fs::read_dir(&t.0).unwrap().count(),0);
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

#[test]
fn develop_never_bypasses_requested_profile() {
    let t = Temp::new();
    ok(t.run(&["init-profile","verification","llvm","1","2","3"]));
    ok(t.run(&["create"])); ok(t.run(&["lock"]));
    let bin = env!("CARGO_BIN_EXE_atto-env");
    reject(t.run(&["develop","--command",bin,"--version"]));
    reject(t.run(&["exec","--",bin,"--version"]));
}

#[test]
fn locked_materialization_is_idempotent_and_independent_of_cache() {
    let t=Temp::new();
    let source="aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let digest="ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let cmd=["materialize","--locked","--offline"];
    reject(t.run(&cmd)); reject(t.run(&["verify-materialized"]));
    assert_eq!(fs::read_dir(&t.0).unwrap().count(),0);
    ok(t.run(&["init-toolchain","verification","llvm","1","2","3","1.2.3",source,digest,"host","target","runtime-v1","ref32-v1"]));
    ok(t.run(&["create"])); ok(t.run(&["lock"])); reject(t.run(&cmd));
    let dir=t.0.join(".atto/envs/verification");
    assert_eq!(fs::read_dir(&dir).unwrap().count(),1);
    fs::write(t.0.join("fixture"),b"abc").unwrap();
    ok(t.run(&["artifact","import",digest,"fixture"]));
    for _ in 0..2 { assert!(ok(t.run(&cmd)).contains("executable installation unverified")); }
    ok(t.run(&["verify-materialized"]));
    let blobs:Vec<_>=fs::read_dir(&dir).unwrap().map(|e|e.unwrap().path()).filter(|p|p.extension().and_then(|x|x.to_str())==Some("blob")).collect();
    assert_eq!(blobs.len(),1); assert_eq!(fs::read(&blobs[0]).unwrap(),b"abc");
    fs::remove_file(t.0.join(".atto/store/sha256").join(digest)).unwrap();
    reject(t.run(&cmd)); reject(t.run(&["sync","--locked","--offline"]));
    ok(t.run(&["verify-materialized"]));
    reject(t.run(&["exec","--",env!("CARGO_BIN_EXE_atto-env"),"--version"]));
    reject(t.run(&["develop","--command",env!("CARGO_BIN_EXE_atto-env"),"--version"]));
    fs::write(&blobs[0],b"corrupt").unwrap(); reject(t.run(&["verify-materialized"]));
}
#[test]
fn materialization_cannot_reuse_stale_lock_identity() {
    let t=Temp::new();
    let source="aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let digest="ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let cmd=["materialize","--locked","--offline"];
    ok(t.run(&["init-toolchain","verification","llvm","1","2","3","1.2.3",source,digest,"host","target","runtime-v1","ref32-v1"]));
    ok(t.run(&["create"]));ok(t.run(&["lock"]));
    fs::write(t.0.join("fixture"),b"abc").unwrap();ok(t.run(&["artifact","import",digest,"fixture"]));ok(t.run(&cmd));
    let mf=t.0.join("atto.env.toml");let lf=t.0.join("atto.env.lock");
    let changed=fs::read_to_string(&mf).unwrap().replace("runtime-v1","runtime-v2");
    fs::write(&mf,changed).unwrap();
    reject(t.run(&cmd));reject(t.run(&["verify-materialized"]));
    fs::remove_file(&lf).unwrap();ok(t.run(&["lock"]));
    reject(t.run(&["verify-materialized"]));ok(t.run(&cmd));ok(t.run(&["verify-materialized"]));
    let dir=t.0.join(".atto/envs/verification");
    assert_eq!(fs::read_dir(&dir).unwrap().count(),3);
}

#[test]
fn doctor_is_read_only_and_separates_cache_from_materialized_data() {
    let t=Temp::new();
    let source="aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let digest="ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let report=||ok(t.run(&["doctor"]));
    assert!(report().contains("manifest=missing\n"));
    assert_eq!(fs::read_dir(&t.0).unwrap().count(),0);
    ok(t.run(&["init-toolchain","verification","llvm","1","2","3","1.2.3",source,digest,"host","target","runtime-v1","ref32-v1"]));
    assert!(report().contains("lock=missing\n"));
    ok(t.run(&["create"])); ok(t.run(&["lock"]));
    let out=report();assert!(out.contains("cache=missing\nmaterialized_data=missing\n"));assert!(out.contains("data_ready=false\n"));
    assert!(!t.0.join(".atto/store").exists());
    fs::write(t.0.join("fixture"),b"abc").unwrap();
    ok(t.run(&["artifact","import",digest,"fixture"]));
    assert!(report().contains("cache=verified\nmaterialized_data=missing\n"));
    ok(t.run(&["materialize","--locked","--offline"]));
    assert!(report().contains("data_ready=true\n"));
    fs::remove_file(t.0.join(".atto/store/sha256").join(digest)).unwrap();
    let out=report();assert!(out.contains("cache=missing\nmaterialized_data=verified\n"));assert!(out.contains("data_ready=true\n"));
    assert!(out.ends_with("publisher_authenticity=unverified\nabi_compatibility=unverified\nbackend_enforcement=unverified\ncompiler_execution=not-authorized\n"));
    fs::write(t.0.join("atto.env.lock"),b"stale").unwrap();
    let out=report();assert!(out.contains("lock=invalid-or-unreadable\n"));assert!(out.contains("cache=not-checked\nmaterialized_data=not-checked\n"));
    assert!(out.contains("data_ready=false\n"));
}

#[test]
fn backend_report_matches_metadata_without_authorizing_execution() {
    let t=Temp::new();
    let source="aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let digest="ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    reject(t.run(&["backend-request"]));
    assert_eq!(fs::read_dir(&t.0).unwrap().count(),0);
    ok(t.run(&["init-toolchain","verification","llvm","1","2","3","1.2.3",source,digest,"host","target","runtime-v1","ref32-v1"]));
    ok(t.run(&["create"]));ok(t.run(&["lock"]));
    reject(t.run(&["backend-request"]));
    fs::write(t.0.join("fixture"),b"abc").unwrap();ok(t.run(&["artifact","import",digest,"fixture"]));ok(t.run(&["materialize","--locked","--offline"]));
    let expected=ok(t.run(&["backend-request"]));
    let lock=t.0.join("atto.env.lock");let before=fs::read(&lock).unwrap();
    assert!(expected.contains("guest_aot=true\nguest_zero_gc=true\n"));
    let path=t.0.join("report");
    fs::write(&path,&expected).unwrap();
    assert_eq!(ok(t.run(&["check-backend-report","report"])),"metadata-match-only; authenticity=unverified; enforcement=unverified; launch=denied\n");
    let bin=env!("CARGO_BIN_EXE_atto-env");
    reject(t.run(&["exec","--",bin,"--version"]));
    reject(t.run(&["develop","--command",bin,"--version"]));
    for changed in [expected.replace("backend=llvm","backend=forge"),expected.replace("target=target","target=other"),expected.replace("guest_zero_gc=true","guest_zero_gc=false"),expected.replace("effective_stack_bytes=1","effective_stack_bytes=2"),format!("{expected}authority=verified\n")] {
        fs::write(&path,changed).unwrap();reject(t.run(&["check-backend-report","report"]));
    }
    assert_eq!(fs::read(&lock).unwrap(),before);
    fs::write(&path,&expected).unwrap();
    let dir=t.0.join(".atto/envs/verification");
    let blob=fs::read_dir(dir).unwrap().map(|e|e.unwrap().path()).find(|p|p.extension().and_then(|s|s.to_str())==Some("blob")).unwrap();
    fs::write(blob,b"corrupt").unwrap();
    reject(t.run(&["backend-request"]));reject(t.run(&["check-backend-report","report"]));
}

#[test]
fn native_header_check_rehashes_materialization_and_never_authorizes_launch() {
    use sha2::{Digest,Sha256};
    let host=match (std::env::consts::OS,std::env::consts::ARCH){
        ("linux","x86_64")=>"x86_64-unknown-linux-gnu",("linux","aarch64")=>"aarch64-unknown-linux-gnu",
        ("macos","x86_64")=>"x86_64-apple-darwin",("macos","aarch64")=>"aarch64-apple-darwin",
        ("windows","x86_64")=>"x86_64-pc-windows-msvc",("windows","aarch64")=>"aarch64-pc-windows-msvc",
        _=>return,
    };
    let t=Temp::new();
    let bin=env!("CARGO_BIN_EXE_atto-env");
    let bytes=fs::read(bin).unwrap();
    let digest=format!("{:x}",Sha256::digest(&bytes));
    reject(t.run(&["check-native-header"]));
    ok(t.run(&["init-toolchain","verification","rs","1","2","3","1.2.3","aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",&digest,host,"wasm32-unknown-unknown","runtime-v1","ref32-v1"]));
    ok(t.run(&["create"]));ok(t.run(&["lock"]));
    reject(t.run(&["check-native-header"]));
    fs::write(t.0.join("fixture"),bytes).unwrap();
    ok(t.run(&["artifact","import",&digest,"fixture"]));ok(t.run(&["materialize","--locked","--offline"]));
    assert_eq!(ok(t.run(&["check-native-header"])),"native-header-candidate-match; authenticity=unverified; loadability=unverified; launch=denied\n");
    reject(t.run(&["exec","--",bin,"--version"]));reject(t.run(&["develop","--command",bin,"--version"]));
    let blob=fs::read_dir(t.0.join(".atto/envs/verification")).unwrap().map(|e|e.unwrap().path()).find(|p|p.extension().and_then(|x|x.to_str())==Some("blob")).unwrap();
    fs::write(blob,b"wrong").unwrap();reject(t.run(&["check-native-header"]));
}
#[test]
fn digest_verified_non_native_data_is_not_a_native_candidate(){
    let t=Temp::new();let digest="ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    ok(t.run(&["init-toolchain","verification","rs","1","2","3","1.2.3","aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",digest,"x86_64-unknown-linux-gnu","wasm32-unknown-unknown","runtime-v1","ref32-v1"]));
    ok(t.run(&["create"]));ok(t.run(&["lock"]));fs::write(t.0.join("fixture"),b"abc").unwrap();
    ok(t.run(&["artifact","import",digest,"fixture"]));ok(t.run(&["materialize","--locked","--offline"]));
    ok(t.run(&["verify-materialized"]));reject(t.run(&["check-native-header"]));
}

#[test]
fn generation_publication_requires_verified_locked_data_and_full_expected_identity(){
    use sha2::{Digest,Sha256};
    let t=Temp::new();let zero="0".repeat(64);
    let digest="ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let publish=["generation-publish","0",&zero,&zero];
    reject(t.run(&publish));assert_eq!(fs::read_dir(&t.0).unwrap().count(),0);
    ok(t.run(&["init-toolchain","verification","llvm","1","2","3","1.2.3","aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",digest,"host","target","runtime-v1","ref32-v1"]));
    ok(t.run(&["create"]));ok(t.run(&["lock"]));
    let dir=t.0.join(".atto/envs/verification");
    assert!(ok(t.run(&["generation-status"])).contains("epoch=0\n"));
    reject(t.run(&publish));assert!(!dir.join("generations").exists());
    fs::write(t.0.join("fixture"),b"abc").unwrap();ok(t.run(&["artifact","import",digest,"fixture"]));
    ok(t.run(&["materialize","--locked","--offline"]));
    let lock=format!("{:x}",Sha256::digest(fs::read(t.0.join("atto.env.lock")).unwrap()));
    let first=ok(t.run(&publish));assert!(first.contains("epoch=1\n"));assert!(first.contains(&format!("lock_sha256={lock}\nartifact_sha256={digest}\n")));
    assert_eq!(first,ok(t.run(&["generation-status"])));
    reject(t.run(&publish));reject(t.run(&["generation-publish","1",&"a".repeat(64),digest]));
    assert_eq!(first,ok(t.run(&["generation-status"])));
    let blob=fs::read_dir(&dir).unwrap().map(|e|e.unwrap().path()).find(|p|p.extension().and_then(|s|s.to_str())==Some("blob")).unwrap();
    fs::write(&blob,b"wrong").unwrap();
    reject(t.run(&["generation-publish","1",&lock,digest]));
    assert_eq!(first,ok(t.run(&["generation-status"])));
    reject(t.run(&["exec","--",env!("CARGO_BIN_EXE_atto-env"),"--version"]));
    assert_eq!(fs::read_dir(dir.join("generations")).unwrap().count(),1);
}

#[test]
fn synced_generation_cli_reports_explicit_outcome(){
    let t=Temp::new();let zero="0".repeat(64);
    let digest="ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let publish=["generation-publish-synced","0",&zero,&zero];
    reject(t.run(&publish));assert_eq!(fs::read_dir(&t.0).unwrap().count(),0);
    ok(t.run(&["init-toolchain","verification","llvm","1","2","3","1.2.3","aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",digest,"host","target","runtime-v1","ref32-v1"]));
    ok(t.run(&["create"]));ok(t.run(&["lock"]));
    fs::write(t.0.join("fixture"),b"abc").unwrap();
    ok(t.run(&["artifact","import",digest,"fixture"]));
    ok(t.run(&["materialize","--locked","--offline"]));
    let journal=t.0.join(".atto/envs/verification/generations");
    assert!(!journal.exists());
    #[cfg(unix)]
    {
        let receipt=ok(t.run(&publish));
        assert!(receipt.contains("epoch=1\n"));
        assert!(receipt.ends_with("sync_receipt=directory-synced\n"));
        let status=ok(t.run(&["generation-status"]));
        assert_eq!(receipt,status+"sync_receipt=directory-synced\n");
        reject(t.run(&publish));
        assert_eq!(fs::read_dir(&journal).unwrap().count(),1);
    }
    #[cfg(not(unix))]
    {
        reject(t.run(&publish));
        assert!(!journal.exists());
    }
    reject(t.run(&["exec","--",env!("CARGO_BIN_EXE_atto-env"),"--version"]));
}
