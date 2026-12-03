use atto_venv_cli::{init, lock::{lock, verify_lock, Manifest}};
use std::{fs, path::PathBuf, sync::atomic::{AtomicU64, Ordering}};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Temp(PathBuf);
impl Temp { fn new() -> Self { loop {
    let p = std::env::temp_dir().join(format!("atto-lock-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    match fs::create_dir(&p) { Ok(()) => return Self(p), Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue, Err(e) => panic!("{e}") }
} } }
impl Drop for Temp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
fn manifest(name: &str) -> String { format!("schema = 1\n\n[environment]\nname = \"{name}\"\nmode = \"virtual\"\n") }
#[test] fn canonical_snapshot_and_crlf() {
    let m = manifest("default");
    let a = Manifest::parse(&m).unwrap();
    assert_eq!(a, Manifest::parse(&m.replace('\n', "\r\n")).unwrap());
    assert_eq!(a.snapshot().unwrap(), "atto-env-lock-v1\nname=default\nmode=virtual\nresolution=unmaterialized\n");
}
#[test] fn rejects_unknown_duplicate_and_invalid_fields() {
    let m = manifest("default");
    for bad in [m.replace("schema = 1", "schema = 2"), m.replace("virtual", "hermetic"), m.replace("virtual", "reproducible"), format!("{m}tools = []\n"), format!("{m}name = \"other\"\n"), m.replace("default", "../escape"), m.replace("default", "con"), m.replace("default", ""), "x".repeat(4097)] { assert!(Manifest::parse(&bad).is_err(), "{bad}"); }
}
#[test] fn verify_is_read_only_and_lock_never_overwrites() {
    let t = Temp::new(); init(&t.0).unwrap();
    assert!(verify_lock(&t.0).is_err()); assert!(!t.0.join("atto.env.lock").exists());
    lock(&t.0).unwrap(); let p = t.0.join("atto.env.lock"); let before = fs::read(&p).unwrap();
    verify_lock(&t.0).unwrap(); assert!(lock(&t.0).is_err()); assert_eq!(fs::read(p).unwrap(), before);
}
#[test] fn drift_and_every_single_byte_mutation_rejected() {
    let t = Temp::new(); init(&t.0).unwrap(); lock(&t.0).unwrap();
    let p = t.0.join("atto.env.lock"); let original = fs::read(&p).unwrap();
    for i in 0..original.len() { let mut b = original.clone(); b[i] ^= 1; fs::write(&p, b).unwrap(); assert!(verify_lock(&t.0).is_err(), "byte {i}"); }
    fs::write(&p, original).unwrap(); verify_lock(&t.0).unwrap();
    fs::write(t.0.join("atto.env.toml"), manifest("other")).unwrap(); assert!(verify_lock(&t.0).is_err());
}
#[test] fn concurrent_publication_exactly_one_winner() {
    let t = Temp::new(); init(&t.0).unwrap();
    let jobs: Vec<_> = (0..16).map(|_| { let p=t.0.clone(); std::thread::spawn(move || lock(&p).is_ok()) }).collect();
    assert_eq!(jobs.into_iter().map(|j| j.join().unwrap()).filter(|b| *b).count(),1);
    verify_lock(&t.0).unwrap(); assert_eq!(fs::read_dir(&t.0).unwrap().count(),2);
}
#[test] fn invalid_manifest_does_not_publish() {
    let t=Temp::new(); let p=t.0.join("atto.env.toml");
    for bad in [vec![0xff], vec![b'a';4097], b"schema = 2\n".to_vec()] { fs::write(&p,bad).unwrap(); assert!(lock(&t.0).is_err()); assert!(!t.0.join("atto.env.lock").exists()); }
}
#[cfg(unix)]
#[test] fn links_are_rejected_without_mutating_targets() {
    use std::os::unix::fs::symlink;
    let t=Temp::new(); let outside=Temp::new(); init(&outside.0).unwrap(); lock(&outside.0).unwrap();
    let m=t.0.join("atto.env.toml"); symlink(outside.0.join("atto.env.toml"),&m).unwrap(); assert!(lock(&t.0).is_err());
    fs::remove_file(m).unwrap(); init(&t.0).unwrap(); symlink(outside.0.join("atto.env.lock"),t.0.join("atto.env.lock")).unwrap();
    assert!(lock(&t.0).is_err()); assert!(verify_lock(&t.0).is_err()); verify_lock(&outside.0).unwrap();
}
#[test] fn concurrent_manifest_creation_publishes_only_complete_bytes() {
    let t = Temp::new();
    let jobs: Vec<_> = (0..16).map(|_| { let p=t.0.clone(); std::thread::spawn(move || init(&p).is_ok()) }).collect();
    assert_eq!(jobs.into_iter().map(|j| j.join().unwrap()).filter(|b| *b).count(),1);
    assert_eq!(fs::read_to_string(t.0.join("atto.env.toml")).unwrap(), manifest("default"));
    assert_eq!(fs::read_dir(&t.0).unwrap().count(),1);
}
#[test] fn init_preserves_preexisting_manifest() {
    let t=Temp::new(); let p=t.0.join("atto.env.toml");
    fs::write(&p,b"existing\n").unwrap(); assert!(init(&t.0).is_err());
    assert_eq!(fs::read(&p).unwrap(),b"existing\n");
    assert_eq!(fs::read_dir(&t.0).unwrap().count(),1);
}

