//! Strict versioned metadata snapshot, not a dependency resolver.
use super::{invalid, is_link, validate_name};
use std::{fs, io::{self, Read, Write}, path::Path, sync::atomic::{AtomicU64, Ordering}};
const MAX_BYTES: usize = 4096;
static NEXT: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest { pub name: String, pub memory: Option<super::profile::Plan>, pub toolchain: Option<super::toolchain::Pin> }

impl Manifest {
    // Deliberately a documented canonical TOML subset. Do not silently ignore
    // unknown settings or claim to implement general TOML.
    pub fn parse(text: &str) -> io::Result<Self> {
        if text.len() > MAX_BYTES { return Err(invalid("manifest too large")); }
        let normalized = text.replace("\r\n", "\n");
        let mut lines = normalized.lines();
        let schema = match lines.next() {
            Some("schema = 1") => 1,
            Some("schema = 2") => 2,
            Some("schema = 3") => 3,
            _ => return Err(invalid("unsupported manifest schema")),
        };
        if lines.next() != Some("") || lines.next() != Some("[environment]") {
            return Err(invalid("unsupported manifest layout"));
        }
        let name = lines.next().and_then(|s| s.strip_prefix("name = \"")).and_then(|s| s.strip_suffix('"')).ok_or_else(|| invalid("missing canonical environment name"))?;
        validate_name(name)?;
        if lines.next() != Some("mode = \"virtual\"") {
            return Err(invalid("unsupported environment mode"));
        }
        let (memory, toolchain) = match schema {
            3 => (Some(super::profile_binding::parse(lines.by_ref().take(6))?), Some(super::toolchain::Pin::parse(lines)?)),
            2 => (Some(super::profile_binding::parse(lines)?), None),
            _ => {
                if lines.next().is_some() { return Err(invalid("unsupported manifest fields")); }
                (None, None)
            }
        };
        Ok(Self { name: name.to_owned(), memory, toolchain })
    }
    pub fn snapshot(&self) -> io::Result<String> {
        validate_name(&self.name)?;
        Ok(match (self.memory, &self.toolchain) {
            (None, None) => format!("atto-env-lock-v1\nname={}\nmode=virtual\nresolution=unmaterialized\n", self.name),
            (Some(plan), None) => format!("atto-env-lock-v2\nname={}\nmode=virtual\n{}", self.name, plan),
            (Some(plan), Some(pin)) => format!("atto-env-lock-v3\nname={}\nmode=virtual\n{}{}", self.name, plan, pin.snapshot()),
            (None, Some(_)) => return Err(invalid("toolchain pin requires a memory profile")),
        })
    }
}

pub(crate) fn read_bounded(path: &Path) -> io::Result<String> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || is_link(&meta) || meta.len() > MAX_BYTES as u64 { return Err(invalid("expected bounded regular metadata file")); }
    let mut data = Vec::new();
    fs::File::open(path)?.take((MAX_BYTES + 1) as u64).read_to_end(&mut data)?;
    if data.len() > MAX_BYTES { return Err(invalid("metadata too large")); }
    String::from_utf8(data).map_err(|_| invalid("metadata must be UTF-8"))
}

pub fn read_manifest(root: &Path) -> io::Result<Manifest> {
    super::check_dir(root)?;
    Manifest::parse(&read_bounded(&root.join("atto.env.toml"))?)
}

// Publish completed bytes without replacing an existing name. A hard link is
// required; no unsafe fallback on unsupported filesystems. This is atomic
// name publication on supporting filesystems, not power-loss durability.
pub(crate) fn publish_new(root: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    // Callers supply fixed internal filenames; do not expose arbitrary paths.
    let mut staged = None;
    for _ in 0..128 {
        let p = root.join(format!(".atto-env-lock-tmp-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        match fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(f) => { staged = Some((p, f)); break; },
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    let (temp, mut file) = staged.ok_or_else(|| invalid("temporary filename attempts exhausted"))?;
    let written = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    let result = written.and_then(|_| fs::hard_link(&temp, root.join(name)));
    // A cleanup failure after publication must not imply publication failed.
    // A leftover temp is inert and never interpreted as a lock.
    let _ = fs::remove_file(temp);
    result
}

pub fn lock(root: &Path) -> io::Result<()> {
    let expected = read_manifest(root)?.snapshot()?;
    publish_new(root, "atto.env.lock", expected.as_bytes())
}

pub fn verify_lock(root: &Path) -> io::Result<()> {
    verify_snapshot(root, &read_manifest(root)?)
}

pub(crate) fn verify_snapshot(root: &Path, manifest: &Manifest) -> io::Result<()> {
    let expected = manifest.snapshot()?;
    if read_bounded(&root.join("atto.env.lock"))? != expected { return Err(invalid("lock snapshot does not match manifest")); }
    Ok(())
}
