use atto_venv_cli::{create, init, inspect, list, validate_name};
use std::{fs, path::PathBuf, sync::atomic::{AtomicU64, Ordering}};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        loop {
            let path = std::env::temp_dir().join(format!("atto-env-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }
}
impl Drop for Temp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
#[test] fn names() {
    for name in ["default", "llvm-21", "verification"] { assert!(validate_name(name).is_ok()); }
    for name in ["", "..", "../outside", "a/b", "a\\b", "A", "1a", "a b", "con", "lpt9", "é"] { assert!(validate_name(name).is_err(), "{name}"); }
}
#[test] fn lifecycle() {
    let t = Temp::new();
    init(&t.0).unwrap();
    let original = fs::read(t.0.join("atto.env.toml")).unwrap();
    assert!(init(&t.0).is_err());
    assert_eq!(original, fs::read(t.0.join("atto.env.toml")).unwrap());
    create(&t.0, "z").unwrap(); create(&t.0, "a").unwrap();
    assert!(create(&t.0, "a").is_err());
    assert_eq!(list(&t.0).unwrap(), vec!["a".to_string(), "z".to_string()]);
    assert!(inspect(&t.0, "a").unwrap().contains("state=unmaterialized"));
    assert!(inspect(&t.0, "missing").is_err());
}
#[test] fn incomplete_marker_rejected() {
    let t = Temp::new(); create(&t.0, "a").unwrap();
    fs::write(t.0.join(".atto/envs/a/environment.meta"), "partial").unwrap();
    assert!(inspect(&t.0, "a").is_err()); assert!(list(&t.0).is_err());
}
#[cfg(unix)]
#[test] fn symlink_registry_rejected() {
    let t = Temp::new(); let outside = Temp::new();
    std::os::unix::fs::symlink(&outside.0, t.0.join(".atto")).unwrap();
    assert!(create(&t.0, "a").is_err());
    assert_eq!(fs::read_dir(&outside.0).unwrap().count(), 0);
}
#[test] fn concurrent_duplicate_creation() {
    let t = Temp::new();
    let results: Vec<_> = (0..8).map(|_| { let root = t.0.clone(); std::thread::spawn(move || create(&root, "same").is_ok()) }).collect();
    assert_eq!(results.into_iter().map(|t| t.join().unwrap()).filter(|x| *x).count(), 1);
    assert!(inspect(&t.0, "same").is_ok());
}

#[test] fn name_length_and_ascii_boundaries() {
    assert!(validate_name(&"a".repeat(64)).is_ok());
    assert!(validate_name(&"a".repeat(65)).is_err());
    for c in 0u8..=127 {
        let ch = char::from(c);
        let first = ch.to_string();
        assert_eq!(validate_name(&first).is_ok(), c.is_ascii_lowercase(), "first byte {c}");
        let later = format!("zz{ch}");
        assert_eq!(validate_name(&later).is_ok(), c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-', "later byte {c}");
    }
}
#[test] fn every_single_byte_marker_mutation_rejected() {
    let t = Temp::new(); create(&t.0, "a").unwrap();
    let p = t.0.join(".atto/envs/a/environment.meta"); let original = fs::read(&p).unwrap();
    for i in 0..original.len() {
        let mut mutated = original.clone(); mutated[i] ^= 1;
        fs::write(&p, &mutated).unwrap(); assert!(inspect(&t.0, "a").is_err(), "byte {i}");
    }
    fs::write(&p, original).unwrap(); assert!(inspect(&t.0, "a").is_ok());
}
#[test] fn incomplete_directory_never_overwritten() {
    let t = Temp::new(); create(&t.0, "a").unwrap();
    let p = t.0.join(".atto/envs/a"); fs::remove_file(p.join("environment.meta")).unwrap();
    fs::write(p.join("user-file"), b"preserve").unwrap();
    assert!(create(&t.0, "a").is_err()); assert!(inspect(&t.0, "a").is_err());
    assert_eq!(fs::read(p.join("user-file")).unwrap(), b"preserve");
}
#[cfg(unix)]
#[test] fn symlink_marker_and_named_directory_rejected() {
    let t = Temp::new(); let outside = Temp::new(); create(&t.0, "a").unwrap();
    let marker = t.0.join(".atto/envs/a/environment.meta"); let target = outside.0.join("marker");
    fs::copy(&marker, &target).unwrap(); fs::remove_file(&marker).unwrap();
    std::os::unix::fs::symlink(&target, &marker).unwrap();
    assert!(inspect(&t.0, "a").is_err());
    std::os::unix::fs::symlink(&outside.0, t.0.join(".atto/envs/b")).unwrap();
    assert!(inspect(&t.0, "b").is_err()); assert!(create(&t.0, "b").is_err());
    assert_eq!(fs::read_dir(&outside.0).unwrap().count(), 1);
}
