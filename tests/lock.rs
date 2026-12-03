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
