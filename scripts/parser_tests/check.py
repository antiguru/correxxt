#!/usr/bin/env python3
"""Check how an interpreter reads two million small programs, made by rule or at random.

usage: check.py check REXX [--sample N] [--family NAME ...] [--reference REXX | --no-reference]
       check.py record REXX [--family NAME ...]
       check.py list

`check` makes the programs again (`families.py`, `random_programs.py`), lets `driver.rex` run them
with REXX, and compares a checksum of the answers for every few hundred programs with the one in
`corpus/parser/checksums.txt`. With `--sample N` it takes one group in N, and at least one of every
family. REXX is the path of a `rexx` with its library beside it.

Where a checksum differs, a reference interpreter shows which programs changed: both run the
programs of that group, and the script prints those with two answers. The reference is
`--reference`, or else a build of the commit that last wrote the checksums, which this script makes
in `target/parser-reference`. The exit status is 1 when a checksum differs.

`record` writes the checksums anew after a wanted change. Look at the programs that `check` prints
before that: the checksums don't say whether an answer is right.

Some of the programs are hostile, so run this under a memory cap (`docs/developing.md`). On Linux
the script also gives every interpreter a cap of its own.
"""

import argparse
from collections import namedtuple
from concurrent.futures import ThreadPoolExecutor
import hashlib
from itertools import islice
import os
from pathlib import Path
import resource
import subprocess
import sys
import tarfile
import tempfile

import families

ROOT = Path(__file__).resolve().parents[2]
DRIVER = ROOT / "corpus/parser/driver.rex"
CHECKSUMS = ROOT / "corpus/parser/checksums.txt"
REFERENCES = ROOT / "target/parser-reference"
# Programs for one checksum. Changing it, or the order of the programs, changes every checksum.
GROUP = 400
# Groups for one run of the interpreter.
BATCH = 10
MEMORY = 8 * 1024**3
SECONDS = 300
HEAD = """\
# Checksums of the answers to the programs of scripts/parser_tests, written by `check.py record`.
# A family has a line with its name, the number of its programs and a checksum of the programs
# themselves, and then a checksum of the answers for each group of {} programs.
"""

Group = namedtuple("Group", "family number programs")
Recorded = namedtuple("Recorded", "count programs answers")


def checksum(lines):
    digest = hashlib.sha256()
    for line in lines:
        digest.update(b"%d\n" % len(line))
        digest.update(line)
    return digest.hexdigest()[:8]


def limit_memory():
    if sys.platform == "linux":
        resource.setrlimit(resource.RLIMIT_AS, (MEMORY, MEMORY))


def run(rexx, mode, programs, seconds=SECONDS):
    """The answers to the programs, and fewer when the interpreter ends early."""
    with tempfile.TemporaryDirectory(prefix="parser-tests-") as directory:
        directory = Path(directory)
        with open(directory / "programs", "wb") as out:
            for program in programs:
                out.write(b"%d\n%s\n" % (len(program), program))
        (directory / "work").mkdir()
        # A random program can hold any text as a command, so no command is found.
        environment = {"PATH": str(directory / "none"), "REXX_API_DIR": str(directory)}
        try:
            subprocess.run(
                [rexx, DRIVER, mode, directory / "programs", directory / "answers"],
                cwd=directory / "work",
                env=environment,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=seconds,
                preexec_fn=limit_memory,
            )
        except (OSError, subprocess.TimeoutExpired):
            return []
        try:
            return (directory / "answers").read_bytes().split(b"\n")[:-1]
        except FileNotFoundError:
            return []


