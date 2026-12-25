#!/usr/bin/env python3
"""Checks that the package of every publishable crate holds its licence files and notice.

Each crate is published on its own, so its package needs the texts of LICENSE-MIT and
LICENSE-APACHE, and a NOTICE about that crate alone. In the crate's directory the two licence
files are symbolic links to the root's, and packaging puts the texts in their place. In a
checkout without symbolic links, as on Windows, it would package the path of the text instead.

This builds the packages and fails when one lacks a file of the three, when a licence isn't the
root's text, when a NOTICE doesn't start with the crate's name, and when it names a path that the
package doesn't hold.
"""

import json
import re
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LICENCES = ("LICENSE-MIT", "LICENSE-APACHE")
URL = re.compile(r"https?://\S+")
# A path in a notice: a word with a slash in or after it, or the name of a source or data file.
PATH = re.compile(r"\b[\w.-]+/[\w./-]*|\b[\w-]+\.(?:rs|rex|tsv|txt)\b")


def paths(text):
    """The paths a notice names, without the slash or full stop at their end."""
    return [path.rstrip("./") for path in PATH.findall(URL.sub("", text))]


def problems(name, package, licences):
    """What is wrong with a crate's licence files, given the bytes of each file of its package
    and of the root's licences."""
    found = [f"{name}: the package has no {file}" for file in (*LICENCES, "NOTICE")
             if file not in package]
    # `splitlines` leaves out which line ends a checkout gave the files.
    found += [f"{name}: {file} in the package isn't the root's text"
              for file in LICENCES
              if file in package and package[file].splitlines() != licences[file].splitlines()]
    notice = package.get("NOTICE", f"{name} ".encode()).decode()
    if not notice.startswith(f"{name} "):
        found.append(f"{name}: NOTICE doesn't start with the crate's name")
    found += [f"{name}: NOTICE names {path}, which the package doesn't hold"
              for path in paths(notice)
              if not any(file == path or file.startswith(f"{path}/") for file in package)]
    return found


def read_package(archive):
    """The bytes of each file in a `.crate` archive, by its path in the package."""
    with tarfile.open(archive) as files:
        return {member.name.split("/", 1)[1]: files.extractfile(member).read()
                for member in files if member.isfile()}


def packages(directory):
    """Builds the package of every publishable crate, and gives its name and files."""
    metadata = json.loads(subprocess.run(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"],
        cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding="utf-8",
    ).stdout)
    crates = [crate for crate in metadata["packages"] if crate["publish"] != []]
    selected = [argument for crate in crates for argument in ("-p", crate["name"])]
    subprocess.run(
        ["cargo", "package", "--quiet", "--locked", "--allow-dirty", "--no-verify",
         "--target-dir", directory, *selected],
        cwd=ROOT, check=True,
    )
    for crate in crates:
        archive = Path(directory, "package", f"{crate['name']}-{crate['version']}.crate")
        yield crate["name"], read_package(archive)


def main():
    licences = {file: (ROOT / file).read_bytes() for file in LICENCES}
    with tempfile.TemporaryDirectory() as directory:
        checked = {name: problems(name, package, licences)
                   for name, package in packages(directory)}
    found = [problem for listed in checked.values() for problem in listed]
    for problem in found:
        print(problem, file=sys.stderr)
    if found or not checked:
        sys.exit(1)
    print(f"{len(checked)} packages hold their licence files")


if __name__ == "__main__":
    main()
