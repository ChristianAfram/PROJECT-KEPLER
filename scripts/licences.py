#!/usr/bin/env python3
"""Write the licences of every crate inside the programs, for the download.

    licences.py TARGET_TRIPLE OUTPUT

A crate without a text of its own is named with its authors and source."""
import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent


def crates(target):
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--filter-platform", target], cwd=ROOT))
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    todo, seen = list(meta["workspace_members"]), set()
    while todo:
        name = todo.pop()
        if name in seen:
            continue
        seen.add(name)
        for dep in nodes[name]["deps"]:
            # Only what is linked in, not what builds or tests it.
            if any(kind["kind"] is None for kind in dep["dep_kinds"]):
                todo.append(dep["pkg"])
    members = set(meta["workspace_members"])
    return sorted((packages[i] for i in seen - members), key=lambda p: (p["name"], p["version"]))


def texts(package):
    folder = pathlib.Path(package["manifest_path"]).parent
    names = ("licen", "copying", "notice", "unlicense")
    found = [f for f in sorted(folder.iterdir()) if f.is_file() and f.name.lower().startswith(names)]
    return [f.read_text(encoding="utf-8", errors="replace").strip() for f in found]


def main():
    target, output = sys.argv[1], pathlib.Path(sys.argv[2])
    same, bare = {}, []
    for package in crates(target):
        title = f"{package['name']} {package['version']} ({package['license']})"
        found = texts(package)
        if not found:
            bare.append((title, package))
        for text in found:
            same.setdefault(text, []).append(title)
    parts = ["KEPLER is made with the work of many others. Their licences follow.\n"
             "Pictures, models and sounds: see assets/CREDITS.md."]
    if bare:
        lines = []
        for title, package in bare:
            by = ", ".join(a.split("<")[0].strip() for a in package["authors"]) or "its authors"
            where = package["repository"] or "crates.io"
            lines.append(f"{title}, by {by}, {where}")
        parts.append("These come without a text of their own; the standard texts of the licences named, "
                     "found below, apply:\n" + "\n".join(lines))
    for text, titles in sorted(same.items(), key=lambda item: item[1][0]):
        parts.append("\n".join(titles) + "\n\n" + text)
    output.write_text(("\n\n" + "=" * 80 + "\n\n").join(parts) + "\n", encoding="utf-8")
    print(f"{output}: {len(same)} texts, {len(bare)} crates without one")


if __name__ == "__main__":
    main()
