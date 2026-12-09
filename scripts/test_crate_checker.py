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

import crate_checker


def write_workspace(
    root: Path,
    dependencies_block: str,
    dev_dependencies_block: str = "",
    build_dependencies_block: str = "",
) -> Path:
    root_manifest = root / "Cargo.toml"
    root_manifest.write_text(
        '[workspace]\nresolver = "3"\nmembers = ["member-a"]\n',
        encoding="utf-8",
    )
    member_dir = root / "member-a"
    (member_dir / "src").mkdir(parents=True)
    (member_dir / "src" / "lib.rs").write_text("", encoding="utf-8")

    manifest_parts = [
        '[package]\nname = "member-a"\nversion = "0.1.0"\nedition = "2024"\n',
        f"[dependencies]\n{dependencies_block}\n",
    ]
    if dev_dependencies_block:
        manifest_parts.append(f"[dev-dependencies]\n{dev_dependencies_block}\n")
    if build_dependencies_block:
        manifest_parts.append(f"[build-dependencies]\n{build_dependencies_block}\n")

    (member_dir / "Cargo.toml").write_text("\n".join(manifest_parts), encoding="utf-8")
    return root_manifest


class CrateCheckerTests(unittest.TestCase):
    def test_normalize_crate_name(self) -> None:
        self.assertEqual(crate_checker.normalize_crate_name(" Env_Logger "), "env-logger")
        self.assertEqual(crate_checker.normalize_crate_name("tokio-stream"), "tokio-stream")

    def test_find_banned_dependencies_checks_only_workspace_members(self) -> None:
        metadata = {
            "workspace_members": ["member-a 0.1.0"],
            "packages": [
                {
                    "id": "member-a 0.1.0",
                    "name": "member-a",
                    "dependencies": [
                        {"name": "tracing", "kind": None},
                        {"name": "log", "kind": None},
                        {"name": "chrono", "kind": "dev"},
                        {"name": "env-logger", "kind": "build"},
                    ],
                },
                {
                    "id": "external-dep 1.0.0",
                    "name": "external-dep",
                    "dependencies": [
                        {"name": "log", "kind": None},
                    ],
                },
            ],
        }

        violations = crate_checker.find_banned_dependencies(
            metadata,
            crate_checker.BANNED_CRATES,
        )

        self.assertEqual(
            violations,
            [
                crate_checker.Violation(
                    package_name="member-a",
                    crate_name="env-logger",
                    dependency_kind="build",
                    reason="use tracing-subscriber (ADR-0006)",
                ),
                crate_checker.Violation(
                    package_name="member-a",
                    crate_name="chrono",
                    dependency_kind="dev",
                    reason="use time (ADR-0006)",
                ),
                crate_checker.Violation(
                    package_name="member-a",
                    crate_name="log",
                    dependency_kind="normal",
                    reason="use tracing (ADR-0006)",
                ),
            ],
        )

    def test_load_cargo_metadata_with_real_workspace_passes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            manifest = write_workspace(
                Path(tmp),
                'tracing = "0.1"\ntime = "0.3"\n',
            )
            stdout = io.StringIO()
            stderr = io.StringIO()
            with redirect_stdout(stdout), redirect_stderr(stderr):
                exit_code = crate_checker.main(["--manifest-path", str(manifest)])

        self.assertEqual(exit_code, 0)
        self.assertIn("OK: no banned crates found", stdout.getvalue())
        self.assertEqual(stderr.getvalue(), "")

    def test_main_detects_banned_crates_in_real_workspace(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            manifest = write_workspace(
                Path(tmp),
                'alias_log = { package = "log", version = "0.4" }\n',
                dev_dependencies_block='chrono = "0.4"\n',
                build_dependencies_block='env_logger = "0.11"\n',
            )
            stdout = io.StringIO()
            stderr = io.StringIO()
            with redirect_stdout(stdout), redirect_stderr(stderr):
                exit_code = crate_checker.main(["--manifest-path", str(manifest)])

        self.assertEqual(exit_code, 1)
        self.assertEqual(stdout.getvalue(), "")
        output = stderr.getvalue()
        self.assertIn("member-a (normal): banned crate 'log'", output)
        self.assertIn("member-a (dev): banned crate 'chrono'", output)
        self.assertIn("member-a (build): banned crate 'env_logger'", output)

    def test_main_returns_2_when_cargo_metadata_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            missing_manifest = Path(tmp) / "Cargo.toml"
            stderr = io.StringIO()
            with redirect_stderr(stderr):
                exit_code = crate_checker.main(["--manifest-path", str(missing_manifest)])

        self.assertEqual(exit_code, 2)
        self.assertIn("cargo metadata failed", stderr.getvalue())

    def test_load_cargo_metadata_handles_os_error(self) -> None:
        with mock.patch("subprocess.run", side_effect=OSError("cargo not found")):
            with self.assertRaisesRegex(RuntimeError, "failed to run cargo metadata"):
                crate_checker.load_cargo_metadata()

    def test_load_cargo_metadata_handles_invalid_json(self) -> None:
        fake_result = subprocess.CompletedProcess(
            args=["cargo", "metadata"],
            returncode=0,
            stdout="{not-json",
            stderr="",
        )
        with mock.patch("subprocess.run", return_value=fake_result):
            with self.assertRaisesRegex(RuntimeError, "invalid cargo metadata JSON"):
                crate_checker.load_cargo_metadata()

    def test_load_cargo_metadata_handles_non_object_json(self) -> None:
        fake_result = subprocess.CompletedProcess(
            args=["cargo", "metadata"],
            returncode=0,
            stdout=json.dumps(["unexpected"]),
            stderr="",
        )
        with mock.patch("subprocess.run", return_value=fake_result):
            with self.assertRaisesRegex(RuntimeError, "expected top-level object"):
                crate_checker.load_cargo_metadata()

    def test_entrypoint_exits_with_main_return_code(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            manifest = write_workspace(Path(tmp), 'tracing = "0.1"\n')
            stdout = io.StringIO()
            with (
                mock.patch.object(
                    sys,
                    "argv",
                    ["crate_checker.py", "--manifest-path", str(manifest)],
                ),
                redirect_stdout(stdout),
                self.assertRaises(SystemExit) as exited,
            ):
                runpy.run_path(crate_checker.__file__, run_name="__main__")

        self.assertEqual(exited.exception.code, 0)


if __name__ == "__main__":
    unittest.main()
