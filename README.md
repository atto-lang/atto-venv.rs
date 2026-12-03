# atto-venv-cli

Canonical AttoLang virtual environments and reproducible development tooling. Rust implementation and tests; Atto-native components can follow. No Python dependency. Keep the executable `atto-env` for the existing `atto env` dispatcher ([atto-cli #48](https://github.com/atto-lang/atto-cli/pull/48)). `atto venv` and `atto develop` are planned aliases.

## Preview
```sh
cargo build --locked --offline
atto-env init verification
atto-env create
atto-env lock
atto-env verify-lock
atto-env exec -- /absolute/path/to/executable arg1
```

Commands: init [name], create [name], list, inspect [name], status [name], lock, verify-lock, exec -- ABSOLUTE_EXECUTABLE [args...]. Strict schema-1 metadata only; named manifest selects default environment. Missing manifest allows legacy default registry operations; invalid or linked manifest fails closed. Exec verifies metadata, clears initial child environment and uses an explicit executable; not a sandbox or resolved toolchain. Atomic no-replace publication on supported filesystems; not a guarantee against hostile concurrent writers or power loss.

## Roadmap
Full versioned TOML, exact pinned toolchains, content-addressed store, offline sync, named profiles, shell activation, optional Nix/Mise providers and real isolation. Memory ABI fingerprints and stack/continuation/custom 32-bit heap budgets belong in future profile locks; compiler-native analysis remains backend-owned. See [shared Ref32 proposal](https://github.com/atto-lang/atto-common-source/pull/26) and [conformance](https://github.com/atto-lang/atto-platform-conformance).

## Verification
`cargo test --locked --offline` and `cargo build --locked --offline`. Prior unrenamed tree 379f584eb44234a90fd42c5cfd0a1038c24c4603 passed 29/29 Linux Rust tests ([carrier run](https://github.com/gha-indie-worker-test/atto-ci/actions/runs/47195652639)). Historical, not evidence of this revised head. Follow [org governance](https://github.com/atto-lang/.github/blob/main/AGENTS.md). Private source exports require independent exact-scope authorization; zero-step runs are NOT_EXECUTED. All backend guest memory parity remains NOT_VERIFIED.
