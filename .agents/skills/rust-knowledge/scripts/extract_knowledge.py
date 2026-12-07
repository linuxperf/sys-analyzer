#!/usr/bin/env python3
"""Fetch and curate Rust knowledge sources into Markdown files."""

from __future__ import annotations

import argparse
import html
import re
import shutil
import subprocess
import sys
import urllib.request
from dataclasses import dataclass
from html.parser import HTMLParser
from pathlib import Path


@dataclass(frozen=True)
class Source:
    name: str
    url: str
    kind: str
    output_file: str | None = None


SOURCES = {
    "api-guidelines": Source(
        "api-guidelines",
        "https://github.com/rust-lang/api-guidelines",
        "git",
    ),
    "elegant-apis-in-rust": Source(
        "elegant-apis-in-rust",
        "https://deterministic.space/elegant-apis-in-rust.html",
        "html",
        "elegant-apis-in-rust.md",
    ),
    "design-patterns": Source(
        "design-patterns",
        "https://github.com/rust-unofficial/patterns",
        "git",
    ),
}

ADMIN_FILENAMES = {
    "changelog.md",
    "code_of_conduct.md",
    "contributing.md",
    "license.md",
    "security.md",
    "summary.md",
    "translations.md",
}
ADMIN_PREFIXES = (".github/", "third_party/")
STRIPPED_ROOTS = {"book", "content", "docs", "src"}
RUST_TERMS = {
    "api",
    "borrow",
    "cargo",
    "crate",
    "enum",
    "lifetime",
    "macro",
    "module",
    "ownership",
    "rust",
    "rustc",
    "struct",
    "trait",
    "unsafe",
}


def is_admin_markdown(path: Path) -> bool:
    relative = path.as_posix().lower()
    return path.name.lower() in ADMIN_FILENAMES or relative.startswith(ADMIN_PREFIXES)


def is_rust_knowledge(text: str) -> bool:
    lowered = text.lower()
    return any(re.search(rf"\b{re.escape(term)}\b", lowered) for term in RUST_TERMS)


def destination_for(source_root: Path, path: Path, collisions: set[str]) -> Path:
    relative = path.relative_to(source_root)
    parts = list(relative.parts)
    while len(parts) > 1 and parts[0].lower() in STRIPPED_ROOTS:
        parts.pop(0)

    if path.name.lower() == "readme.md":
        parts[-1] = "index.md"

    flattened = parts[-1]
    if flattened.lower() not in collisions:
        return Path(flattened)
    return Path(*parts)


def curate_markdown_tree(source_root: Path, output_root: Path) -> list[Path]:
    candidates: list[Path] = []
    for path in sorted(source_root.rglob("*.md")):
        if is_admin_markdown(path.relative_to(source_root)):
            continue
        text = path.read_text(encoding="utf-8", errors="replace")
        if not is_rust_knowledge(text):
            continue
        candidates.append(path)

    names: dict[str, int] = {}
    for path in candidates:
        names[path.name.lower()] = names.get(path.name.lower(), 0) + 1
    collisions = {name for name, count in names.items() if count > 1}

    written: list[Path] = []
    for path in candidates:
        destination = output_root / destination_for(source_root, path, collisions)
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_text(path.read_text(encoding="utf-8", errors="replace").rstrip() + "\n", encoding="utf-8")
        written.append(destination)
    return written


