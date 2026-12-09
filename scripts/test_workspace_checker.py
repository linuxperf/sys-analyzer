from contextlib import redirect_stderr, redirect_stdout
import io
import json
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

import workspace_checker


def write_workspace(
    root: Path,
    workspace_dependencies: str,
    members: dict[str, str],
) -> Path:
    member_list = ", ".join(f'"{name}"' for name in members)
    root_lines = [
        "[workspace]",
        'resolver = "3"',
        f"members = [{member_list}]",
        "",
    ]
    if workspace_dependencies:
        root_lines.extend(["[workspace.dependencies]", workspace_dependencies, ""])

    root_manifest = root / "Cargo.toml"
    root_manifest.write_text("\n".join(root_lines), encoding="utf-8")

    for name, body in members.items():
        member_dir = root / name
        (member_dir / "src").mkdir(parents=True)
        (member_dir / "src" / "lib.rs").write_text("", encoding="utf-8")
        manifest_text = (
            f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2024"\n\n{body}\n'
        )
        (member_dir / "Cargo.toml").write_text(manifest_text, encoding="utf-8")

    return root_manifest


class WorkspaceCheckerTests(unittest.TestCase):
    def test_main_passes_when_all_member_dependencies_use_workspace(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            manifest = write_workspace(
                Path(tmp),
                workspace_dependencies="\n".join(
                    [
                        'serde = { version = "1.0", features = ["derive"] }',
                        'tempfile = "3.0"',
                        'prost-build = "0.13"',
                        'libc = "0.2"',
                        'unused-crate = "1.0"',
                        'member-b = { path = "member-b" }',
                    ]
                ),
                members={
                    "member-a": "\n".join(
                        [
                            "[dependencies]",
                            "serde = { workspace = true, optional = true }",
                            "member-b.workspace = true",
                            "",
                            "[dev-dependencies]",
                            "tempfile = { workspace = true }",
                            "",
                            "[build-dependencies]",
                            "prost-build = { workspace = true }",
                            "",
                            '[target."cfg(unix)".dependencies]',
                            "libc = { workspace = true }",
                        ]
                    ),
                    "member-b": "[dependencies]\nserde.workspace = true\n",
                },
            )
            stdout = io.StringIO()
            stderr = io.StringIO()
            with redirect_stdout(stdout), redirect_stderr(stderr):
                exit_code = workspace_checker.main(["--manifest-path", str(manifest)])

        self.assertEqual(exit_code, 0)
        self.assertIn(
            "OK: all workspace member dependencies are managed via [workspace.dependencies].",
            stdout.getvalue(),
        )
        self.assertEqual(stderr.getvalue(), "")

    def test_main_detects_unmanaged_dependencies_across_sections(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            manifest = write_workspace(
                Path(tmp),
                workspace_dependencies='tracing = "0.1"\n',
                members={
                    "member-a": "\n".join(
                        [
                            "[dependencies]",
                            "tracing = { workspace = true }",
                            'serde = "1.0"',
                            'tokio = { version = "1.0" }',
                            'member-b = { path = "../member-b" }',
                            'alias_anyhow = { package = "anyhow", version = "1.0" }',
                            'git_dep = { git = "https://example.com/repo.git" }',
                            "",
                            "[dev-dependencies]",
                            'tempfile = "3.0"',
                            "",
                            "[build-dependencies]",
                            'cc = "1.0"',
                            "",
                            '[target."cfg(unix)".dependencies]',
                            'libc = "0.2"',
                        ]
                    ),
                    "member-b": "",
                },
            )
            stdout = io.StringIO()
            stderr = io.StringIO()
            with redirect_stdout(stdout), redirect_stderr(stderr):
                exit_code = workspace_checker.main(["--manifest-path", str(manifest)])

        self.assertEqual(exit_code, 1)
        self.assertEqual(stdout.getvalue(), "")
        output = stderr.getvalue()
        self.assertIn("member-a (normal): unmanaged crate 'serde'", output)
        self.assertIn("member-a (normal): unmanaged crate 'tokio'", output)
        self.assertIn("member-a (normal): unmanaged crate 'member-b'", output)
        self.assertIn("member-a (normal): unmanaged crate 'alias_anyhow'", output)
        self.assertIn("member-a (normal): unmanaged crate 'git_dep'", output)
        self.assertIn("member-a (dev): unmanaged crate 'tempfile'", output)
        self.assertIn("member-a (build): unmanaged crate 'cc'", output)
        self.assertIn("member-a (normal (cfg(unix))): unmanaged crate 'libc'", output)

    def test_find_unmanaged_dependencies_checks_only_workspace_members_and_missing_root_entries(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Cargo.toml").write_text(
                '[workspace]\nmembers = ["member-a"]\n',
                encoding="utf-8",
            )
            member_manifest = root / "member-a" / "Cargo.toml"
            member_manifest.parent.mkdir(parents=True)
            member_manifest.write_text(
                '[package]\nname = "member-a"\nversion = "0.1.0"\n\n'
                "[dependencies]\nmissing-from-root = { workspace = true }\n",
                encoding="utf-8",
            )
            external_manifest = root / "external" / "Cargo.toml"
            external_manifest.parent.mkdir(parents=True)
            external_manifest.write_text(
                '[package]\nname = "external"\nversion = "1.0.0"\n\n'
                '[dependencies]\nserde = "1.0"\n',
                encoding="utf-8",
            )
            metadata = {
                "workspace_root": str(root),
                "workspace_members": ["member-a 0.1.0"],
                "packages": [
                    {
                        "id": "member-a 0.1.0",
                        "name": "member-a",
                        "manifest_path": str(member_manifest),
                    },
                    {
                        "id": "external 1.0.0",
                        "name": "external",
                        "manifest_path": str(external_manifest),
                    },
                ],
            }

            violations = workspace_checker.find_unmanaged_dependencies(metadata)

        self.assertEqual(
            violations,
            [
                workspace_checker.Violation(
                    package_name="member-a",
                    crate_name="missing-from-root",
                    dependency_kind="normal",
                    reason="not declared in [workspace.dependencies]",
                )
            ],
        )

    def test_extract_workspace_dependencies_handles_missing_tables(self) -> None:
        self.assertEqual(workspace_checker.extract_workspace_dependencies({}), {})
        self.assertEqual(
            workspace_checker.extract_workspace_dependencies({"workspace": {}}),
            {},
        )

    def test_iter_member_dependency_tables_ignores_non_mapping_targets(self) -> None:
        tables = list(
            workspace_checker.iter_member_dependency_tables(
                {"target": {"cfg(unix)": "invalid"}}
            )
        )
        self.assertEqual(tables, [])

    def test_find_unmanaged_dependencies_validates_metadata_paths(self) -> None:
        with self.assertRaisesRegex(RuntimeError, "missing workspace_root"):
            workspace_checker.find_unmanaged_dependencies({})

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Cargo.toml").write_text("[workspace]\n", encoding="utf-8")
            metadata = {
                "workspace_root": str(root),
                "workspace_members": ["member-a 0.1.0"],
                "packages": [{"id": "member-a 0.1.0", "name": "member-a"}],
            }
            with self.assertRaisesRegex(RuntimeError, "missing manifest_path"):
                workspace_checker.find_unmanaged_dependencies(metadata)

    def test_load_toml_file_handles_read_and_parse_errors(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            missing = Path(tmp) / "missing.toml"
            with self.assertRaisesRegex(RuntimeError, "failed to read manifest"):
                workspace_checker.load_toml_file(missing)

            invalid = Path(tmp) / "Cargo.toml"
            invalid.write_text("[workspace\n", encoding="utf-8")
            with self.assertRaisesRegex(RuntimeError, "invalid TOML"):
                workspace_checker.load_toml_file(invalid)

    def test_load_cargo_metadata_handles_os_error(self) -> None:
        with mock.patch("subprocess.run", side_effect=OSError("cargo not found")):
            with self.assertRaisesRegex(RuntimeError, "failed to run cargo metadata"):
                workspace_checker.load_cargo_metadata()

    def test_load_cargo_metadata_handles_invalid_json(self) -> None:
        fake_result = subprocess.CompletedProcess(
            args=["cargo", "metadata"],
            returncode=0,
            stdout="{not-json",
            stderr="",
        )
        with mock.patch("subprocess.run", return_value=fake_result):
            with self.assertRaisesRegex(RuntimeError, "invalid cargo metadata JSON"):
                workspace_checker.load_cargo_metadata()

    def test_load_cargo_metadata_handles_non_object_json(self) -> None:
        fake_result = subprocess.CompletedProcess(
            args=["cargo", "metadata"],
            returncode=0,
            stdout=json.dumps(["unexpected"]),
            stderr="",
        )
        with mock.patch("subprocess.run", return_value=fake_result):
            with self.assertRaisesRegex(RuntimeError, "expected top-level object"):
                workspace_checker.load_cargo_metadata()

    def test_main_returns_2_when_cargo_metadata_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            missing_manifest = Path(tmp) / "Cargo.toml"
            stderr = io.StringIO()
            with redirect_stderr(stderr):
                exit_code = workspace_checker.main(
                    ["--manifest-path", str(missing_manifest)]
                )

        self.assertEqual(exit_code, 2)
        self.assertIn("cargo metadata failed", stderr.getvalue())

    def test_entrypoint_exits_with_main_return_code(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            manifest = write_workspace(
                Path(tmp),
                workspace_dependencies='tracing = "0.1"\n',
                members={"member-a": "[dependencies]\ntracing.workspace = true\n"},
            )
            stdout = io.StringIO()
            with (
                mock.patch.object(
                    sys,
                    "argv",
                    ["workspace_checker.py", "--manifest-path", str(manifest)],
                ),
                redirect_stdout(stdout),
                self.assertRaises(SystemExit) as exited,
            ):
                runpy.run_path(workspace_checker.__file__, run_name="__main__")

        self.assertEqual(exited.exception.code, 0)


if __name__ == "__main__":
    unittest.main()
