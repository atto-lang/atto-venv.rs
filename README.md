# atto-venv-cli

Canonical AttoLang virtual environments and reproducible development tooling. Rust implementation and tests; Atto-native components can follow. No Python dependency. Keep the executable `atto-env` for the existing `atto env` dispatcher ([atto-cli #48](https://github.com/atto-lang/atto-cli/pull/48)). `atto venv` and `atto develop` are planned main-CLI aliases. Standalone `atto-env develop --command ABSOLUTE_EXECUTABLE [args...]` shares the exact exec admission path; rejects schema-2/3 execution until backend enforcement is qualified.

## Preview
```sh
cargo fetch --locked
cargo test --locked --offline
cargo build --locked --offline
cargo install --path . --locked --offline
atto-env init verification
atto-env create
atto-env lock
atto-env verify-lock
atto-env exec -- /absolute/path/to/executable arg1
```

Commands: init [name], create [name], list, inspect [name], status [name], lock, verify-lock, exec -- ABSOLUTE_EXECUTABLE [args...]. Strict schema-1, schema-2 and schema-3 metadata only; named manifest selects default environment. Missing manifest allows legacy default registry operations; invalid or linked manifest fails closed. Exec verifies metadata, clears initial child environment and uses an explicit executable; not a sandbox or resolved toolchain. Atomic no-replace publication on supported filesystems; not a guarantee against hostile concurrent writers or power loss.

## Backend-neutral memory plan

```sh
atto-env plan llvm 65536 131072 4294967296
```

The four operands specify backend and stack, continuation, and logical heap32 budget in bytes. Supported names: rs, java, llvm, forge, wasm, net, cranelift, js. Zero is a valid requested budget. The heap limit is 2^32 bytes (end-exclusive logical address space, not usable allocation capacity). Stack and continuation limits are independent unsigned budgets; total uses checked u64 arithmetic. Invalid names, noncanonical decimal, overflow and heap32 oversize are rejected without writes. Output is canonical metadata with enforcement=unverified and resolution=unmaterialized; this does not configure a compiler, allocate memory, modify the lock, or attest to zero-GC. HDL applicability is undecided, not silently mapped to another backend.

## Locked memory profile (schema 2)

```sh
atto-env init-profile verification llvm 65536 131072 4294967296
atto-env create
atto-env lock
atto-env verify-lock
```

This opt-in manifest binds backend and all three byte budgets into a version-2 lock, while schema 1 and its exact version-1 lock bytes remain supported. Changes to any requested budget or backend invalidate the existing lock. Unknown, reordered, duplicated or noncanonical fields fail closed. This is metadata consistency, not cryptographic authentication or actual toolchain materialization. `exec` rejects schema-2 profiles until a qualified backend adapter can enforce them; it never silently launches an unenforced profile. The prior standalone `plan` command is read-only and unchanged.

## Local content-addressed artifact store

```sh
atto-env artifact import <expected-lowercase-sha256> /path/to/local-artifact
atto-env artifact verify <expected-lowercase-sha256>
```

Blobs are stored as data in `.atto/store/sha256/<digest>`. The expected digest must come from a trusted source. A streaming SHA-256 check using the pinned Rust `sha2` crate verifies up to 1 GiB per object. Completed synchronized staging files are published via no-replace hard links; valid existing objects are reused only after rehashing, and corrupted objects are never silently replaced. Failed imports can leave empty store directories; an interrupted writer may leave inert staging files. No executable installation, signature verification, automatic repair, hostile concurrent filesystem guarantee, or crash-durability claim. Schema 3 binds a requested object digest into the environment lock; the store still does not launch objects. The previously dependency-free build now has a checksum-pinned Rust dependency closure; prefetch with `cargo fetch --locked` before offline Cargo builds and tests.

## Locked toolchain preflight (schema 3)

```sh
atto-env init-toolchain verification llvm 65536 131072 268435456 <version> <source-commit> <sha256> <host> <target> <runtime-abi> <memory-abi>
atto-env create
atto-env lock
atto-env artifact import <sha256> /path/to/local-artifact
atto-env sync --locked --offline
```

All seven identity fields are mandatory, canonical and locked together with the backend and memory plan. Source commit and digest are nonzero lowercase 40/64-hex identifiers; other fields are bounded lowercase ASCII tokens, not semantic version or target-triple validation. These identifiers are user-supplied assertions, not trusted provenance or actual ABI compatibility. Schema 1 and 2 remain byte-compatible. The sync preview is a read-only preflight: it verifies the exact lock, complete registry marker and cached artifact bytes; it never downloads, writes an activation record, sets executable permissions or launches a compiler. Success does not imply materialization, authenticity or enforcement. Missing/corrupt content or metadata fails closed. Schema 3 remains non-executable pending a qualified adapter.

## Environment architecture

See [Nix/venv-inspired environment design](docs/environment-design.md) for proposed profiles, immutable shared cache, explicit activation trust and verification obligations.

## Locked data materialization

```sh
atto-env materialize --locked --offline
atto-env verify-materialized
```

After the schema-3 workflow above, materialize copies and hashes the cached bytes into a separate file in the named environment. The filename is `toolchain-<sha256-of-canonical-lock>-<artifact-sha256>.blob`. It is published with a single synchronized no-replace hard link from staging, not a link to the cache inode. Matching valid copies are reused; corrupted destinations remain intact and fail verification. A change to any lock identity selects a different file. Old files are not automatically deleted. Verification rechecks the current exact manifest/lock and local data copy without needing the original cache. No executable bits or activation records are added; the registry marker still reports an unmaterialized executable environment. This is a data-only transaction, not an executable installation or a publisher/ABI attestation. Assumes trusted project directory and no concurrent external metadata rewrites; no power-loss durability guarantee. Never launch schema-2/3 environments until a qualified enforcement adapter exists.

## Read-only environment diagnosis

`atto-env doctor` emits canonical line-oriented diagnostics for manifest, lock, registry, cached data and materialized data. Missing and invalid/unreadable checks are distinct from not-checked and not-applicable. A successful diagnostic command means the report was produced, not that an environment is ready; use verify-lock, sync or verify-materialized for strict exit-status gates. Cache and materialized data can differ independently. The report never grants execution authorization, authenticates a publisher or certifies ABI or backend enforcement. No writes or downloads.

## Strict backend report comparison (proposal)

After locked data materialization, `atto-env backend-request` emits a canonical comparison template, **not an observed backend report**. `atto-env check-backend-report PATH` compares a bounded external declaration with that template and rechecks the locked artifact data. The initial diagnostic policy requests exact effective stack, continuation and heap32 budgets, AOT and zero-GC guest claims, and exact backend, lock digest, artifact digest, version, source commit, host, target, runtime ABI and memory ABI. Even an exact match prints `metadata-match-only; authenticity=unverified; enforcement=unverified; launch=denied`. No executable or external process is launched, no report is persisted as authority, and no lock format changes. Real adapter attestation, compatibility validation, signed provenance and compiler-generated guest receipts remain mandatory before activation. See [shared qualification matrix PR #1000](https://github.com/atto-lang/atto-platform-conformance/pull/1000).

## Native header candidate diagnostic

`atto-env check-native-header` revalidates the current schema-3 lock and registry and hashes the entire materialized artifact while retaining at most 64 KiB of those same bytes. It compares a bounded little-endian 64-bit ELF, PE32+ or thin Mach-O candidate header with the requested host OS family and architecture and the current process architecture. Only x86_64/aarch64 on Linux, macOS and Windows are initially supported. ELF is not proof of Linux, ET_DYN may be a shared library, and header fields do not prove loader compatibility, minimum OS, libc, code signing, executable structure or ABI. Universal binaries, scripts, JARs, Wasm modules and other managed payloads require distinct qualified adapter contracts; this diagnostic is not a universal backend gate. Host and guest target are deliberately distinct. Even success prints `native-header-candidate-match; authenticity=unverified; loadability=unverified; launch=denied`. No launch or permissions change.

## Roadmap
Full versioned TOML, durable transactions and recovery, authenticated pinned toolchain resolution, artifact-to-lock binding, native executable discovery, offline sync, named profiles, shell activation, main CLI aliases, optional Nix/Mise providers and real isolation. Schema-2 locks already bind requested stack/continuation/heap32 budgets; memory ABI fingerprints, actual backend enforcement and native guest conformance remain future work. Compiler-native analysis remains backend-owned. See [shared Ref32 proposal](https://github.com/atto-lang/atto-common-source/pull/26) and [conformance](https://github.com/atto-lang/atto-platform-conformance).

## Verification
`cargo test --locked --offline` and `cargo build --locked --offline`. Prior unrenamed tree 379f584eb44234a90fd42c5cfd0a1038c24c4603 passed 29/29 Linux Rust tests ([carrier run](https://github.com/gha-indie-worker-test/atto-ci/actions/runs/47195652639)). Historical, not evidence of this revised head. Native CI checks stable Rust and Rust 1.78.0 on Linux, macOS and Windows, records the exact checked-out commit/tree and toolchain, prefetches checksum-locked dependencies, and runs offline tests, build and package installation. Follow [org governance](https://github.com/atto-lang/.github/blob/main/AGENTS.md). Private source exports require independent exact-scope authorization; zero-step runs are NOT_EXECUTED. All backend guest memory parity remains NOT_VERIFIED.


<!-- atto-cli-bootstrap:begin -->

## AttoLang CLI component

AttoLang virtual environment manager.

### Responsibilities

Create, lock, synchronize and verify isolated development environments.

### Command-line interface

Target launcher interface:

```bash
atto venv --help
```

Command availability depends on implementation,
launcher registration and release qualification.

### Architecture requirements

- All user-facing executables must be written in Rust.
- Use flags-2-env for command-line argument parsing.
- Maintain a versioned .cli-flags.toml.
- Use atto-cli-core.rs for shared CLI infrastructure.
- Support independent installation and versioning.
- Support delegation from the canonical atto launcher.
- Preserve argument ordering, boundaries and exit codes.
- Do not require Python for CLI execution.
- Preserve explicit error handling.
- Reject unsupported operations instead of silently succeeding.

### Installation and distribution

Qualified components should support:

- Atto managed component catalogs.
- Versioned HTTPS release archives.
- Homebrew, where an approved package exists.
- Local Rust source builds.

Installation instructions must distinguish available
release channels from planned distribution methods.

### Testing and conformance

Maintain appropriate:

- Rust unit tests.
- Integration tests.
- CLI argument parsing tests.
- Positive and negative acceptance tests.
- Property-based tests.
- Direct executable conformance tests.
- Launcher-mediated conformance tests.
- Cross-backend equivalence tests.
- Formal models and verification where applicable.

Tests must distinguish:

- PASSED
- FAILED
- UNSUPPORTED
- NOT_EXECUTED
- INCONCLUSIVE

A source-only check, skipped test or zero-step CI
workflow does not establish executable conformance.

### Repository metadata

| Property | Desired value |
| --- | --- |
| Repository | atto-lang/atto-venv.rs |
| Language | Rust |
| Category | virtual-environment |
| Homepage | https://atto-lang.github.io |
| Topics | atto-lang, rust, cli, developer-tools, virtual-environment |

### Related repositories

- [AttoLang](https://github.com/atto-lang)
- [atto-cli](https://github.com/atto-lang/atto-cli)
- [atto-cli-core.rs](https://github.com/atto-lang/atto-cli-core.rs)
- [atto-spec](https://github.com/atto-lang/atto-spec)
- [atto-cli-spec.md](https://github.com/atto-lang/atto-cli-spec.md)
- [atto-cli-conformance](https://github.com/atto-lang/atto-cli-conformance)
- [atto-platform-conformance](https://github.com/atto-lang/atto-platform-conformance)
- [atto-tooling-conformance](https://github.com/atto-lang/atto-tooling-conformance)
- [atto-formal-verification](https://github.com/atto-lang/atto-formal-verification)
- [flags-2-env](https://github.com/flags-2-env/flags-2-env)

### Implementation status

Consult the repository implementation, exact-commit
test evidence and qualified release catalog.

This documentation does not independently establish
feature availability or backend parity.

<!-- atto-cli-bootstrap:end -->
## CLI contract

Intended canonical command: `atto venv` (proposed); the existing compatibility entry is `atto env` / `atto-env`. Preserve the old executable and existing aliases until migration is qualified. Component-specific flags, manifest schemas and environment planning are owned here, not reinterpreted by the launcher. The preview commands above remain bounded by their documented admission checks; the descriptor alone does not establish managed release availability.

### Specification and qualification

Candidate v1 sources: [commands](https://github.com/atto-lang/atto-cli-spec.md/blob/35de2dfed406db2ad4b74a78ce99ae7b6ff81362/spec/commands-v1.md), [dispatch](https://github.com/atto-lang/atto-cli-spec.md/blob/35de2dfed406db2ad4b74a78ce99ae7b6ff81362/spec/dispatch-v1.md), [manifest/distribution](https://github.com/atto-lang/atto-cli-spec.md/blob/35de2dfed406db2ad4b74a78ce99ae7b6ff81362/spec/cli-manifest-v1.md), [Rust repository layout](https://github.com/atto-lang/atto-cli-spec.md/blob/35de2dfed406db2ad4b74a78ce99ae7b6ff81362/spec/repository-layout-v1.md), [conformance](https://github.com/atto-lang/atto-cli-spec.md/blob/35de2dfed406db2ad4b74a78ce99ae7b6ff81362/spec/conformance-v1.md). These are contract requirements, not release evidence. The component owns its parser; generic dispatch preserves native arguments and structured stdout. Managed installation requires a reviewed exact-version catalog, verified artifacts and qualified direct/launcher operation tests; layout/help alone is not qualification. Record unsupported and not-executed cases explicitly.
