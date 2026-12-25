#!/usr/bin/env python3
"""Checks that the package of every publishable crate holds its licence files and notice.

Each crate is published on its own, so its directory holds copies of the root's LICENSE-MIT
and LICENSE-APACHE, and a NOTICE about that crate alone. `--write` makes the copies again.
They are files and not symbolic links, which a Windows checkout can turn into text files.

The check fails when a package lacks one of the three, when a copy differs from the root's file,
when a NOTICE doesn't start with the crate's name, and when it names a path that the package
doesn't hold.
"""

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
COPIES = ("LICENSE-MIT", "LICENSE-APACHE")
URL = re.compile(r"https?://\S+")
# A path in a notice: a word with a slash in or after it, or the name of a source or data file.
PATH = re.compile(r"\b[\w.-]+/[\w./-]*|\b[\w-]+\.(?:rs|rex|tsv|txt)\b")


def lines(path):
    """The lines of a file, whichever line ends a checkout gave it."""
    return path.read_text(encoding="utf-8").splitlines()


def paths(text):
    """The paths a notice names, without the slash or full stop at their end."""
    return [path.rstrip("./") for path in PATH.findall(URL.sub("", text))]


def holds(packaged, path):
    """Whether the package holds the file, or files of the directory, `path`."""
    return path in packaged or any(name.startswith(f"{path}/") for name in packaged)


def problems(name, directory, packaged, root=ROOT):
    """What is wrong with the licence files of one crate, given the files of its package."""
    found = [f"{name}: the package has no {file}" for file in (*COPIES, "NOTICE")
             if file not in packaged]
    for file in COPIES:
        if file in packaged and lines(directory / file) != lines(root / file):
            found.append(f"{name}: {file} differs from the root's (run with --write)")
    if "NOTICE" in packaged:
        text = (directory / "NOTICE").read_text(encoding="utf-8")
        if not text.startswith(f"{name} "):
            found.append(f"{name}: NOTICE doesn't start with the crate's name")
        found += [f"{name}: NOTICE names {path}, which the package doesn't hold"
                  for path in paths(text) if not holds(packaged, path)]
    return found


def run(*command):
    return subprocess.run(
        command, cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding="utf-8"
    ).stdout


def publishable():
    """The name and directory of every workspace crate that can be published."""
    metadata = json.loads(run("cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"))
    return [(package["name"], Path(package["manifest_path"]).parent)
            for package in metadata["packages"] if package["publish"] != []]


def packaged_files(name):
    """The files `cargo package` puts into the crate's package, as they stand in the checkout."""
    listed = run("cargo", "package", "--locked", "--allow-dirty", "--list", "-p", name)
    return {line.replace("\\", "/") for line in listed.splitlines()}


def main():
    arguments = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    arguments.add_argument("--write", action="store_true", help="make the copies again first")
    options = arguments.parse_args()
    crates = publishable()
    if options.write:
        for _, directory in crates:
            for file in COPIES:
                (directory / file).write_bytes((ROOT / file).read_bytes())
    found = [problem for name, directory in crates
             for problem in problems(name, directory, packaged_files(name))]
    for problem in found:
        print(problem, file=sys.stderr)
    if found or not crates:
        sys.exit(1)
    print(f"{len(crates)} crates hold their licence files")


if __name__ == "__main__":
    main()
