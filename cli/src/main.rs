use std::{env, io, process::ExitCode, ffi::OsStr};
const HELP: &str = "atto-env 0.1 preview (metadata only)\nCommands: init [name] | init-profile NAME BACKEND STACK_BYTES CONTINUATION_BYTES HEAP32_BYTES | init-toolchain NAME BACKEND STACK CONTINUATION HEAP32 VERSION SOURCE_COMMIT SHA256 HOST TARGET RUNTIME_ABI MEMORY_ABI | sync --locked --offline | materialize --locked --offline | verify-materialized | generation-status | generation-publish EPOCH LOCK_SHA256 ARTIFACT_SHA256 | generation-publish-synced EPOCH LOCK_SHA256 ARTIFACT_SHA256 | backend-request | check-backend-report PATH | check-native-header | doctor | create [name] | list | inspect [name] | status [name] | lock | verify-lock | plan BACKEND STACK_BYTES CONTINUATION_BYTES HEAP32_BYTES | artifact import SHA256 PATH | artifact verify SHA256 | exec -- ABSOLUTE_EXECUTABLE [args...] | develop --command ABSOLUTE_EXECUTABLE [args...]\nExplicit executable preview only; no executable toolchain installation, activation, or sandboxing.";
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
        [cmd, name] if cmd == "init" => atto_venv_cli::init_named(&root, name)?,
        [cmd, name, backend, stack, continuation, heap] if cmd == "init-profile" =>
            atto_venv_cli::init_profile(&root, name, atto_venv_cli::profile::Plan::parse(backend, stack, continuation, heap)?)?,
        [cmd, name, backend, stack, continuation, heap, version, commit, digest, host, target, runtime, memory] if cmd == "init-toolchain" => {
            let plan = atto_venv_cli::profile::Plan::parse(backend, stack, continuation, heap)?;
            let pin = atto_venv_cli::toolchain::Pin::new(version, commit, digest, host, target, runtime, memory)?;
            atto_venv_cli::init_toolchain(&root, name, plan, &pin)?;
        },
        [cmd, locked, offline] if cmd == "sync" && locked == "--locked" && offline == "--offline" => {
            atto_venv_cli::sync_locked_offline(&root)?;
            println!("locked artifact bytes verified; toolchain not materialized by this command; enforcement unverified");
        },
        [cmd, locked, offline] if cmd == "materialize" && locked == "--locked" && offline == "--offline" => {
            atto_venv_cli::materialize_locked_offline(&root)?;
            println!("locked artifact data materialized; executable installation unverified; enforcement unverified");
        },
        [cmd] if cmd == "verify-materialized" => {
            atto_venv_cli::verify_materialized(&root)?;
            println!("locked artifact data verified; executable installation unverified; enforcement unverified");
        },
        [cmd, backend, stack, continuation, heap] if cmd == "plan" => print!("{}", atto_venv_cli::profile::Plan::parse(backend, stack, continuation, heap)?),
        [cmd, action, digest, path] if cmd == "artifact" && action == "import" => {
            atto_venv_cli::artifact::import(&root, digest, std::path::Path::new(path))?;
            println!("artifact bytes verified; toolchain not materialized");
        },
        [cmd, action, digest] if cmd == "artifact" && action == "verify" => {
            atto_venv_cli::artifact::verify(&root, digest)?;
            println!("artifact bytes verified; toolchain not materialized");
        },
        [cmd] if cmd == "backend-request" => print!("{}", atto_venv_cli::backend_request(&root)?),
        [cmd, path] if cmd == "check-backend-report" => {
            atto_venv_cli::check_backend_report(&root, std::path::Path::new(path))?;
            println!("metadata-match-only; authenticity=unverified; enforcement=unverified; launch=denied");
        },
        [cmd] if cmd == "check-native-header" => {
            atto_venv_cli::check_native_header(&root)?;
            println!("native-header-candidate-match; authenticity=unverified; loadability=unverified; launch=denied");
        },
        [cmd] if cmd == "generation-status" => print!("{}", atto_venv_cli::format_generation_head(atto_venv_cli::generation_status(&root)?)),
        [cmd, epoch, lock, artifact] if cmd == "generation-publish-synced" => {
            use atto_venv_cli::generation_journal::SyncOutcome;
            let expected=atto_venv_cli::parse_generation_head(epoch,lock,artifact)?;
            match atto_venv_cli::publish_generation_synced(&root,expected)? {
                SyncOutcome::DirectorySynced(head)=>{
                    print!("{}sync_receipt=directory-synced\n",atto_venv_cli::format_generation_head(head));
                },
                SyncOutcome::AlreadyAdvanced=>{
                    return Err(io::Error::new(io::ErrorKind::InvalidInput,"stale generation expectation"));
                },
                SyncOutcome::VisibleSyncUnconfirmed{head,error}=>{
                    print!("{}sync_receipt=visible-sync-unconfirmed\n",atto_venv_cli::format_generation_head(head));
                    eprintln!("atto-env: generation visible, directory sync unconfirmed: {error}; recover before retry");
                    return Ok(ExitCode::from(3));
                },
            }
        },
        [cmd, epoch, lock, artifact] if cmd == "generation-publish" => {
            let expected=atto_venv_cli::parse_generation_head(epoch,lock,artifact)?;
            let head=atto_venv_cli::publish_generation(&root,expected)?;
            print!("{}",atto_venv_cli::format_generation_head(head));
        },
        [cmd] if cmd == "doctor" => print!("{}", atto_venv_cli::diagnose(&root)),
        [cmd] if cmd == "lock" => atto_venv_cli::lock::lock(&root)?,
        [cmd] if cmd == "verify-lock" => { atto_venv_cli::lock::verify_lock(&root)?; println!("metadata snapshot matches; toolchains unmaterialized"); },
        [cmd] if cmd == "list" => for name in atto_venv_cli::list(&root)? { println!("{name}"); },
        [cmd] if cmd == "create" => atto_venv_cli::create(&root, &atto_venv_cli::selected_name(&root)?)?,
        [cmd, name] if cmd == "create" => atto_venv_cli::create(&root, name)?,
        [cmd] if cmd == "inspect" || cmd == "status" => print!("{}", atto_venv_cli::inspect(&root, &atto_venv_cli::selected_name(&root)?)?),
        [cmd, name] if cmd == "inspect" || cmd == "status" => print!("{}", atto_venv_cli::inspect(&root, name)?),
        _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, "unsupported command or arguments; see --help")),
    }
    Ok(ExitCode::SUCCESS)
}
fn main() -> ExitCode {
    match run() { Ok(code) => code, Err(e) => { eprintln!("atto-env: {e}"); ExitCode::from(2) } }
}
