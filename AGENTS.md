## Coding principles

### Follow the rules in `docs/my/`

- Before writing or modifying code, read all Markdown files under `docs/my/` and follow every rule that applies to the change.

### Prefer mature third-party libraries

- Before writing non-trivial functionality (parsing, CLI handling, HTTP, retries, date/time, serialization, concurrency, etc.), check whether a mature, well-maintained library already solves it, and use it instead of hand-rolling.
- "Mature" means: widely adopted, actively maintained, stable API, permissive license.
- Only write custom code when no suitable library exists or the dependency cost clearly outweighs the benefit; state the reason in the PR/commit message.

### Human readability first

- Optimize for code that a human can read and maintain; prefer clarity over cleverness, brevity, or micro-optimization.
- Use descriptive names, small focused functions, and straightforward control flow; avoid deep nesting and dense one-liners.
- Use the most concise idiomatic implementation for each Rust function body that preserves correctness and readability. Avoid redundant bindings, branches, and explicit returns.
- Only trade readability for performance when there is a measured need, and record the trade-off in the PR/commit message.

### No code comments

- Do not write comments in code. Express intent through clear names, types, and structure instead.
- If code seems to need a comment to be understood, refactor it (rename, extract a function, simplify logic) rather than explaining it.
- Put rationale, trade-offs, and context in PR/commit messages, ADRs (`docs/adr/`), or issue files, not in the source.

### Bound every await in connection handling

- Every `.await` in code that handles a connection (the gRPC Session on Agent and Controller, REST handlers, CLI HTTP calls) must be bounded by a timeout: wrap it in `tokio::time::timeout`, or use the library's own timeout setting, so a stalled peer can never hang the task.
- An elapsed timeout is an error: return it as a typed error and handle it like any other failure.

### Use `tracing` for all logging

- Use the `tracing` crate for all logging; bypassing `tracing` is prohibited.
- Do not use the `log` crate, `println!`/`eprintln!`, `print!`/`eprint!`, `dbg!`, direct `stdout`/`stderr` writes, custom logging helpers, or any other logging library for log output.

### Run tests directly on the host OS

- Run all tests, including coverage runs, directly on the local host operating system. Virtual machines and containers are prohibited for test execution.

### Run all check scripts in `scripts/`

- After implementing code changes, run every check script in `scripts/` (excluding `test_*.py` test files) and resolve any reported violations until all check scripts exit `0` before marking the work complete.

## Agent skills

### Issue tracker

Issues and specs live in GitHub Issues for `linuxperf/sys-analyzer`. Before reading or writing tickets, see `docs/agents/issue-tracker.md`.

### Triage labels

Triage uses the five default Matt Pocock skill labels. When assigning a triage role, see `docs/agents/triage-labels.md`.

### Domain docs

This repo uses a single-context layout. Before exploring the codebase, see `docs/agents/domain.md`.
