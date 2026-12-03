//! Local metadata-only environment registry. Not a sandbox or toolchain resolver.
use std::{fs, io, path::{Path, PathBuf}};
pub mod lock;
pub mod exec;
pub mod profile;
pub mod profile_binding;
pub mod artifact;
pub mod toolchain;
pub mod backend_report;
pub mod native_header;
pub mod doctor;
pub mod generation;
pub mod generation_journal;

const MARKER: &str = "atto-env-v1\nmode=virtual\nstate=unmaterialized\n";

fn invalid(msg: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidInput, msg) }

pub fn validate_name(name: &str) -> io::Result<()> {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 || !bytes[0].is_ascii_lowercase()
        || !bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-') {
        return Err(invalid("name must match [a-z][a-z0-9-]{0,63}"));
    }
    if matches!(name, "con" | "prn" | "aux" | "nul" | "com1" | "com2" | "com3" | "com4" | "com5" | "com6" | "com7" | "com8" | "com9" | "lpt1" | "lpt2" | "lpt3" | "lpt4" | "lpt5" | "lpt6" | "lpt7" | "lpt8" | "lpt9") {
        return Err(invalid("reserved Windows device name"));
    }
    Ok(())
}

fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT: conservatively reject all reparse points.
        meta.file_attributes() & 0x400 != 0 || meta.file_type().is_symlink()
    }
    #[cfg(not(windows))]
    { meta.file_type().is_symlink() }
}
fn check_dir(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() || is_link(&meta) { return Err(invalid("expected non-symlink directory")); }
    Ok(())
}
fn ensure_dir(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => check_dir(path),
        Err(e) => Err(e),
    }
}
fn registry(root: &Path, create: bool) -> io::Result<PathBuf> {
    check_dir(root)?;
    let state = root.join(".atto");
    let envs = state.join("envs");
    for path in [&state, &envs] {
        if create { ensure_dir(path)?; } else { check_dir(path)?; }
    }
    Ok(envs)
}
pub fn init(root: &Path) -> io::Result<()> {
    init_named(root, "default")
}
pub fn init_named(root: &Path, name: &str) -> io::Result<()> {
    validate_name(name)?;
    check_dir(root)?;
    let manifest = format!("schema = 1\n\n[environment]\nname = \"{name}\"\nmode = \"virtual\"\n");
    lock::publish_new(root, "atto.env.toml", manifest.as_bytes())
}
pub fn init_profile(root: &Path, name: &str, plan: profile::Plan) -> io::Result<()> {
    validate_name(name)?;
    check_dir(root)?;
    let manifest = format!("schema = 2\n\n[environment]\nname = \"{name}\"\nmode = \"virtual\"\n{}", profile_binding::render(plan));
    lock::publish_new(root, "atto.env.toml", manifest.as_bytes())
}
pub fn init_toolchain(root: &Path, name: &str, plan: profile::Plan, pin: &toolchain::Pin) -> io::Result<()> {
    validate_name(name)?;
    check_dir(root)?;
    let manifest = format!("schema = 3\n\n[environment]\nname = \"{name}\"\nmode = \"virtual\"\n{}{}", profile_binding::render(plan), pin.render());
    lock::publish_new(root, "atto.env.toml", manifest.as_bytes())
}
/// Offline read-only preflight: verify declared identity and cached bytes, not
/// executable installation, publisher authenticity, or backend enforcement.
pub fn sync_locked_offline(root: &Path) -> io::Result<()> {
    let manifest = lock::read_manifest(root)?;
    lock::verify_snapshot(root, &manifest)?;
    let pin = manifest.toolchain.as_ref().ok_or_else(|| invalid("sync requires schema-3 toolchain pin"))?;
    inspect(root, &manifest.name)?;
    artifact::verify(root, pin.digest())
}
/// Materialize a separate, lock-keyed data copy; never an activated executable.
pub fn materialize_locked_offline(root: &Path) -> io::Result<()> {
    let manifest = lock::read_manifest(root)?;
    lock::verify_snapshot(root, &manifest)?;
    let pin = manifest.toolchain.as_ref().ok_or_else(|| invalid("materialize requires schema-3 toolchain pin"))?;
    inspect(root, &manifest.name)?;
    let dir = registry(root, false)?.join(&manifest.name);
    artifact::materialize(root, &dir, pin.digest(), manifest.snapshot()?.as_bytes())
}
/// Recheck the currently locked materialized data independently of the cache.
pub fn verify_materialized(root: &Path) -> io::Result<()> {
    let manifest = lock::read_manifest(root)?;
    lock::verify_snapshot(root, &manifest)?;
    let pin = manifest.toolchain.as_ref().ok_or_else(|| invalid("verify-materialized requires schema-3 toolchain pin"))?;
    inspect(root, &manifest.name)?;
    let dir = registry(root, false)?.join(&manifest.name);
    artifact::verify_materialized(&dir, pin.digest(), manifest.snapshot()?.as_bytes())
}
/// Read-only, digest-bound native header candidate check. Does not execute.
pub fn check_native_header(root:&Path)->io::Result<()> {
    let manifest=lock::read_manifest(root)?;
    lock::verify_snapshot(root,&manifest)?;
    let pin=manifest.toolchain.as_ref().ok_or_else(||invalid("native header check requires schema-3 toolchain pin"))?;
    inspect(root,&manifest.name)?;
    let dir=registry(root,false)?.join(&manifest.name);
    let prefix=artifact::verified_native_prefix(&dir,pin.digest(),manifest.snapshot()?.as_bytes())?;
    native_header::compare(&prefix,pin.host(),native_header::current_host()?)
}
/// Requested strict AOT/zero-GC comparison template, not a backend attestation.
pub fn backend_request(root: &Path) -> io::Result<backend_report::Report> {
    use sha2::{Digest, Sha256};
    let manifest = lock::read_manifest(root)?;
    lock::verify_snapshot(root, &manifest)?;
    let pin = manifest.toolchain.as_ref().ok_or_else(|| invalid("backend request requires schema-3 toolchain pin"))?;
    let plan = manifest.memory.ok_or_else(|| invalid("backend request requires memory profile"))?;
    inspect(root, &manifest.name)?;
    let snapshot = manifest.snapshot()?;
    let dir = registry(root, false)?.join(&manifest.name);
    artifact::verify_materialized(&dir, pin.digest(), snapshot.as_bytes())?;
    let fingerprint = format!("{:x}", Sha256::digest(snapshot.as_bytes()));
    backend_report::Report::new(plan.backend().name(), &fingerprint, pin.digest(), pin.runtime_abi(),
        pin.memory_abi(), pin.version(), pin.source_commit(), pin.host(), pin.target(),
        backend_report::Budgets::new(plan.stack(), plan.continuation(), plan.heap())?, true, true)
}
/// Read-only comparison of an externally supplied declaration. A match is
/// never launch authorization; it proves neither provenance nor enforcement.
pub fn check_backend_report(root: &Path, path: &Path) -> io::Result<()> {
    let expected = backend_request(root)?;
    let actual = backend_report::Report::parse(&lock::read_bounded(path)?)?;
    if backend_report::compare(&expected, &actual) != backend_report::Match::MetadataMatchOnly {
        return Err(invalid("backend report does not match locked request"));
    }
    Ok(())
}
pub fn selected_name(root: &Path) -> io::Result<String> {
    check_dir(root)?;
    match fs::symlink_metadata(root.join("atto.env.toml")) {
        Ok(_) => Ok(lock::read_manifest(root)?.name),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok("default".to_owned()),
        Err(e) => Err(e),
    }
}
pub fn create(root: &Path, name: &str) -> io::Result<()> {
    validate_name(name)?;
    let dir = registry(root, true)?.join(name);
    fs::create_dir(&dir)?; // Never overwrite an existing name or follow a symlink.
    // If interrupted before marker completion, inspect/list reject the incomplete entry.
    lock::publish_new(&dir, "environment.meta", MARKER.as_bytes())
}
pub fn inspect(root: &Path, name: &str) -> io::Result<String> {
    validate_name(name)?;
    let dir = registry(root, false)?.join(name);
    check_dir(&dir)?;
    let marker = dir.join("environment.meta");
    let meta = fs::symlink_metadata(&marker)?;
    if !meta.is_file() || is_link(&meta) || meta.len() != MARKER.len() as u64 {
        return Err(invalid("invalid environment marker"));
    }
    use std::io::Read;
    let mut data = String::new();
    fs::File::open(marker)?.take((MARKER.len() + 1) as u64).read_to_string(&mut data)?;
    if data != MARKER { return Err(invalid("invalid or incomplete environment marker")); }
    Ok(data)
}
pub fn list(root: &Path) -> io::Result<Vec<String>> {
    let registry = registry(root, false)?;
    let mut names = Vec::new();
    for item in fs::read_dir(registry)? {
        let name = item?.file_name().into_string().map_err(|_| invalid("non-UTF8 environment entry"))?;
        inspect(root, &name)?;
        names.push(name);
    }
    names.sort();
    Ok(names)
}

