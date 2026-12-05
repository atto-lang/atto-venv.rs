# Native development environments: design contract (proposal)

Rust/Atto only; no Python, Nix daemon, Python interpreter, or external package manager required. Nix and Python venv are behavioral references, not dependencies.

## CLI layers

- `atto env` and `atto venv`: same lifecycle commands (init, create, list, inspect/status, lock, verify-lock, exec).
- `atto develop --command ABSOLUTE_EXECUTABLE [args...]`: implemented standalone metadata preview, delegates to the same admission and launch path as exec.
- Future `atto develop [profile]`: interactive child shell, no parent process mutation.
- Future `atto develop --command atto test`: resolve only through a qualified environment, not ambient PATH.
- Future `atto venv activate/deactivate`: explicit shell integration, reversible environment delta, nested activation stack, shell-specific tests; direct command execution does not require activation.
- `atto venv sync --locked --offline`: standalone preflight already verifies the lock, registry marker and pinned cached bytes. Future materialization must verify the entire dependency closure; never download or silently rewrite locks.
- Future `atto venv doctor`: distinguish missing, stale, unmaterialized, verified, and active; no side effects.

## Declarative project configuration

Keep existing schema-1/2/3 formats unchanged. Schema 2 already binds backend and memory budgets; schema 3 additionally binds seven toolchain identity fields. Design future separately versioned schemas for package constraints, multiple profiles, declared environment values, explicit host variable allowlists and reproducibility policy. Do not accept unsupported keys in existing schemas. Resolve declared constraints to an exact lock containing content digests, provenance and dependency closure. Distinguish manifest intent, lock resolution, verified cached contents and local materialized generation.

## Storage and transactions

Project-local .atto/envs/<name> is disposable; commit manifest and lock, not generated state. The existing project-local SHA256 artifact store is a data-only preview. A future immutable shared content-addressed cache must distinguish platform, target, ABI and toolchain identity. Publish complete immutable generations before selecting them; a crash cannot make a partial generation current. Cache pruning must preserve active leases and references. No implicit deletion of unknown files. Recovery must be explicit and idempotent. Never treat atomic rename alone as proof of crash durability.

## Trust and environment policy

Do not execute project hooks, evaluate project code, download tools, or mutate shell state merely on directory entry. Future opt-in activation approval must bind project identity and relevant configuration digests; changed content invalidates authorization. Never persist secrets in manifests or locks. Use explicit executable/argument APIs rather than shell concatenation. Clean environment default for direct execution; allowlisted variables only under a future qualified policy. A development environment is not a sandbox: file/network/process access is a separate contract.

## Verification plan

1. Model lifecycle transitions: absent, staged, committed, incomplete, stale; launch requires a matching lock plus verified materialization for resolved environments.
2. Prove no partial generation becomes current, rejected operation preserves current identity, and same inputs select same generation; use exhaustive small state model plus implementation tests.
3. Test concurrent create/sync, interrupted publication, rollback, stale lock, cache corruption, offline misses, native arguments, exit status, shell activation/deactivation across supported shells.
4. Test Linux/macOS/Windows and Rust minimum version; compiler parity requires actual guest compile/run receipts for each backend. No-step/queued CI is NOT_EXECUTED.

References: https://nix.dev/manual/nix/2.26/command-ref/new-cli/nix3-develop ; https://docs.python.org/3/library/venv.html ; https://direnv.net/ ; https://mise.jdx.dev/direnv.html . No runtime dependence on these tools.