#[test]
fn profile_schema_preserves_all_requested_budgets_in_lock() {
    use atto_venv_cli::{init_profile, profile::{Backend,Plan}};
    for b in Backend::ALL {
        let t=Temp::new();
        let p=Plan::new(b,65536,131072,4294967296).unwrap();
        init_profile(&t.0,"verification",p).unwrap();
        let text=fs::read_to_string(t.0.join("atto.env.toml")).unwrap();
        let m=Manifest::parse(&text).unwrap();
        assert_eq!(m.memory,Some(p));
        assert_eq!(m,Manifest::parse(&text.replace('\n',"\r\n")).unwrap());
        lock(&t.0).unwrap();
        assert_eq!(fs::read_to_string(t.0.join("atto.env.lock")).unwrap(),
            format!("atto-env-lock-v2\nname=verification\nmode=virtual\n{p}"));
        verify_lock(&t.0).unwrap();
    }
}
#[test]
fn profile_drift_and_schema_downgrade_are_rejected() {
    use atto_venv_cli::{init_profile, profile::{Backend,Plan}};
    let t=Temp::new();
    init_profile(&t.0,"verification",Plan::new(Backend::Llvm,1,2,3).unwrap()).unwrap();
    lock(&t.0).unwrap();
    let mf=t.0.join("atto.env.toml"); let lf=t.0.join("atto.env.lock");
    let original=fs::read_to_string(&mf).unwrap(); let locked=fs::read(&lf).unwrap();
    for changed in [
        original.replace("llvm","forge"),
        original.replace("stack_bytes = 1","stack_bytes = 2"),
        original.replace("continuation_bytes = 2","continuation_bytes = 3"),
        original.replace("heap32_bytes = 3","heap32_bytes = 4"),
        manifest("verification"),
    ] {
        fs::write(&mf,changed).unwrap();
        assert!(verify_lock(&t.0).is_err());
        assert!(lock(&t.0).is_err());
        assert_eq!(fs::read(&lf).unwrap(),locked);
    }
    fs::write(&mf,original).unwrap();
    for i in 0..locked.len() {
        let mut b=locked.clone(); b[i]^=1; fs::write(&lf,b).unwrap();
        assert!(verify_lock(&t.0).is_err(),"byte {i}");
    }
    fs::write(&lf,locked).unwrap(); verify_lock(&t.0).unwrap();
}

#[test]
fn toolchain_lock_binds_every_field_and_preserves_legacy_versions() {
    use atto_venv_cli::{init_toolchain, profile::{Backend,Plan}, toolchain::Pin};
    let pin=Pin::new("1.2.3",&"a".repeat(40),&"b".repeat(64),"x86_64-unknown-linux-gnu","wasm32-unknown-unknown","runtime-v1","ref32-v1").unwrap();
    for backend in Backend::ALL {
        let t=Temp::new(); let plan=Plan::new(backend,1,2,3).unwrap();
        init_toolchain(&t.0,"verification",plan,&pin).unwrap();
        lock(&t.0).unwrap(); verify_lock(&t.0).unwrap();
        let mf=t.0.join("atto.env.toml"); let lf=t.0.join("atto.env.lock");
        let original=fs::read_to_string(&mf).unwrap(); let locked=fs::read(&lf).unwrap();
        let m=Manifest::parse(&original).unwrap(); assert_eq!(m.memory,Some(plan)); assert_eq!(m.toolchain,Some(pin.clone()));
        assert_eq!(m,Manifest::parse(&original.replace('\n',"\r\n")).unwrap());
        assert_eq!(String::from_utf8(locked.clone()).unwrap(),format!("atto-env-lock-v3\nname=verification\nmode=virtual\n{plan}{}",pin.snapshot()));
        for (a,b) in [("1.2.3","1.2.4"),("runtime-v1","runtime-v2"),("ref32-v1","ref32-v2"),("x86_64-unknown-linux-gnu","aarch64-apple-darwin"),("wasm32-unknown-unknown","wasm32-wasi")] {
            fs::write(&mf,original.replace(a,b)).unwrap(); assert!(verify_lock(&t.0).is_err()); assert_eq!(fs::read(&lf).unwrap(),locked);
        }
        let downgrade=original.split("\n[toolchain]").next().unwrap().replace("schema = 3","schema = 2");
        fs::write(&mf,downgrade).unwrap(); assert!(verify_lock(&t.0).is_err());
        fs::write(&mf,&original).unwrap(); verify_lock(&t.0).unwrap();
    }
}
#[test]
fn impossible_toolchain_without_memory_cannot_encode() {
    use atto_venv_cli::toolchain::Pin;
    let pin=Pin::new("1.2.3",&"a".repeat(40),&"b".repeat(64),"host","target","runtime-v1","ref32-v1").unwrap();
    assert!(Manifest{name:"verification".into(),memory:None,toolchain:Some(pin)}.snapshot().is_err());
}