def answers(rexx, mode, programs, seconds=SECONDS):
    """The answers to the programs. One that ends the interpreter, or doesn't end, has its own."""
    found = run(rexx, mode, programs, seconds)
    if len(found) == len(programs):
        return found
    if len(programs) == 1:
        return [b"no answer"]
    # The halves again, until the program stands alone.
    half = len(programs) // 2
    seconds = max(seconds // 2, 10)
    return answers(rexx, mode, programs[:half], seconds) + answers(
        rexx, mode, programs[half:], seconds
    )


def groups_of(family, digest):
    """The programs of a family in groups. `digest` gets the checksum of all of them."""
    whole = hashlib.sha256()
    source = families.programs(family)
    number = 0
    while programs := list(islice(source, GROUP)):
        for program in programs:
            whole.update(b"%d\n%s" % (len(program), program))
        digest[family] = (number * GROUP + len(programs), whole.hexdigest()[:8])
        yield Group(family, number, programs)
        number += 1


def batches(source, mode):
    source = iter(source)
    # A program with its trace takes a hundred times longer.
    size = 1 if mode == "run" else BATCH
    while batch := list(islice(source, size)):
        yield batch


def answer_batch(rexx, batch):
    """A checksum of the answers for each group of the batch, all of one family."""
    mode = families.FAMILIES[batch[0].family][0]
    found = answers(rexx, mode, [program for group in batch for program in group.programs])
    result = []
    for group in batch:
        result.append((group, checksum(found[: len(group.programs)])))
        del found[: len(group.programs)]
    return result


def answer_all(rexx, names, wanted=lambda family, number: True):
    """The checksums of the wanted groups by family and number, and the counts of the families."""
    counts, result, pending = {}, {}, []

    def collect():
        for group, value in pending.pop(0).result():
            result[group.family, group.number] = (value, group)

    workers = os.cpu_count() or 1
    with ThreadPoolExecutor(workers) as pool:
        for name in names:
            chosen = (g for g in groups_of(name, counts) if wanted(name, g.number))
            for batch in batches(chosen, families.FAMILIES[name][0]):
                pending.append(pool.submit(answer_batch, rexx, batch))
                # Keep only the programs that are next in memory.
                if len(pending) > 2 * workers:
                    collect()
        while pending:
            collect()
    return result, counts


def read_checksums():
    recorded = {}
    if not CHECKSUMS.exists():
        return recorded
    for line in CHECKSUMS.read_text(encoding="ascii").splitlines():
        words = line.split()
        if line.startswith("#") or not words:
            continue
        if line.startswith(" "):
            family.answers.extend(words)
        else:
            family = Recorded(int(words[1]), words[2], [])
            recorded[words[0]] = family
    return recorded


def write_checksums(recorded):
    lines = [HEAD.format(GROUP)]
    for name in families.FAMILIES:
        if name not in recorded:
            continue
        family = recorded[name]
        lines.append(f"{name} {family.count} {family.programs}\n")
        for start in range(0, len(family.answers), 10):
            lines.append(f"  {' '.join(family.answers[start : start + 10])}\n")
    CHECKSUMS.write_text("".join(lines), encoding="ascii")


def git(*arguments):
    command = ["git", "-C", ROOT, *arguments]
    return subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True).stdout.strip()


def build_reference():
    """The interpreter of the commit that last wrote the checksums."""
    if git("rev-parse", "--is-shallow-repository") == "true":
        git("fetch", "--quiet", "--unshallow", "origin")
    commit = git("log", "-1", "--format=%H", "--", CHECKSUMS)
    if not commit:
        sys.exit("The checksums are in no commit yet. Name an interpreter with --reference.")
    source = REFERENCES / commit
    target = REFERENCES / "target"
    rexx = source / "rexx"
    if rexx.exists():
        return rexx
    print(f"Building the reference interpreter from {commit[:9]} ...", flush=True)
    if not source.exists():
        source.mkdir(parents=True)
        archive = subprocess.Popen(
            ["git", "-C", ROOT, "archive", "--format=tar", commit], stdout=subprocess.PIPE
        )
        with tarfile.open(fileobj=archive.stdout, mode="r|") as files:
            files.extractall(source, filter="data")
        if archive.wait() != 0:
            sys.exit(f"git archive {commit} failed")
    subprocess.run(
        [
            "cargo",
            "build",
            "--quiet",
            "--release",
            "--locked",
            "-p",
            "correxxt",
            "-p",
            "correxxt-capi",
        ],
        cwd=source,
        env=dict(os.environ, CARGO_TARGET_DIR=str(target), CARGO_PROFILE_RELEASE_DEBUG="0"),
        check=True,
    )
    for library in ("librexx.so", "librexx.dylib"):
        if (target / "release" / library).exists():
            (source / library).write_bytes((target / "release" / library).read_bytes())
    rexx.write_bytes((target / "release/rexx").read_bytes())
    rexx.chmod(0o755)
    return rexx


def readable(program):
    text = "".join(chr(b) if 32 <= b < 127 and b != 37 or b == 10 else f"%{b:02X}" for b in program)
    return "\n".join(f"    | {line}" for line in text.split("\n"))


def difference(old, new):
    """The two answers as text. Of a long one, only the first line that differs."""
    old, new = (answer.decode("ascii").split("%0A") for answer in (old, new))
    if len(old) == len(new) == 1:
        return old[0], new[0]
    at = next((i for i, (a, b) in enumerate(zip(old, new)) if a != b), min(len(old), len(new)))
    return tuple(
        f"line {at + 1}: {answer[at] if at < len(answer) else '(none)'}" for answer in (old, new)
    )


