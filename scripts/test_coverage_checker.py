from contextlib import redirect_stderr, redirect_stdout
import io
import json
from pathlib import Path
import runpy
import subprocess
import sys
import unittest
from unittest import mock

import coverage_checker


def make_summary(
    lines: tuple[int, int],
    regions: tuple[int, int],
    functions: tuple[int, int],
) -> dict[str, dict[str, int | float]]:
    return {
        "lines": {"covered": lines[0], "count": lines[1]},
        "regions": {"covered": regions[0], "count": regions[1]},
        "functions": {"covered": functions[0], "count": functions[1]},
    }


def make_report(
    totals: dict[str, dict[str, int | float]],
    files: list[dict[str, object]] | None = None,
) -> dict[str, object]:
    entry: dict[str, object] = {"totals": totals}
    if files is not None:
        entry["files"] = files
    return {"data": [entry]}


class CoverageCheckerTests(unittest.TestCase):
    def test_metric_coverage_properties(self) -> None:
        full = coverage_checker.MetricCoverage(name="lines", covered=5, count=5)
        self.assertEqual(full.percent, 100.0)
        self.assertTrue(full.is_complete)

        partial = coverage_checker.MetricCoverage(name="lines", covered=2, count=3)
        self.assertAlmostEqual(partial.percent, 66.66666666666667)
        self.assertFalse(partial.is_complete)

        empty = coverage_checker.MetricCoverage(name="lines", covered=0, count=0)
        self.assertEqual(empty.percent, 0.0)
        self.assertFalse(empty.is_complete)

    def test_main_passes_when_coverage_is_100_percent(self) -> None:
        payload = make_report(
            totals=make_summary((10, 10), (20, 20), (3, 3)),
            files=[
                {
                    "filename": "crates/sa-agent/src/lib.rs",
                    "summary": make_summary((10, 10), (20, 20), (3, 3)),
                }
            ],
        )
        run_result = subprocess.CompletedProcess(
            args=["cargo", "llvm-cov"],
            returncode=0,
        )
        report_result = subprocess.CompletedProcess(
            args=["cargo", "llvm-cov", "report"],
            returncode=0,
            stdout=json.dumps(payload),
            stderr="",
        )
        stdout = io.StringIO()
        stderr = io.StringIO()
        with (
            mock.patch(
                "subprocess.run", side_effect=[run_result, report_result]
            ) as run_mock,
            redirect_stdout(stdout),
            redirect_stderr(stderr),
        ):
            exit_code = coverage_checker.main(
                ["--manifest-path", "custom/Cargo.toml"]
            )

        self.assertEqual(exit_code, 0)
        self.assertEqual(
            run_mock.call_args_list,
            [
                mock.call(
                    [
                        "cargo",
                        "llvm-cov",
                        "--workspace",
                        "--manifest-path",
                        "custom/Cargo.toml",
                    ],
                    check=False,
                ),
                mock.call(
                    [
                        "cargo",
                        "llvm-cov",
                        "report",
                        "--json",
                        "--summary-only",
                        "--manifest-path",
                        "custom/Cargo.toml",
                    ],
                    capture_output=True,
                    text=True,
                    check=False,
                ),
            ],
        )
        self.assertEqual(
            stdout.getvalue(),
            "Coverage: lines 100.00% (10/10), regions 100.00% (20/20), functions 100.00% (3/3)\n"
            "OK: workspace code coverage is 100%.\n",
        )
        self.assertEqual(stderr.getvalue(), "")

    def test_main_returns_1_and_reports_gaps_when_below_100_percent(self) -> None:
        payload = make_report(
            totals=make_summary((8, 10), (18, 20), (3, 3)),
            files=[
                {
                    "filename": "crates/z/src/lib.rs",
                    "summary": make_summary((3, 5), (8, 10), (1, 1)),
                },
                {
                    "filename": "crates/a/src/lib.rs",
                    "summary": make_summary((5, 5), (10, 10), (2, 2)),
                },
            ],
        )
        run_result = subprocess.CompletedProcess(
            args=["cargo", "llvm-cov"],
            returncode=0,
        )
        report_result = subprocess.CompletedProcess(
            args=["cargo", "llvm-cov", "report"],
            returncode=0,
            stdout=json.dumps(payload),
            stderr="",
        )
        stdout = io.StringIO()
        stderr = io.StringIO()
        with (
            mock.patch("subprocess.run", side_effect=[run_result, report_result]),
            redirect_stdout(stdout),
            redirect_stderr(stderr),
        ):
            exit_code = coverage_checker.main([])

        self.assertEqual(exit_code, 1)
        self.assertEqual(
            stdout.getvalue(),
            "Coverage: lines 80.00% (8/10), regions 90.00% (18/20), functions 100.00% (3/3)\n",
        )
        self.assertEqual(
            stderr.getvalue(),
            "error: workspace code coverage is below 100% (lines 80.00% (8/10), regions 90.00% (18/20))\n"
            "  crates/z/src/lib.rs: lines 60.00% (3/5), regions 80.00% (8/10)\n",
        )

    def test_main_returns_1_when_totals_have_zero_coverable_items(self) -> None:
        payload = make_report(totals=make_summary((0, 0), (0, 0), (0, 0)))
        run_result = subprocess.CompletedProcess(
            args=["cargo", "llvm-cov"],
            returncode=0,
        )
        report_result = subprocess.CompletedProcess(
            args=["cargo", "llvm-cov", "report"],
            returncode=0,
            stdout=json.dumps(payload),
            stderr="",
        )
        stdout = io.StringIO()
        stderr = io.StringIO()
        with (
            mock.patch("subprocess.run", side_effect=[run_result, report_result]),
            redirect_stdout(stdout),
            redirect_stderr(stderr),
        ):
            exit_code = coverage_checker.main([])

        self.assertEqual(exit_code, 1)
        self.assertIn("lines 0.00% (0/0)", stdout.getvalue())
        self.assertIn("workspace code coverage is below 100%", stderr.getvalue())

    def test_load_llvm_cov_report_handles_os_error(self) -> None:
        with mock.patch("subprocess.run", side_effect=OSError("cargo not found")):
            with self.assertRaisesRegex(RuntimeError, "failed to run cargo llvm-cov"):
                coverage_checker.load_llvm_cov_report()

        ok_run = subprocess.CompletedProcess(
            args=["cargo", "llvm-cov"],
            returncode=0,
        )
        with mock.patch(
            "subprocess.run",
            side_effect=[ok_run, OSError("report failed")],
        ):
            with self.assertRaisesRegex(
                RuntimeError, "failed to run cargo llvm-cov report"
            ):
                coverage_checker.load_llvm_cov_report()

    def test_load_llvm_cov_report_handles_nonzero_exit(self) -> None:
        failed_run = subprocess.CompletedProcess(
            args=["cargo", "llvm-cov"],
            returncode=101,
        )
        with mock.patch("subprocess.run", return_value=failed_run):
            with self.assertRaisesRegex(
                RuntimeError, "cargo llvm-cov failed with exit code 101"
            ):
                coverage_checker.load_llvm_cov_report()

        ok_run = subprocess.CompletedProcess(
            args=["cargo", "llvm-cov"],
            returncode=0,
        )
        failed_report = subprocess.CompletedProcess(
            args=["cargo", "llvm-cov", "report"],
            returncode=101,
            stdout="",
            stderr="report error\n",
        )
        with mock.patch("subprocess.run", side_effect=[ok_run, failed_report]):
            with self.assertRaisesRegex(
                RuntimeError, "cargo llvm-cov report failed: report error"
            ):
                coverage_checker.load_llvm_cov_report()

    def test_load_llvm_cov_report_handles_invalid_json_and_non_object(self) -> None:
        ok_run = subprocess.CompletedProcess(
            args=["cargo", "llvm-cov"],
            returncode=0,
        )
        invalid_json = subprocess.CompletedProcess(
            args=["cargo", "llvm-cov", "report"],
            returncode=0,
            stdout="{bad",
            stderr="",
        )
        with mock.patch("subprocess.run", side_effect=[ok_run, invalid_json]):
            with self.assertRaisesRegex(RuntimeError, "invalid cargo llvm-cov JSON"):
                coverage_checker.load_llvm_cov_report()

        non_object = subprocess.CompletedProcess(
            args=["cargo", "llvm-cov", "report"],
            returncode=0,
            stdout=json.dumps([]),
            stderr="",
        )
        with mock.patch("subprocess.run", side_effect=[ok_run, non_object]):
            with self.assertRaisesRegex(RuntimeError, "expected top-level object"):
                coverage_checker.load_llvm_cov_report()

    def test_extract_coverage_report_validates_structure(self) -> None:
        invalid_reports: list[tuple[dict[str, object], str]] = [
            ({}, "missing coverage data"),
            ({"data": [{}]}, "missing totals"),
            ({"data": [{"totals": {}}]}, "missing 'lines' summary"),
            (
                {
                    "data": [
                        {
                            "totals": {
                                "lines": {"covered": True, "count": 1},
                                "regions": {"covered": 1, "count": 1},
                                "functions": {"covered": 1, "count": 1},
                            }
                        }
                    ]
                },
                "invalid counts for 'lines'",
            ),
            (
                {
                    "data": [
                        {
                            "totals": {
                                "lines": {"covered": 2, "count": 1},
                                "regions": {"covered": 1, "count": 1},
                                "functions": {"covered": 1, "count": 1},
                            }
                        }
                    ]
                },
                "covered exceeds count for 'lines'",
            ),
            (
                {
                    "data": [
                        {
                            "totals": make_summary((1, 1), (1, 1), (1, 1)),
                            "files": "bad",
                        }
                    ]
                },
                "invalid files list",
            ),
            (
                {
                    "data": [
                        {
                            "totals": make_summary((1, 1), (1, 1), (1, 1)),
                            "files": ["bad"],
                        }
                    ]
                },
                "invalid file entry",
            ),
            (
                {
                    "data": [
                        {
                            "totals": make_summary((1, 1), (1, 1), (1, 1)),
                            "files": [{"filename": "", "summary": {}}],
                        }
                    ]
                },
                "invalid file summary",
            ),
        ]
        for payload, pattern in invalid_reports:
            with self.subTest(pattern=pattern):
                with self.assertRaisesRegex(RuntimeError, pattern):
                    coverage_checker.extract_coverage_report(payload)

    def test_main_returns_2_on_runtime_error(self) -> None:
        stderr = io.StringIO()
        with (
            mock.patch(
                "coverage_checker.load_llvm_cov_report",
                side_effect=RuntimeError("boom"),
            ),
            redirect_stderr(stderr),
        ):
            exit_code = coverage_checker.main([])

        self.assertEqual(exit_code, 2)
        self.assertEqual(stderr.getvalue(), "error: boom\n")

    def test_entrypoint_exits_with_main_return_code(self) -> None:
        payload = make_report(totals=make_summary((4, 4), (8, 8), (2, 2)))
        run_result = subprocess.CompletedProcess(
            args=["cargo", "llvm-cov"],
            returncode=0,
        )
        report_result = subprocess.CompletedProcess(
            args=["cargo", "llvm-cov", "report"],
            returncode=0,
            stdout=json.dumps(payload),
            stderr="",
        )
        stdout = io.StringIO()
        with (
            mock.patch("subprocess.run", side_effect=[run_result, report_result]),
            mock.patch.object(sys, "argv", ["coverage_checker.py"]),
            redirect_stdout(stdout),
            self.assertRaises(SystemExit) as exited,
        ):
            runpy.run_path(coverage_checker.__file__, run_name="__main__")

        self.assertEqual(exited.exception.code, 0)


if __name__ == "__main__":
    unittest.main()
