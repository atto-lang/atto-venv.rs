# atto-venv-cli

Native Rust/AttoLang virtual environment and reproducible development environment tooling for AttoLang. No Python runtime, build, test, or CI dependency. The Rust bootstrap is dependency-free; future portable components may be implemented in AttoLang once their toolchain contract is qualified.

## Build and try the metadata preview

```sh
cargo test --locked --offline
cargo build --locked --offline
cargo install --path . --locked --offline
atto-env init
atto-env create
atto-env lock
atto-env verify-lock
atto-env exec -- /absolute/path/to/executable arg1 arg2
```

The Cargo package is named `atto-venv-cli`. The executable remains `atto-env` to interoperate with [atto-cli PR #48](https://github.com/atto-lang/atto-cli/pull/48). The main CLI aliases are being developed separately. The standalone `atto-env develop --command /absolute/path/to/executable args` is a noninteractive metadata preview, with the same verification and argument handling as `exec`.

Supported preview commands: init, create, list, inspect, status, lock, verify-lock, exec, develop --command. The manifest, lock format and .atto/envs layout remain unchanged. Execution requires an explicit absolute executable, verifies metadata, clears the initial ambient environment and preserves native argument values. It is not a sandbox, activated shell, authenticated toolchain resolver or materialized virtual environment. It is intended for a trusted project directory; concurrent untrusted filesystem mutation is not qualified.

## Verification

Recovered unchanged source tree (before Cargo identity migration): `379f584eb44234a90fd42c5cfd0a1038c24c4603`. [Prior Linux CI](https://github.com/gha-indie-worker-test/atto-ci/actions/runs/47195652639) executed tests and build against that tree. It does not qualify the new commit, Rust 1.78 or other platforms. New CI tests the renamed package on Linux/macOS/Windows with stable Rust and on Linux with Rust 1.78. No test is credited without executed steps.

## Design

See [environment architecture](docs/environment-design.md) for the Nix-inspired declarative resolver, venv-inspired activation and explicit trust model. Only the metadata preview is implemented today.

## Next

Durable transactions and recovery; authenticated pinned toolchain resolution; native executable discovery; environment activation/exec semantics; main CLI aliases; AttoLang interoperability and native backend conformance.

Follow [organization governance](https://github.com/atto-lang/.github/blob/main/AGENTS.md).
