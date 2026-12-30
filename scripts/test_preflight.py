#!/usr/bin/env python3
"""Check inputs and external tools before running Rust workspace gates.

`--standalone` omits the oracle's `build/lib` libraries from the input check.
"""

import os
from pathlib import Path
import re
import shutil
import subprocess
import sys


NATIVE = tuple(
    f"build/lib/lib{name}.so"
    for name in ("rexx", "rexxapi", "rxregexp", "rxmath", "orxmethod", "orxfunction", "rxsock")
)
SUITE_FILES = (
    "ootest/ooTest.frm", "ootest/framework/OOREXXUNIT.CLS",
    "ootest/testOORexx.rex", "ootest/worker.rex",
)
SUITE_DIRS = tuple(f"ootest/ooRexx/{name}" for name in (
    "base/expressions", "base/keyword", "base/bif", "API",
))
DOCS = tuple(f"oodocs/rexxref/en-US/{name}.xml" for name in (
    "provide", "fundclasses", "collclasses", "utilityclasses", "streamclasses",
))
CHECKOUTS = ("ootest", "oodocs")
SVN_ID = re.compile(r"^git-svn-id: \S+@(\d+) ", re.MULTILINE)


def missing_inputs(root, standalone=False):
    """Return missing files and directories relative to this checkout."""
    native = () if standalone else NATIVE
    return [path for path in (*native, *SUITE_FILES, *DOCS)
            if not (root / path).is_file()] + [
                path for path in SUITE_DIRS if not (root / path).is_dir()]


def pinned_revisions(root):
    corpus = root / "corpus"
    suite = (corpus / "suite-revision.txt").read_text(encoding="utf-8").strip()
    prefix = "# derived-at: oodocs/rexxref/en-US r"
    metadata = (corpus / "docs/hierarchy-edges.txt").read_text(encoding="utf-8")
    docs = next(line.removeprefix(prefix) for line in metadata.splitlines()
                if line.startswith(prefix))
    return dict(zip(CHECKOUTS, (suite, docs)))


def wrong_revisions(root, checkouts):
    if not checkouts:
        return []
    pins = pinned_revisions(root)
    wrong = []
    for checkout in checkouts:
        result = subprocess.run(
            ["git", "--git-dir", str(root / checkout / ".git"), "log", "-1", "--format=%B"],
            capture_output=True, text=True, check=False,
        )
        # The commits of ooRexx's mirrors name their SVN revision at the end of the message.
        ids = SVN_ID.findall(result.stdout) if result.returncode == 0 else []
        revision = ids[-1] if ids else ""
        if revision != pins[checkout]:
            wrong.append((checkout, revision, pins[checkout]))
    return wrong


USAGE = "usage: test_preflight.py [--standalone] [-- COMMAND ARG ...]"


def main(argv):
    root = Path(__file__).resolve().parents[1]
    standalone = bool(argv) and argv[0] == "--standalone"
    if standalone:
        argv = argv[1:]
    if argv and (argv[0] != "--" or len(argv) == 1):
        print(USAGE, file=sys.stderr)
        return 2
    missing = missing_inputs(root, standalone)
    tools = ("git", "cc", "c++", "g++")
    missing_tools = [name for name in tools if shutil.which(name) is None]
    existing = [checkout for checkout in CHECKOUTS if (root / checkout).exists()]
    incomplete = [checkout for checkout in existing
                  if any(path.startswith(checkout + "/") for path in missing)]
    stale = [] if "git" in missing_tools else wrong_revisions(
        root, [checkout for checkout in existing if checkout not in incomplete],
    )
    if missing_tools:
        print(f"Rust test tools missing from PATH: {', '.join(missing_tools)}",
              file=sys.stderr)
        print("Install git and a C/C++ toolchain as needed, and check PATH.",
              file=sys.stderr)
    if missing or stale:
        print(f"Rust test prerequisites missing or out of date in {root}:", file=sys.stderr)
        for path in missing:
            print(f"  {root / path}", file=sys.stderr)
        build = root / "build"
        if not standalone and build.exists() and not build.is_symlink():
            print("Move the existing build path aside so setup can create the oracle link.",
                  file=sys.stderr)
        for checkout in incomplete:
            print(f"Move the incomplete {checkout} checkout aside so setup can fetch the pinned revision.",
                  file=sys.stderr)
        for checkout, revision, pin in stale:
            if revision:
                print(f"{checkout} is at r{revision}. Setup moves it to r{pin}, unless it is a link.",
                      file=sys.stderr)
            else:
                print(f"Move {checkout} aside. It is not a checkout of ooRexx's GitHub mirror.",
                      file=sys.stderr)
        option = " --standalone" if standalone else ""
        print(f"Run from the checkout root:\n  scripts/setup-third-party.sh{option}\n"
              f"Then rerun: python3 scripts/test_preflight.py{option}", file=sys.stderr)
    if missing or stale or missing_tools:
        return 1
    if argv:
        os.execvp(argv[1], argv[1:])
    print(f"Rust test prerequisites present in {root}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
