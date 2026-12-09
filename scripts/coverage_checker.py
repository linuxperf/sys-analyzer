import argparse
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
import json
from pathlib import Path
import subprocess
import sys
from typing import Any


METRIC_NAMES: tuple[str, ...] = ("lines", "regions", "functions")


@dataclass(frozen=True)
class MetricCoverage:
    name: str
    covered: int
    count: int

    @property
    def percent(self) -> float:
        return (self.covered / self.count) * 100.0 if self.count else 0.0

    @property
    def is_complete(self) -> bool:
        return self.count > 0 and self.covered == self.count


@dataclass(frozen=True)
class FileCoverageGap:
    filename: str
    metrics: tuple[MetricCoverage, ...]


@dataclass(frozen=True)
class CoverageReport:
    totals: tuple[MetricCoverage, ...]
    file_gaps: tuple[FileCoverageGap, ...]

    @property
    def is_complete(self) -> bool:
        return all(metric.is_complete for metric in self.totals)


def is_non_negative_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool) and value >= 0


def run_cargo_llvm_cov(
    subcommand: Sequence[str],
    manifest_path: Path | None = None,
    *,
    capture_output: bool = False,
) -> subprocess.CompletedProcess[str]:
    command = ["cargo", "llvm-cov", *subcommand]
    if manifest_path is not None:
        command.extend(["--manifest-path", str(manifest_path)])

    label = "cargo llvm-cov report" if subcommand[0] == "report" else "cargo llvm-cov"
    try:
        completed = (
            subprocess.run(command, capture_output=True, text=True, check=False)
            if capture_output
            else subprocess.run(command, check=False)
        )
    except OSError as error:
        raise RuntimeError(f"failed to run {label}: {error}") from error

    if completed.returncode != 0:
        if capture_output:
            detail = completed.stderr.strip() or f"exit code {completed.returncode}"
            raise RuntimeError(f"{label} failed: {detail}")
        raise RuntimeError(f"{label} failed with exit code {completed.returncode}")

    return completed


def load_llvm_cov_report(manifest_path: Path | None = None) -> dict[str, Any]:
    run_cargo_llvm_cov(["--workspace"], manifest_path)
    completed = run_cargo_llvm_cov(
        ["report", "--json", "--summary-only"],
        manifest_path,
        capture_output=True,
    )

    try:
        parsed = json.loads(completed.stdout)
    except json.JSONDecodeError as error:
        raise RuntimeError(f"invalid cargo llvm-cov JSON: {error}") from error

    if not isinstance(parsed, dict):
        raise RuntimeError("invalid cargo llvm-cov JSON: expected top-level object")

    return parsed


def parse_metric(name: str, raw_summary: Mapping[str, Any]) -> MetricCoverage:
    metric_data = raw_summary.get(name)
    if not isinstance(metric_data, Mapping):
        raise RuntimeError(f"invalid cargo llvm-cov JSON: missing '{name}' summary")

    count = metric_data.get("count")
    covered = metric_data.get("covered")
    if not is_non_negative_int(count) or not is_non_negative_int(covered):
        raise RuntimeError(f"invalid cargo llvm-cov JSON: invalid counts for '{name}'")

    if covered > count:
        raise RuntimeError(
            f"invalid cargo llvm-cov JSON: covered exceeds count for '{name}'"
        )

    return MetricCoverage(name=name, covered=covered, count=count)


def extract_coverage_report(report: Mapping[str, Any]) -> CoverageReport:
    data = report.get("data")
    if not isinstance(data, list) or not data or not isinstance(data[0], Mapping):
        raise RuntimeError("invalid cargo llvm-cov JSON: missing coverage data")

    entry = data[0]
    raw_totals = entry.get("totals")
    if not isinstance(raw_totals, Mapping):
        raise RuntimeError("invalid cargo llvm-cov JSON: missing totals")

    totals = tuple(parse_metric(name, raw_totals) for name in METRIC_NAMES)

    raw_files = entry.get("files", [])
    if not isinstance(raw_files, list):
        raise RuntimeError("invalid cargo llvm-cov JSON: invalid files list")

    file_gaps: list[FileCoverageGap] = []
    for raw_file in raw_files:
        if not isinstance(raw_file, Mapping):
            raise RuntimeError("invalid cargo llvm-cov JSON: invalid file entry")

        filename = raw_file.get("filename")
        raw_summary = raw_file.get("summary")
        if (
            not isinstance(filename, str)
            or not filename
            or not isinstance(raw_summary, Mapping)
        ):
            raise RuntimeError("invalid cargo llvm-cov JSON: invalid file summary")

        incomplete_metrics = tuple(
            metric
            for metric in (parse_metric(name, raw_summary) for name in METRIC_NAMES)
            if metric.count > 0 and metric.covered < metric.count
        )
        if incomplete_metrics:
            file_gaps.append(
                FileCoverageGap(filename=filename, metrics=incomplete_metrics)
            )

    file_gaps.sort(key=lambda item: item.filename)
    return CoverageReport(totals=totals, file_gaps=tuple(file_gaps))


def format_metrics(metrics: Sequence[MetricCoverage]) -> str:
    return ", ".join(
        f"{metric.name} {metric.percent:.2f}% ({metric.covered}/{metric.count})"
        for metric in metrics
    )


def format_failure(report: CoverageReport) -> str:
    incomplete_totals = [metric for metric in report.totals if not metric.is_complete]
    lines = [
        f"error: workspace code coverage is below 100% ({format_metrics(incomplete_totals)})",
        *(f"  {gap.filename}: {format_metrics(gap.metrics)}" for gap in report.file_gaps),
    ]
    return "\n".join(lines)


def parse_args(argv: Sequence[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Check that workspace code coverage via cargo llvm-cov is 100%."
    )
    parser.add_argument("--manifest-path", type=Path, help="Path to Cargo.toml")
    return parser.parse_args(argv)


def main(argv: Sequence[str] | None = None) -> int:
    args = parse_args(argv)
    try:
        raw_report = load_llvm_cov_report(args.manifest_path)
        report = extract_coverage_report(raw_report)
    except RuntimeError as error:
        print(f"error: {error}", file=sys.stderr)
        return 2

    print(f"Coverage: {format_metrics(report.totals)}")

    if not report.is_complete:
        print(format_failure(report), file=sys.stderr)
        return 1

    print("OK: workspace code coverage is 100%.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