def explain(rexx, reference, differing, recorded, shown):
    """Print the programs of the groups with two answers."""
    total = others = 0
    for group in differing:
        mode = families.FAMILIES[group.family][0]
        old = answers(reference, mode, group.programs)
        new = answers(rexx, mode, group.programs)
        if checksum(old) != recorded[group.family].answers[group.number]:
            others += 1
        for program, was, now in zip(group.programs, old, new):
            if was == now:
                continue
            total += 1
            if total <= shown:
                was, now = difference(was, now)
                print(f"{group.family} ({mode}):\n{readable(program)}")
                print(f"    reference: {was}\n    now:       {now}", flush=True)
    print(f"{total} programs with another answer in {len(differing)} groups")
    if others:
        print(f"In {others} of the groups the reference doesn't give the recorded answers either.")


def check(options):
    recorded = read_checksums()
    names = options.family or list(families.FAMILIES)
    failed = False

    def wanted(name, number):
        # The families start at different groups, so that a sample has more than their first ones.
        offset = int(hashlib.sha256(name.encode()).hexdigest(), 16)
        last = (recorded[name].count - 1) // GROUP if name in recorded else 0
        return (number + offset) % options.sample == 0 or last < options.sample and number == 0

    found, counts = answer_all(options.rexx, names, wanted)
    for name in names:
        if name not in recorded:
            print(f"{name}: no checksums; write them with `check.py record`")
            failed = True
        elif counts[name] != (recorded[name].count, recorded[name].programs):
            print(f"{name}: the programs are others than those of the checksums; record them anew")
            failed = True
            found = {key: value for key, value in found.items() if key[0] != name}
    found = {key: value for key, value in found.items() if key[0] in recorded}
    differing = [
        group
        for (name, number), (value, group) in found.items()
        if value != recorded[name].answers[number]
    ]
    programs = sum(len(group.programs) for _, group in found.values())
    print(f"{programs} programs in {len(found)} groups, {len(differing)} groups differ", flush=True)
    for name in names:
        numbers = [str(group.number) for group in differing if group.family == name]
        if numbers:
            print(f"{name}: {len(numbers)} groups differ, such as {', '.join(numbers[:5])}")
    if differing and not options.no_reference:
        reference = options.reference or build_reference()
        explain(options.rexx, reference, differing[: options.groups], recorded, options.show)
        if len(differing) > options.groups:
            print(f"{len(differing) - options.groups} more groups differ (--groups)")
    return 1 if failed or differing else 0


def record(options):
    recorded = read_checksums()
    names = options.family or list(families.FAMILIES)
    found, counts = answer_all(options.rexx, names)
    changed = 0
    for name in names:
        values = [found[name, number][0] for number in range(-(-counts[name][0] // GROUP))]
        before = recorded[name].answers if name in recorded else []
        changed += sum(a != b for a, b in zip(values, before)) + abs(len(values) - len(before))
        recorded[name] = Recorded(*counts[name], values)
    write_checksums(recorded)
    print(f"{len(found)} groups, {changed} of them changed")
    return 0


def main():
    parser = argparse.ArgumentParser(description="Check how an interpreter reads small programs.")
    commands = parser.add_subparsers(dest="command", required=True)
    executable = lambda text: Path(text).resolve()  # noqa: E731
    for name in ("check", "record"):
        command = commands.add_parser(name)
        command.add_argument("rexx", type=executable)
        command.add_argument("--family", action="append", choices=list(families.FAMILIES))
        if name == "check":
            command.add_argument("--sample", type=int, default=1, help="take one group in N")
            command.add_argument("--reference", type=executable, help="the rexx to compare with")
            command.add_argument("--no-reference", action="store_true", help="only name the count")
            command.add_argument("--show", type=int, default=20, help="programs to print")
            command.add_argument("--groups", type=int, default=200, help="groups to look into")
    commands.add_parser("list")
    options = parser.parse_args()
    if options.command == "list":
        for name, (mode, _) in families.FAMILIES.items():
            print(name, mode)
        return 0
    if run(options.rexx, "translate", [b"nop"]) != [b"ok"]:
        sys.exit(f"{options.rexx} can't run {DRIVER.name}. Is its library beside it?")
    return {"check": check, "record": record}[options.command](options)


if __name__ == "__main__":
    sys.exit(main())
