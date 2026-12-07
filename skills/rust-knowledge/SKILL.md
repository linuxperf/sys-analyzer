---
name: rust-knowledge
description: Use when refreshing, curating, or consulting Rust API guidelines, Elegant APIs in Rust, and Rust design patterns knowledge stored as local Markdown.
---

# Rust Knowledge

## Overview

Use this skill to keep a local Markdown knowledge base of Rust API design guidance. The extractor fetches the configured sources, keeps Rust-relevant Markdown, and writes curated files under `knowledges/`.

## Sources

| Source | Output directory | Notes |
| --- | --- | --- |
| `api-guidelines` | `knowledges/api-guidelines/` | Clones `rust-lang/api-guidelines` and curates Markdown. |
| `elegant-apis-in-rust` | `knowledges/elegant-apis-in-rust/` | Downloads the article HTML and converts it to Markdown. |
| `design-patterns` | `knowledges/design-patterns/` | Clones `rust-unofficial/patterns` and curates Markdown. |

## Refresh Workflow

From the repository root, run:

```bash
python3 skills/rust-knowledge/scripts/extract_knowledge.py
```

Use `--source <name>` to refresh only one source. Use `--output <dir>` or `--cache <dir>` when the default `knowledges/` and `.cache/rust-knowledge/` paths are not appropriate.

## Curation Rules

- Keep Markdown that contains Rust API, crate, trait, ownership, pattern, unsafe, Cargo, or related Rust terms.
- Skip project-administration files such as `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, and license/changelog files.
- Flatten curated files to the root of each source directory.
- Preserve a source subdirectory only when flattening would overwrite another file with the same name.
- Convert the standalone HTML article to a single Markdown file with source attribution.

## Validation

Run the extractor tests after changing curation behavior:

```bash
python3 -m unittest discover -s tests
```
