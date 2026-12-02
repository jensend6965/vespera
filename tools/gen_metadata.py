#!/usr/bin/env python3
"""Generate option descriptions from Umbriel's Markdown docs.

Umbriel ships a machine-readable schema but not human descriptions. Its user docs
contain option tables, so this script joins the two. Static metadata in
src/metadata.rs remains the curated override; this fills the long tail.

Usage:
    tools/gen_metadata.py --docs ../umbriel/docs/user --out assets/metadata.generated.json
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
from pathlib import Path

# Only pages that carry option tables map to a schema section. Pages that hold
# field lists or value tables (ipc.md, display-features.md, window-states.md)
# stay unmapped, and only configuration.md may fill leftovers below: it spans
# several sections, so its [drm] table needs the suffix fallback. streaming.md
# stays unmapped because its [[window_rule]] blocks are examples, not options.
SECTION_FROM_FILE = {
    "appearance": "appearance",
    "tab-groups": "appearance",
    "title-bars": "appearance",
    "animation": "animation",
    "layout": "layout",
    "layout-scrolling": "layout",
    "layout-master": "layout",
    "layout-dwindle": "layout",
    "layout-stacking": "layout",
    "input": "input",
    "pointer-and-focus": "input",
    "outputs": "output",
    "window-rules": "window_rule",
    "window-rules-appearance": "window_rule",
    "window-rules-behavior": "window_rule",
    "window-rules-placement": "window_rule",
    "layer-rules": "layer_rule",
    "workspaces": "workspace",
    "scratchpad": "scratchpad",
    "effects": "effects",
    "workspaces-overview": "overview",
    "security": "security_context_rule",
    "keybinds": "keybinds",
    "configuration": None,
}

# configuration.md is the only cross-section page whose option tables cannot be
# reached through a single mapped section. Other unmapped pages are field or
# value tables and must never supply an option description.
CROSS_SECTION_FILES = {"configuration"}

TOML_HEADER = re.compile(r"^\s*\[\[?([a-zA-Z0-9_.<>-]+)\]\]?\s*$")
HEADING = re.compile(r"^#{1,3}\s+(.+?)\s*$")
TABLE_ROW = re.compile(r"^\s*\|")


def humanize_heading(text: str) -> str:
    text = re.sub(r"[`*_]", "", text)
    text = re.sub(r"[^a-zA-Z0-9]+", "_", text.strip().lower())
    return text.strip("_")


def clean_cell(cell: str) -> str:
    cell = cell.strip()
    cell = cell.strip("`").strip()
    cell = cell.replace("\\|", "|")
    return cell


def clean_description(text: str) -> str:
    text = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", text)
    text = text.replace("`", "")
    text = re.sub(r"\s+", " ", text).strip()
    if len(text) > 180:
        cut = text[:177].rsplit(" ", 1)[0]
        text = cut + "…"
    return text


def looks_like_key(value: str) -> bool:
    if not value or " " in value:
        return False
    if value.startswith(("[", "]", '"', "'", "{", "}", "(")):
        return False
    if value.startswith("#") or value in {"true", "false", "none"}:
        return False
    return bool(re.match(r"^[a-zA-Z0-9_.<>\[\]-]+$", value))


def row_keys(cell: str) -> list[str]:
    """Return the option keys named in a table's first cell.

    The docs group related keys into one row, as in
    ``| `close`, `maximize`, `minimize` | Button backgrounds. |``.
    """
    parts = [part.strip() for part in cell.split(",")]
    if len(parts) > 1:
        keys = [part.strip("`").strip() for part in parts]
        return keys if all(looks_like_key(key) for key in keys) else []
    key = clean_cell(cell)
    if not looks_like_key(key) or set(key) <= {"-", ":"}:
        return []
    return [key]


def commit_date(docs: Path, revision: str) -> str:
    """The committer date of the pinned revision, so a stale pin is visible."""
    result = subprocess.run(
        ["git", "-C", str(docs), "log", "-1", "--format=%cs", revision],
        capture_output=True,
        text=True,
    )
    if result.returncode != 0 or not result.stdout.strip():
        detail = result.stderr.strip() or "git returned no date"
        raise SystemExit(f"cannot read the commit date for Umbriel revision {revision}: {detail}")
    return result.stdout.strip()


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--docs", type=Path, default=Path("../umbriel/docs/user"))
    parser.add_argument("--out", type=Path, default=Path("assets/metadata.generated.json"))
    parser.add_argument("--schema", type=Path)
    args = parser.parse_args()

    docs = sorted(args.docs.glob("*.md"))
    if not docs:
        parser.error(f"no Markdown files found in {args.docs}")

    if args.schema:
        schema = json.loads(args.schema.read_text())
    else:
        schema = json.loads(
            subprocess.check_output(["umbriel", "config", "schema", "--json"])
        )

    paths = {
        option["path"]
        for option in schema["options"]
        if option["type"] not in {"table", "map", "array_of_tables"}
    }
    sections = {path.split(".")[0].split("[")[0] for path in paths}

    descriptions: dict[str, str] = {}
    stats: dict[str, int] = {}
    rows: list[tuple[str, str, str, str | None, list[str]]] = []

    for doc in docs:
        section = SECTION_FROM_FILE.get(doc.stem)
        text = doc.read_text(encoding="utf-8")
        recent_prefixes: list[str] = []
        heading_key = ""

        for line in text.splitlines():
            header = TOML_HEADER.match(line)
            if header:
                name = header.group(1).rstrip(".")
                if line.strip().startswith("[["):
                    name = name.split(".")[0] + "[]"
                if name not in recent_prefixes:
                    recent_prefixes.insert(0, name)
                    del recent_prefixes[8:]
                continue

            heading = HEADING.match(line)
            if heading:
                heading_key = humanize_heading(heading.group(1))
                recent_prefixes.clear()
                continue

            if not TABLE_ROW.match(line):
                continue

            raw_cells = [cell.strip() for cell in line.strip().strip("|").split("|")]
            if len(raw_cells) < 2:
                continue
            keys = row_keys(raw_cells[0])
            if not keys:
                continue

            description = clean_description(clean_cell(raw_cells[-1]))
            if not description:
                continue

            for key in keys:
                candidates: list[str] = []
                first = key.split(".")[0]
                if "." in key and first in sections:
                    candidates.append(key)
                for prefix in recent_prefixes:
                    if key.startswith(prefix + "."):
                        candidates.append(key)
                    else:
                        candidates.append(prefix + "." + key)
                if section:
                    if heading_key:
                        candidates.append(section + "." + heading_key + "." + key)
                    candidates.append(section + "." + key)
                    candidates.append(section + "[]." + key)
                    candidates.append(section + "." + key.replace("[]", ""))
                candidates.append(key)
                rows.append((doc.stem, key, description, section, candidates))

    def assign(path: str, description: str) -> None:
        descriptions[path] = description
        section_name = path.split(".")[0].split("[")[0]
        stats[section_name] = stats.get(section_name, 0) + 1

    # First pass: exact and prefix candidates from TOML headers, headings, and
    # the mapped section. A real option table always beats a later suffix match.
    leftover: list[tuple[str, str, str, str | None]] = []
    for stem, key, description, section, candidates in rows:
        matched = next((candidate for candidate in candidates if candidate in paths), None)
        if matched is None:
            leftover.append((stem, key, description, section))
        elif matched not in descriptions:
            assign(matched, description)

    # Second pass: the suffix fallback. Rows from a mapped page fill only that
    # section, so layout.md cannot describe input.* leaves.
    remaining: list[tuple[str, str, str, str | None]] = []
    for stem, key, description, section in leftover:
        if section is None:
            remaining.append((stem, key, description, section))
            continue
        suffix_matches = [
            path
            for path in paths
            if path not in descriptions
            and path.split(".")[0].split("[")[0] == section
            and (path.endswith("." + key) or path.endswith("[]." + key))
        ]
        if len(suffix_matches) == 1:
            assign(suffix_matches[0], description)
        else:
            remaining.append((stem, key, description, section))

    # configuration.md is the one cross-section page allowed to fill leftovers;
    # ipc.md and other unmapped pages hold field or value tables and never do.
    for stem, key, description, section in remaining:
        if section is not None or stem not in CROSS_SECTION_FILES:
            continue
        suffix_matches = [
            path
            for path in paths
            if path not in descriptions
            and (path.endswith("." + key) or path.endswith("[]." + key))
        ]
        if len(suffix_matches) == 1:
            assign(suffix_matches[0], description)

    # A union-valued leaf can have child leaves in the schema, such as
    # input.touchpad.scroll_factor accepting a number or a per-axis table. When
    # the docs describe the parent, the children share that description.
    described = dict(descriptions)
    for path in sorted(paths - set(descriptions)):
        parent = path.rsplit(".", 1)[0]
        if parent in described:
            assign(path, described[parent])

    revision = schema.get("revision")
    if not revision:
        parser.error("the schema does not record a revision; cannot pin the commit date")

    out = {
        "source": "Umbriel user documentation (MIT)",
        "umbriel_version": schema.get("version"),
        "umbriel_revision": revision,
        "umbriel_commit_date": commit_date(args.docs, revision),
        "descriptions": dict(sorted(descriptions.items())),
    }
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(out, indent=2) + "\n", encoding="utf-8")

    print(f"schema leaves: {len(paths)}")
    print(f"generated descriptions: {len(descriptions)} ({len(descriptions) / len(paths):.0%})")
    for name, count in sorted(stats.items(), key=lambda item: -item[1]):
        print(f"  {name:24} {count}")


if __name__ == "__main__":
    main()
