//! Explicit absolute-executable preview. No materialized toolchain or sandbox.
use std::{ffi::{OsStr, OsString}, io, path::Path, process::{Command, ExitStatus}};

/// Require a matching metadata snapshot and complete named environment before launch.
/// The caller explicitly trusts the executable and the project directory. No
/// protection against an adversarial concurrent filesystem writer is claimed.
pub fn run(root: &Path, program: &OsStr, args: &[OsString]) -> io::Result<ExitStatus> {
    let executable = Path::new(program);
    if !executable.is_absolute() || !executable.is_file() {
        return Err(super::invalid("exec requires an existing absolute executable path"));
    }
    // Windows may implicitly route batch files through cmd.exe. This preview
    // supports native .exe files only, with no command interpreter fallback.
    #[cfg(windows)]
    if !executable.extension().and_then(OsStr::to_str).is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) {
        return Err(super::invalid("exec on Windows requires an explicit .exe path"));
    }
    let manifest = super::lock::read_manifest(root)?;
    super::lock::verify_snapshot(root, &manifest)?;
    // Never silently run a requested memory profile without an enforcement adapter.
    if manifest.memory.is_some() {
        return Err(super::invalid("profile execution requires a verified backend enforcement adapter"));
    }
    super::inspect(root, &manifest.name)?;
    // No ambient environment, no PATH lookup, no project startup script.
    // This does not restrict file, network or child-process access.
    Command::new(executable)
        .args(args)
        .current_dir(root)
        .env_clear()
        .env("ATTO_ENV_NAME", &manifest.name)
        .env("ATTO_ENV_ROOT", root)
        .env("ATTO_ENV_RESOLUTION", "unmaterialized")
        .status()
}