/// Diagnose the current project without writing, downloading or executing.
/// Cache and local data are checked independently after metadata admission.
pub fn diagnose(root: &Path) -> doctor::Report {
    use doctor::{Check, Report, Schema};
    let manifest = match lock::read_manifest(root) {
        Ok(m) => m,
        Err(e) => return Report::new(Check::from_result::<()>(Err(e)), Schema::Unknown),
    };
    let schema = if manifest.toolchain.is_some() { Schema::Toolchain } else if manifest.memory.is_some() { Schema::Profile } else { Schema::Metadata };
    let mut report = Report::new(Check::Verified, schema);
    report.lock = Check::from_result(lock::verify_snapshot(root, &manifest));
    report.registry = Check::from_result(inspect(root, &manifest.name));
    if let Some(pin) = manifest.toolchain.as_ref() {
        if report.metadata_ready() {
            report.cache = Check::from_result(artifact::verify(root, pin.digest()));
            report.materialized = Check::from_result((|| {
                let dir = registry(root, false)?.join(&manifest.name);
                artifact::verify_materialized(&dir, pin.digest(), manifest.snapshot()?.as_bytes())
            })());
        }
    } else {
        report.cache = Check::NotApplicable;
        report.materialized = Check::NotApplicable;
    }
    report
}
