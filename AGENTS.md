## Coding principles

### Prefer mature third-party libraries

- Before writing non-trivial functionality (parsing, CLI handling, HTTP, retries, date/time, serialization, concurrency, etc.), check whether a mature, well-maintained library already solves it, and use it instead of hand-rolling.
- "Mature" means: widely adopted, actively maintained, stable API, permissive license.
- Only write custom code when no suitable library exists or the dependency cost clearly outweighs the benefit; state the reason in the PR/commit message.

### Human readability first

- Optimize for code that a human can read and maintain; prefer clarity over cleverness, brevity, or micro-optimization.
- Use descriptive names, small focused functions, and straightforward control flow; avoid deep nesting and dense one-liners.
- Only trade readability for performance when there is a measured need, and record the trade-off in the PR/commit message.

### No code comments

- Do not write comments in code. Express intent through clear names, types, and structure instead.
- If code seems to need a comment to be understood, refactor it (rename, extract a function, simplify logic) rather than explaining it.
- Put rationale, trade-offs, and context in PR/commit messages, ADRs (`docs/adr/`), or issue files, not in the source.

### Never panic; handle every error

- The program must never panic. Return every failure as a `Result` with a typed error and propagate it with `?`.
- Handle every error deliberately: propagate it, recover with an explicit fallback, or report it (an API error response, a per-field error, a stderr message with a non-zero exit code). Silently discarding an error (`let _ = ...`, `.ok()` that drops it) is not handling it.
- Use fallible forms in place of panicking ones: `?` or `ok_or_else` instead of `unwrap`/`expect`; `get` instead of indexing and slicing; `checked_*` or `saturating_*` for arithmetic that can overflow or divide by zero. Keep `panic!`, `unreachable!`, `todo!`, `unimplemented!`, `assert!`, and `debug_assert!` out of non-test code.
- Test code (`#[cfg(test)]` modules and `tests/`) is exempt: a panic is how a test fails.

### Bound every await in connection handling

- Every `.await` in code that handles a connection (the gRPC Session on Agent and Controller, REST handlers, CLI HTTP calls) must be bounded by a timeout: wrap it in `tokio::time::timeout`, or use the library's own timeout setting, so a stalled peer can never hang the task.
- An elapsed timeout is an error: return it as a typed error and handle it like any other failure.

### Run tests directly on the host OS

- Run all tests, including coverage runs, directly on the local host operating system. Virtual machines and containers are prohibited for test execution.

### Require 100% code coverage

- After implementing code changes, run the test suite with coverage enabled and add tests for uncovered code. Repeat until the tests pass and the coverage report shows 100% project-wide code coverage before marking the work complete.

## Agent skills

### Issue tracker

Issues and specs live in GitHub Issues for `linuxperf/sys-analyzer`. Before reading or writing tickets, see `docs/agents/issue-tracker.md`.

### Triage labels

Triage uses the five default Matt Pocock skill labels. When assigning a triage role, see `docs/agents/triage-labels.md`.

### Domain docs

This repo uses a single-context layout. Before exploring the codebase, see `docs/agents/domain.md`.
