#!/usr/bin/env python3
"""Writes the notices of the third-party code a release build contains.

    third_party_notices.py [--out FILE] [--target TRIPLE]

The file, `THIRD-PARTY-NOTICES.txt` at the repository root unless `--out` names another, lists the
crates that the shipped commands and libraries link for the target (the host when none is given),
as `cargo tree` resolves them from `Cargo.lock`. It holds every licence, copyright and notice file
of each crate's package, and the Rust standard library's own copyright file from the toolchain in
use. Identical texts are written once. Build scripts, procedural macros and test dependencies are
left out, because no release file contains them.

It fails, writing nothing, when a crate's package holds no such file or the toolchain has no
copyright file: a release then needs a decision, not a gap.
"""

import argparse
from html.parser import HTMLParser
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent

# What `.github/workflows/release.yml` builds and the Debian package ships.
PACKAGES = ("correxxt", "correxxt-capi", "correxxt-capi-rxapi", "correxxt-rxapi")

NOTICE_NAME = re.compile(r"(^|[-_.])(un)?(licen[cs]es?|copying|copyright|notice)([-_.]|$)", re.I)
SOURCE_SUFFIXES = {".rs", ".c", ".h", ".py", ".sh", ".toml", ".json", ".yml", ".yaml"}
NOT_SHIPPED = {"tests", "benches", "examples"}

RULE = "=" * 80


class MissingNotice(Exception):
    """A release file would contain code whose notices are not at hand."""


def notice_files(package):
    """The licence, copyright and notice files under a crate's package directory."""
    found = []
    for path in sorted(package.rglob("*")):
        parts = path.relative_to(package).parts
        if NOT_SHIPPED.intersection(parts[:-1]) or path.suffix.lower() in SOURCE_SUFFIXES:
            continue
        if path.is_file() and any(NOTICE_NAME.search(part) for part in parts):
            found.append(path)
    return found


def read_text(path):
    lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    return "\n".join(line.rstrip() for line in lines).strip("\n")


def crate_notices(crates):
    """The list of the crates, and each distinct text under the crates it belongs to.

    `crates` holds `cargo metadata` package records.
    """
    texts = {}
    listed = []
    for crate in crates:
        name = f"{crate['name']} {crate['version']}"
        package = Path(crate["manifest_path"]).parent
        files = notice_files(package)
        if not files:
            raise MissingNotice(f"{name} ({crate['license']}) has no licence file in {package}")
        listed.append(f"{name}\n    {crate['license']}\n    {crate['repository'] or ''}".rstrip())
        for path in files:
            owners = texts.setdefault(read_text(path), [])
            owners.append(f"{name}: {path.relative_to(package).as_posix()}")
    sections = ["\n".join(listed)]
    for text, owners in texts.items():
        sections.append("\n".join([RULE, *owners, RULE, "", text]))
    return "\n\n".join(sections)


class _Text(HTMLParser):
    """The text of an HTML page, without its style sheets."""

    def __init__(self):
        super().__init__()
        self.parts = []
        self.hidden = 0

    def handle_starttag(self, tag, attrs):
        self.hidden += tag in ("style", "script")

    def handle_endtag(self, tag):
        self.hidden -= tag in ("style", "script")

    def handle_data(self, data):
        if not self.hidden:
            self.parts.append(data)


def standard_library_notices(sysroot):
    """The standard library's copyright file as text, and the licence texts it names."""
    docs = Path(sysroot) / "share/doc/rust"
    page = docs / "COPYRIGHT-library.html"
    if not page.is_file():
        raise MissingNotice(f"the Rust toolchain has no {page}")
    parser = _Text()
    parser.feed(page.read_text(encoding="utf-8"))
    parser.close()
    text = re.sub(r"\n(\s*\n){2,}", "\n\n", "".join(parser.parts)).strip("\n")
    named = set()
    for expression in re.findall(r"License: *(.*)", text):
        named.update(re.split(r"[\s()/]+", expression))
    sections = ["\n".join([RULE, "Rust standard library", RULE, "", text])]
    for path in sorted((docs / "licenses").glob("*.txt")):
        if path.stem in named:
            header = f"Rust standard library: {path.stem}"
            sections.append("\n".join([RULE, header, RULE, "", read_text(path)]))
    return "\n\n".join(sections)


def run(*command):
    return subprocess.run(
        command, cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding="utf-8"
    ).stdout


def shipped_crates(target):
    """The `cargo metadata` records of the third-party crates the shipped files link."""
    metadata = json.loads(
        run("cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target)
    )
    packages = {(p["name"], p["version"]): p for p in metadata["packages"] if p["source"]}
    selection = [argument for name in PACKAGES for argument in ("-p", name)]
    tree = run(
        "cargo", "tree", "--locked", "--target", target, "--edges", "normal,no-proc-macro",
        "--prefix", "none", "--no-dedupe", "--format", "{p}", *selection,
    )
    linked = set()
    for line in tree.splitlines():
        if line:
            name, version = line.split()[:2]
            linked.add((name, version.removeprefix("v")))
    return [packages[key] for key in sorted(linked) if key in packages]


def host():
    return re.search(r"^host: (.*)$", run("rustc", "-vV"), re.M).group(1)


def main():
    arguments = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    arguments.add_argument("--out", type=Path, default=ROOT / "THIRD-PARTY-NOTICES.txt")
    arguments.add_argument("--target")
    options = arguments.parse_args()
    target = options.target or host()
    try:
        crates = shipped_crates(target)
        sysroot = run("rustc", "--print", "sysroot").strip()
        body = f"{crate_notices(crates)}\n\n{standard_library_notices(sysroot)}"
    except MissingNotice as missing:
        sys.exit(f"third_party_notices.py: {missing}")
    header = (
        "correxxt is licensed under MIT OR Apache-2.0 (LICENSE-MIT, LICENSE-APACHE). Its commands\n"
        f"and libraries for {target} contain the Rust crates below and the Rust\n"
        "standard library. Each is under its own licence; their notices follow the list."
    )
    options.out.parent.mkdir(parents=True, exist_ok=True)
    with options.out.open("w", encoding="utf-8", newline="\n") as out:
        out.write(f"{header}\n\n{body}\n")
    print(f"{options.out}: {len(crates)} crates and the Rust standard library")


if __name__ == "__main__":
    main()
