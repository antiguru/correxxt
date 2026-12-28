#!/usr/bin/env python3
"""Write what scripts/coverage.sh measured as a Markdown page: the parts, the change, the files with the
most lines that no test runs, the new gaps.

usage: coverage_summary.py LCOV --gaps FILE [--previous FILE] [--failed FILE] [--longest N]
                           [--source-url URL]

LCOV is the `lines.lcov` of scripts/coverage.sh. The page goes to standard output. FILE of `--gaps`
receives every stretch of lines that no test runs, with its function, and the next run takes that
file as `--previous` to say what changed.

Test code does not count: files of tests, benchmarks and models, and items under `#[cfg(test)]`. A
gap is new when the previous file does not hold the same lines of the same function, so a gap that
only moved in its file is not. FILE of
`--failed` names tests that failed, one a line. The page judges no percentage, and the exit status does not depend
on one.
"""

import argparse
from collections import Counter
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
NOT_COUNTED = re.compile(
    r"(^|/)(tests|test_support|benches|golden|mutants|exercise)(/|\.rs)|model\.rs$"
    r"|^src/(bench|oracle|extract|upstream)/"
)
# The first pattern that finds a file names its part.
PARTS = [
    (
        "tools and test doubles",
        r"src/(spec|inventory|highlight|names)/|/bin/(?!rexx\.rs|rexxc\.rs)|callbacks/fake"
        r"|api/src/(header|constants|layout)\.rs|settlement_observer|/sim\.rs|library_shape|tests?\.rs$",
    ),
    ("librexxapi", r"capi-rxapi/"),
    ("ooSockets", r"oosockets"),
    ("C API", r"src/(api|capi)/|dispatch/library|correxxt/src/(capi|embedding|libraries)\.rs"),
    ("RxSock", r"rxsock"),
    ("streams, commands and input", r"stream|command|redirect|input\.rs|open_file|output"),
    ("scheduler and guards", r"scheduler|guards|island|baton|activity|semaphore"),
    ("numbers", r"src/num/"),
    ("parser", r"src/parse/"),
    ("API service", r"src/rxapi"),
    ("RexxUtil and other functions", r"builtin"),
    ("objects and classes", r"dispatch|environment|value\.rs|variables|classes|install"),
    ("running clauses", r"run|ir/|eval|parse_template|condition|error|trace|interpret"),
    ("the rest", r""),
]
FUNCTION = re.compile(r"\s*(?:pub(?:\([^)]*\))? )?(?:(?:const|async|unsafe|extern \"[^\"]*\") )*fn (\w+)")
# A line of these characters alone says nothing about what is missing.
PUNCTUATION = re.compile(r"[\s(){}\[\],;]*")


def counts(path):
    """The highest count of each line, by file, over every record of an lcov file."""
    files, lines = {}, {}
    with open(path, encoding="utf-8") as records:
        for record in records:
            if record.startswith("SF:"):
                lines = files.setdefault(record[3:].rstrip("\n"), {})
            elif record.startswith("DA:"):
                number, count = record[3:].split(",")[:2]
                lines[int(number)] = max(lines.get(int(number), 0), int(count))
    return files


def test_lines(source):
    """The numbers of the lines in items under `#[cfg(test)]`."""
    found, at = set(), 0
    while at < len(source):
        attribute = re.match(r"(\s*)#\[cfg\((?:all\()?test\b", source[at])
        if not attribute:
            at += 1
            continue
        # The item ends at a brace, or at a line without one that ends in `;`, of its own indentation.
        indent, end = attribute[1], at + 1
        while end < len(source) and not (
            source[end].startswith(indent + "}")
            or re.fullmatch(re.escape(indent) + r"\S[^{]*;", source[end].rstrip())
        ):
            end += 1
        found.update(range(at + 1, end + 2))
        at = end + 1
    return found


def counted(lcov, root):
    """The lines that count, as {path: ({number: count}, source)}."""
    result = {}
    for name, lines in counts(lcov).items():
        path = Path(name)
        if not path.is_relative_to(root / "src"):
            continue
        relative = path.relative_to(root).as_posix()
        if NOT_COUNTED.search(relative):
            continue
        source = path.read_text(encoding="utf-8", errors="replace").split("\n")
        tests = test_lines(source)
        kept = {number: count for number, count in lines.items() if number not in tests}
        if kept:
            result[relative] = (kept, source)
    return result


def gaps(path, lines, source):
    """The stretches of lines with no count above 0: (path, first, last, lines, function, text)."""
    stretch = []
    for number in [*sorted(lines), None]:
        if number is not None and lines[number] == 0:
            stretch.append(number)
            continue
        if stretch:
            first, last = stretch[0], stretch[-1]
            function = next(
                (m[1] for text in reversed(source[:first]) if (m := FUNCTION.match(text))), "-"
            )
            text = [source[line - 1].strip() for line in stretch]
            yield path, first, last, len(stretch), function, [t for t in text if not PUNCTUATION.fullmatch(t)]
        stretch = []


def part_of(path):
    return next(name for name, pattern in PARTS if re.search(pattern, path))


