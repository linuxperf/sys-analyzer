import argparse
from collections.abc import Iterator, Mapping, Sequence
from dataclasses import dataclass
import json
from pathlib import Path
import subprocess
import sys
import tomllib
from typing import Any


DEPENDENCY_SECTIONS: tuple[tuple[str, str], ...] = (
    ("dependencies", "normal"),
    ("dev-dependencies", "dev"),
    ("build-dependencies", "build"),
)


@dataclass(frozen=True)
class Violation:
    package_name: str
    crate_name: str
    dependency_kind: str
    reason: str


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


def load_toml_file(path: Path) -> dict[str, Any]:
    try:
        raw = path.read_text(encoding="utf-8")
    except OSError as error:
        raise RuntimeError(f"failed to read manifest {path}: {error}") from error

    try:
        parsed = tomllib.loads(raw)
    except tomllib.TOMLDecodeError as error:
        raise RuntimeError(f"invalid TOML in {path}: {error}") from error

    return parsed


def extract_workspace_dependencies(root_manifest: Mapping[str, Any]) -> dict[str, Any]:
    workspace = root_manifest.get("workspace")
    if not isinstance(workspace, Mapping):
        return {}

    dependencies = workspace.get("dependencies")
    if not isinstance(dependencies, Mapping):
        return {}

    return dict(dependencies)


def iter_member_dependency_tables(
    member_manifest: Mapping[str, Any],
) -> Iterator[tuple[str, Mapping[str, Any]]]:
    for section_name, dependency_kind in DEPENDENCY_SECTIONS:
        table = member_manifest.get(section_name)
        if isinstance(table, Mapping):
            yield dependency_kind, table

    targets = member_manifest.get("target")
    if not isinstance(targets, Mapping):
        return

    for target_name, target_table in targets.items():
        if not isinstance(target_table, Mapping):
            continue
        for section_name, dependency_kind in DEPENDENCY_SECTIONS:
            table = target_table.get(section_name)
            if isinstance(table, Mapping):
                yield f"{dependency_kind} ({target_name})", table


def check_member_dependencies(
    package_name: str,
    member_manifest: Mapping[str, Any],
    workspace_dependencies: Mapping[str, Any],
) -> list[Violation]:
    violations: list[Violation] = []
    for dependency_kind, table in iter_member_dependency_tables(member_manifest):
        for crate_name, spec in table.items():
            if not (isinstance(spec, Mapping) and spec.get("workspace") is True):
                violations.append(
                    Violation(
                        package_name=package_name,
                        crate_name=str(crate_name),
                        dependency_kind=dependency_kind,
                        reason="must inherit from [workspace.dependencies] via workspace = true",
                    )
                )
            elif crate_name not in workspace_dependencies:
                violations.append(
                    Violation(
                        package_name=package_name,
                        crate_name=str(crate_name),
                        dependency_kind=dependency_kind,
                        reason="not declared in [workspace.dependencies]",
                    )
                )
    return violations


def find_unmanaged_dependencies(metadata: Mapping[str, Any]) -> list[Violation]:
    workspace_root = metadata.get("workspace_root")
    if not isinstance(workspace_root, str) or not workspace_root:
        raise RuntimeError("invalid cargo metadata JSON: missing workspace_root")

    root_manifest = load_toml_file(Path(workspace_root) / "Cargo.toml")
    workspace_dependencies = extract_workspace_dependencies(root_manifest)
    workspace_members = set(metadata.get("workspace_members", []))
    violations: list[Violation] = []

    for package in metadata.get("packages", []):
        if package.get("id") not in workspace_members:
            continue

        package_name = str(package.get("name", ""))
        manifest_path = package.get("manifest_path")
        if not isinstance(manifest_path, str) or not manifest_path:
            raise RuntimeError(
                f"invalid cargo metadata JSON: missing manifest_path for '{package_name}'"
            )

        member_manifest = load_toml_file(Path(manifest_path))
        violations.extend(
            check_member_dependencies(
                package_name,
                member_manifest,
                workspace_dependencies,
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
        f"{item.package_name} ({item.dependency_kind}): unmanaged crate '{item.crate_name}' - {item.reason}"
        for item in violations
    )


def parse_args(argv: Sequence[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Check that all workspace member dependencies are managed in [workspace.dependencies]."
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
        violations = find_unmanaged_dependencies(metadata)
    except RuntimeError as error:
        print(f"error: {error}", file=sys.stderr)
        return 2

    if violations:
        print(format_violations(violations), file=sys.stderr)
        return 1

    print(
        "OK: all workspace member dependencies are managed via [workspace.dependencies]."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