class MarkdownHTMLParser(HTMLParser):
    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.blocks: list[str] = []
        self.inline: list[str] = []
        self.skip_stack: list[str] = []
        self.heading_level: int | None = None
        self.in_pre = False

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        if tag in {"script", "style", "nav", "header", "footer"}:
            self.skip_stack.append(tag)
            return
        if self.skip_stack:
            return
        if tag in {"p", "li", "pre", "h1", "h2", "h3", "h4", "h5", "h6"}:
            self.flush_inline()
        if tag.startswith("h") and tag[1:].isdigit():
            self.heading_level = int(tag[1])
        elif tag == "pre":
            self.in_pre = True
        elif tag == "br":
            self.inline.append("\n")

    def handle_endtag(self, tag: str) -> None:
        if self.skip_stack and self.skip_stack[-1] == tag:
            self.skip_stack.pop()
            return
        if self.skip_stack:
            return
        if tag.startswith("h") and tag[1:].isdigit():
            text = self.consume_inline()
            if text:
                self.blocks.append(f"{'#' * int(tag[1])} {text}")
            self.heading_level = None
        elif tag == "p":
            self.flush_inline()
        elif tag == "li":
            text = self.consume_inline()
            if text:
                self.blocks.append(f"- {text}")
        elif tag == "pre":
            code = self.consume_inline(preserve_newlines=True).strip("\n")
            if code:
                self.blocks.append(f"```\n{code}\n```")
            self.in_pre = False

    def handle_data(self, data: str) -> None:
        if self.skip_stack:
            return
        self.inline.append(data if self.in_pre else re.sub(r"\s+", " ", data))

    def consume_inline(self, preserve_newlines: bool = False) -> str:
        text = "".join(self.inline)
        self.inline.clear()
        if preserve_newlines:
            return html.unescape(text)
        return html.unescape(re.sub(r"\s+", " ", text).strip())

    def flush_inline(self) -> None:
        text = self.consume_inline()
        if text:
            self.blocks.append(text)

    def markdown(self) -> str:
        self.flush_inline()
        return "\n\n".join(block for block in self.blocks if block.strip()).strip() + "\n"


def write_html_article(raw_html: str, output_path: Path, source_url: str) -> None:
    parser = MarkdownHTMLParser()
    parser.feed(raw_html)
    markdown = parser.markdown()
    if not markdown.startswith("# "):
        title = re.search(r"<title[^>]*>(.*?)</title>", raw_html, flags=re.IGNORECASE | re.DOTALL)
        title_text = html.unescape(re.sub(r"\s+", " ", title.group(1)).strip()) if title else output_path.stem
        markdown = f"# {title_text}\n\n{markdown}"
    output_path.parent.mkdir(parents=True, exist_ok=True)
    output_path.write_text(markdown.rstrip() + f"\n\nSource: {source_url}\n", encoding="utf-8")


def prepare_empty_dir(path: Path) -> None:
    if path.exists():
        shutil.rmtree(path)
    path.mkdir(parents=True)


def fetch_git_source(source: Source, cache_root: Path) -> Path:
    target = cache_root / source.name
    if target.exists():
        subprocess.run(["git", "-C", str(target), "pull", "--ff-only"], check=True)
    else:
        subprocess.run(["git", "clone", "--depth", "1", source.url, str(target)], check=True)
    return target


def fetch_html(url: str) -> str:
    request = urllib.request.Request(url, headers={"User-Agent": "rust-knowledge-extractor/1.0"})
    with urllib.request.urlopen(request, timeout=30) as response:
        return response.read().decode("utf-8", errors="replace")


def extract_source(source: Source, output_root: Path, cache_root: Path) -> list[Path]:
    source_output = output_root / source.name
    prepare_empty_dir(source_output)
    if source.kind == "git":
        checkout = fetch_git_source(source, cache_root)
        return curate_markdown_tree(checkout, source_output)
    if source.kind == "html":
        raw_html = fetch_html(source.url)
        output_file = source.output_file or f"{source.name}.md"
        output_path = source_output / output_file
        write_html_article(raw_html, output_path, source.url)
        return [output_path]
    raise ValueError(f"Unsupported source kind: {source.kind}")


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--output",
        type=Path,
        default=Path("knowledges"),
        help="Directory where curated Markdown is written.",
    )
    parser.add_argument(
        "--cache",
        type=Path,
        default=Path(".cache/rust-knowledge"),
        help="Directory used for cloned repositories.",
    )
    parser.add_argument(
        "--source",
        action="append",
        choices=sorted(SOURCES),
        help="Source to extract. Repeat to select multiple sources. Defaults to all.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    selected = args.source or sorted(SOURCES)
    args.cache.mkdir(parents=True, exist_ok=True)

    total = 0
    for name in selected:
        written = extract_source(SOURCES[name], args.output, args.cache)
        total += len(written)
        print(f"{name}: wrote {len(written)} file(s)")
    print(f"Done. Wrote {total} curated Markdown file(s) under {args.output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