def write_gaps(file, totals, found):
    for name, (lines, missed) in totals.items():
        file.write(f"part\t{name}\t{lines}\t{missed}\n")
    for path, first, last, size, function, text in found:
        file.write(f"gap\t{path}\t{first}-{last}\t{size}\t{function}\n")
        file.writelines(f"\t{line}\n" for line in text)


def read_gaps(path):
    """The parts, and how often each line is in a gap of each function, of a file of `write_gaps`."""
    totals, held, place = {}, Counter(), None
    with open(path, encoding="utf-8") as lines:
        for line in lines:
            fields = line.rstrip("\n").split("\t")
            if fields[0] == "part":
                totals[fields[1]] = (int(fields[2]), int(fields[3]))
            elif fields[0] == "gap":
                place = fields[1], fields[4]
            else:
                held[(*place, line[1:].rstrip("\n"))] += 1
    return totals, held


def new_gaps(found, held):
    """The gaps with lines that `held` does not have, the most new lines first."""
    held, result = held.copy(), []
    for path, first, last, _, function, text in found:
        new = 0
        for line in text:
            key = path, function, line
            if held[key]:
                held[key] -= 1
            else:
                new += 1
        if new:
            result.append((new, path, first, last, function))
    return sorted(result, key=lambda gap: (-gap[0], gap[1:]))


def share(lines, missed):
    return f"{100 * (lines - missed) / lines:.1f}%" if lines else "-"


def page(totals, lines_of, found, previous, failed, longest, source_url):
    lines, missed = (sum(column) for column in zip(*totals.values()))
    yield "## Lines that no test runs\n"
    text = f"The tests run {share(lines, missed)} of {lines:,} lines. {missed:,} are run by no test"
    if previous:
        before = sum(gone for _, gone in previous[0].values())
        text += (
            f", {abs(missed - before):,} {'more' if missed > before else 'fewer'} than in the last run"
            if missed != before
            else ", as many as in the last run"
        )
    yield text + ".\n"
    yield "| Part | Lines | Not run | Change | Run |"
    yield "| :-- | --: | --: | --: | --: |"
    for name, (of, gone) in totals.items():
        change = "-"
        if previous and name in previous[0]:
            change = f"{gone - previous[0][name][1]:+,}" if gone != previous[0][name][1] else "0"
        yield f"| {name} | {of:,} | {gone:,} | {change} | {share(of, gone)} |"
    missed_in = Counter()
    for path, _, _, size, _, _ in found:
        missed_in[path] += size
    if missed_in:
        yield f"\n## Files with the most lines not run\n\nOf {len(missed_in):,} files:\n"
        for path, size in sorted(missed_in.items(), key=lambda one: (-one[1], one[0]))[:longest]:
            place = f"[`{path}`]({source_url}/{path})" if source_url else f"`{path}`"
            yield f"* {place}: {size:,} of {lines_of[path]:,}"
    if previous:
        fresh = new_gaps(found, previous[1])
        yield f"\n## New gaps\n\n{len(fresh):,} since the last run" + (
            f", the {longest} longest:\n" if len(fresh) > longest else ":\n" if fresh else "."
        )
        for new, path, first, last, function in fresh[:longest]:
            place = f"`{path}:{first}`" + (f" to {last}" if last > first else "")
            if source_url:
                place = f"[{place}]({source_url}/{path}#L{first}-L{last})"
            yield f"* {place}, `{function}`: {new} new {'line' if new == 1 else 'lines'}"
    else:
        yield "\nThere is no earlier run to compare with."
    if failed:
        yield f"\n## Failed tests\n\n{len(failed)} failed, so what only they reach can be missing:\n"
        yield from (f"* `{name}`" for name in failed)


def main(arguments):
    parser = argparse.ArgumentParser()
    parser.add_argument("lcov")
    parser.add_argument("--gaps", required=True)
    parser.add_argument("--previous")
    parser.add_argument("--failed")
    parser.add_argument("--longest", type=int, default=20)
    parser.add_argument("--source-url", help="the address of the tree, for links to the new gaps")
    parser.add_argument("--root", type=Path, default=ROOT, help="the checkout that LCOV names")
    options = parser.parse_args(arguments)
    files = counted(options.lcov, options.root)
    if not files:
        sys.exit(f"{options.lcov} counts no line under {options.root / 'src'}")
    totals, found = {name: (0, 0) for name, _ in PARTS}, []
    for path, (lines, source) in sorted(files.items()):
        of, gone = totals[part_of(path)]
        totals[part_of(path)] = of + len(lines), gone + sum(count == 0 for count in lines.values())
        found.extend(gaps(path, lines, source))
    previous = read_gaps(options.previous) if options.previous else None
    failed = Path(options.failed).read_text().splitlines() if options.failed else []
    with open(options.gaps, "w", encoding="utf-8") as file:
        write_gaps(file, totals, found)
    lines_of = {path: len(lines) for path, (lines, _) in files.items()}
    print("\n".join(page(totals, lines_of, found, previous, failed, options.longest, options.source_url)))


if __name__ == "__main__":
    main(sys.argv[1:])
