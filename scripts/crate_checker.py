import argparse
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
import json
from pathlib import Path
import subprocess
import sys
from typing import Any


BANNED_CRATES: dict[str, str] = {
    "actix-web": "use axum (ADR-0006)",
    "async-std": "use tokio (ADR-0006)",
    "backoff": "unmaintained; implement reconnect backoff as a pure function (ADR-0006)",
    "chrono": "use time (ADR-0006)",
    "env_logger": "use tracing-subscriber (ADR-0006)",
    "fern": "use tracing-subscriber (ADR-0006)",
    "flexi_logger": "use tracing-subscriber (ADR-0006)",
    "jiff": "use time (ADR-0006)",
    "log": "use tracing (ADR-0006)",
    "native-tls": "plaintext only without TLS (ADR-0001, ADR-0006)",
    "openssl": "plaintext only without TLS (ADR-0001, ADR-0006)",
    "openssl-sys": "plaintext only without TLS (ADR-0001, ADR-0006)",
    "rocket": "use axum (ADR-0006)",
    "rustls": "plaintext only without TLS (ADR-0001, ADR-0006)",
    "simplelog": "use tracing-subscriber (ADR-0006)",
    "slog": "use tracing (ADR-0006)",
    "smol": "use tokio (ADR-0006)",
    "structopt": "use clap (ADR-0006)",
    "users": "unmaintained; use uzers (ADR-0006)",
    "warp": "use axum (ADR-0006)",
}


@dataclass(frozen=True)
class Violation:
    package_name: str
    crate_name: str
    dependency_kind: str
    reason: str


def normalize_crate_name(name: str) -> str:
    return name.strip().lower().replace("_", "-")


def load_cargo_metadata(manifest_path: Path | None = None) -> dict[str, Any]:
    command = ["cargo", "metadata", "--format-version", "1", "--no-deps"]
    if manifest_path is not None:
        command.extend(["--manifest-path", str(manifest_path)])

    try:
        completed = subprocess.run(
            command,
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError as error:
        raise RuntimeError(f"failed to run cargo metadata: {error}") from error

    if completed.returncode != 0:
        detail = completed.stderr.strip() or f"exit code {completed.returncode}"
        raise RuntimeError(f"cargo metadata failed: {detail}")

    try:
        parsed = json.loads(completed.stdout)
    except json.JSONDecodeError as error:
        raise RuntimeError(f"invalid cargo metadata JSON: {error}") from error

    if not isinstance(parsed, dict):
        raise RuntimeError("invalid cargo metadata JSON: expected top-level object")

    return parsed


def find_banned_dependencies(
    metadata: Mapping[str, Any],
    banned_crates: Mapping[str, str],
) -> list[Violation]:
    normalized_banned = {
        normalize_crate_name(crate): reason
        for crate, reason in banned_crates.items()
    }
    workspace_members = set(metadata.get("workspace_members", []))
    violations: list[Violation] = []

    for package in metadata.get("packages", []):
        if package.get("id") not in workspace_members:
            continue

        package_name = str(package.get("name", ""))
        for dependency in package.get("dependencies", []):
            crate_name = str(dependency.get("name", ""))
            normalized_name = normalize_crate_name(crate_name)
            reason = normalized_banned.get(normalized_name)
            if reason is None:
                continue

            dependency_kind = str(dependency.get("kind") or "normal")
            violations.append(
                Violation(
                    package_name=package_name,
                    crate_name=crate_name,
                    dependency_kind=dependency_kind,
                    reason=reason,
                )
            )

    violations.sort(
        key=lambda item: (
            item.package_name,
            item.dependency_kind,
            item.crate_name,
        )
    )
    return violations


def format_violations(violations: Sequence[Violation]) -> str:
    return "\n".join(
        f"{item.package_name} ({item.dependency_kind}): banned crate '{item.crate_name}' - {item.reason}"
        for item in violations
    )


def parse_args(argv: Sequence[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Check direct workspace dependencies against banned crates."
    )
    parser.add_argument(
        "--manifest-path",
        type=Path,
        default=None,
        help="Path to Cargo.toml",
    )
    return parser.parse_args(argv)


def main(argv: Sequence[str] | None = None) -> int:
    args = parse_args(argv)
    try:
        metadata = load_cargo_metadata(args.manifest_path)
    except RuntimeError as error:
        print(f"error: {error}", file=sys.stderr)
        return 2

    violations = find_banned_dependencies(metadata, BANNED_CRATES)
    if violations:
        print(format_violations(violations), file=sys.stderr)
        return 1

    print("OK: no banned crates found in workspace direct dependencies.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
