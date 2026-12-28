#!/usr/bin/env python3
"""Controls for coverage_summary.py: which lines count, and what makes a gap new."""

from contextlib import redirect_stdout
import io
from pathlib import Path
import tempfile
import unittest

import coverage_summary

SOURCE = """\
pub(crate) fn first(value: u8) -> u8 {
    if value == 0 {
        return refuse();
    }
    value
}
#[cfg(test)]
use helper::only_for_tests;

fn second() {
    let a = call();
    let b = other();
}

#[cfg(test)]
mod tests {
    fn a_test() {}
}
"""


class Summary(unittest.TestCase):
    def setUp(self):
        place = tempfile.TemporaryDirectory()
        self.addCleanup(place.cleanup)
        self.root = Path(place.name)

    def run_on(self, source, missed, *arguments, name="src/num/src/lib.rs"):
        """The page for `source`, every line of which runs but those that `missed` holds."""
        file = self.root / name
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(source)
        lines = source.rstrip("\n").split("\n")
        records = [f"DA:{n},{int(not any(m in line for m in missed))}" for n, line in enumerate(lines, 1)]
        lcov = self.root / "lines.lcov"
        lcov.write_text("\n".join([f"SF:{file}", *records, "end_of_record", ""]))
        out = io.StringIO()
        with redirect_stdout(out):
            coverage_summary.main(
                [str(lcov), "--gaps", str(self.root / "gaps.txt"), "--root", str(self.root), *arguments]
            )
        return out.getvalue()

    def again(self):
        """The arguments that compare with the run before."""
        previous = self.root / "previous.txt"
        previous.write_text((self.root / "gaps.txt").read_text())
        return "--previous", str(previous)

    def test_test_code_does_not_count(self):
        page = self.run_on(SOURCE, ["only_for_tests", "a_test"])
        # 18 lines, less the `use` with its attribute and the module of 4 lines.
        self.assertIn("The tests run 100.0% of 12 lines. 0 are run by no test.", page)

    def test_a_file_of_tests_does_not_count(self):
        with self.assertRaises(SystemExit):
            self.run_on(SOURCE, [], name="src/num/tests/all.rs")

    def test_a_gap_names_its_function(self):
        self.run_on(SOURCE, ["let a", "let b"])
        gaps = (self.root / "gaps.txt").read_text()
        self.assertIn("gap\tsrc/num/src/lib.rs\t11-12\t2\tsecond\n\tlet a = call();\n\tlet b = other();\n", gaps)

    def test_a_gap_that_moves_is_not_new(self):
        self.run_on(SOURCE, ["refuse()"])
        page = self.run_on("// A comment.\n" + SOURCE, ["refuse()"], *self.again())
        self.assertIn("1 are run by no test, as many as in the last run.", page)
        self.assertIn("0 since the last run.", page)

    def test_a_gap_that_grows_counts_its_new_lines(self):
        self.run_on(SOURCE, ["let a"])
        page = self.run_on(SOURCE, ["let a", "let b"], "--source-url", "https://host/tree", *self.again())
        self.assertIn("2 are run by no test, 1 more than in the last run.", page)
        self.assertIn(
            "[`src/num/src/lib.rs:11` to 12](https://host/tree/src/num/src/lib.rs#L11-L12), `second`: 1 new line",
            page,
        )

    def test_the_same_line_twice_is_one_new_gap(self):
        twice = SOURCE.replace("    let b = other();\n", "    use_it();\n    let a = call();\n")
        self.run_on(SOURCE, ["let a"])
        page = self.run_on(twice, ["let a"], *self.again())
        self.assertIn("1 since the last run:", page)

    def test_a_file_names_its_lines_not_run(self):
        page = self.run_on(SOURCE, ["let a", "let b", "refuse()"], "--source-url", "https://host/tree")
        self.assertIn("* [`src/num/src/lib.rs`](https://host/tree/src/num/src/lib.rs): 3 of 12\n", page)

    def test_failed_tests_are_named(self):
        failed = self.root / "failed.txt"
        failed.write_text("correxxt::signals one\n")
        self.assertIn("* `correxxt::signals one`", self.run_on(SOURCE, [], "--failed", str(failed)))


if __name__ == "__main__":
    unittest.main()
