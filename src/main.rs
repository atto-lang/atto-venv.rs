use std::{env, io, process::ExitCode, ffi::OsStr};
const HELP: &str = "atto-env 0.1 preview (metadata only)\nCommands: init | create [name] | list | inspect [name] | status [name] | lock | verify-lock | exec -- ABSOLUTE_EXECUTABLE [args...] | develop --command ABSOLUTE_EXECUTABLE [args...]\nExplicit executable preview only; no toolchain materialization, activation, or sandboxing.";
fn run() -> io::Result<ExitCode> {
    let raw: Vec<_> = env::args_os().skip(1).collect();
    let root = env::current_dir()?;
    // Develop's noninteractive form shares the exact exec admission path.
    // No implicit shell, PATH search, installation or ambient activation.
    if raw.first().map(|s| s.as_os_str()) == Some(OsStr::new("develop")) {
        if raw.len() == 2 && raw[1] == OsStr::new("--help") {
            println!("usage: atto develop --command ABSOLUTE_EXECUTABLE [args...]\nMetadata preview; interactive development shells and toolchain resolution are not implemented.");
            return Ok(ExitCode::SUCCESS);
        }
        if raw.len() < 3 || raw[1] != OsStr::new("--command") {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "usage: atto develop --command ABSOLUTE_EXECUTABLE [args...]"));
        }
        let status = atto_venv_cli::exec::run(&root, &raw[2], &raw[3..])?;
        return Ok(ExitCode::from(status.code().filter(|c| (0..=255).contains(c)).unwrap_or(2) as u8));
    }
    if raw.first().map(|s| s.as_os_str()) == Some(OsStr::new("exec")) {
        if raw.len() < 3 || raw[1] != OsStr::new("--") {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "usage: atto-env exec -- ABSOLUTE_EXECUTABLE [args...]"));
        }
        let status = atto_venv_cli::exec::run(&root, &raw[2], &raw[3..])?;
        return Ok(ExitCode::from(status.code().filter(|c| (0..=255).contains(c)).unwrap_or(2) as u8));
    }
    let args: Vec<_> = raw.into_iter().map(|arg| arg.into_string().map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "non-UTF8 argument"))).collect::<io::Result<_>>()?;
    match args.as_slice() {
        [] => println!("{HELP}"),
        [cmd] if cmd == "--help" => println!("{HELP}"),
        [cmd] if cmd == "--version" => println!("atto-env {}", env!("CARGO_PKG_VERSION")),
        [cmd] if cmd == "init" => atto_venv_cli::init(&root)?,
        [cmd] if cmd == "lock" => atto_venv_cli::lock::lock(&root)?,
        [cmd] if cmd == "verify-lock" => { atto_venv_cli::lock::verify_lock(&root)?; println!("metadata snapshot matches; toolchains unmaterialized"); },
        [cmd] if cmd == "list" => for name in atto_venv_cli::list(&root)? { println!("{name}"); },
        [cmd] if cmd == "create" => atto_venv_cli::create(&root, "default")?,
        [cmd, name] if cmd == "create" => atto_venv_cli::create(&root, name)?,
        [cmd] if cmd == "inspect" || cmd == "status" => print!("{}", atto_venv_cli::inspect(&root, "default")?),
        [cmd, name] if cmd == "inspect" || cmd == "status" => print!("{}", atto_venv_cli::inspect(&root, name)?),
        _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, "unsupported command or arguments; see --help")),
    }
    Ok(ExitCode::SUCCESS)
}
fn main() -> ExitCode {
    match run() { Ok(code) => code, Err(e) => { eprintln!("atto-env: {e}"); ExitCode::from(2) } }
}
