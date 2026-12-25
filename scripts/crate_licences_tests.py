#!/usr/bin/env python3
"""Controls for the check of the licence files in the published crates."""

import tempfile
import unittest
from pathlib import Path

from crate_licences import problems

FILES = {
    "LICENSE-MIT": "mit\n",
    "LICENSE-APACHE": "apache\n",
    "NOTICE": "demo is ours.\n\nsrc/a.rs follows a crate, see third-party/x/.\n",
}
PACKAGED = {*FILES, "src/a.rs", "third-party/x/LICENSE"}


class Problems(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.crate = self.root / "demo"
        self.crate.mkdir()
        for name, text in FILES.items():
            (self.root / name).write_text(text)
            (self.crate / name).write_text(text)

    def found(self, packaged=PACKAGED):
        return problems("demo", self.crate, set(packaged), self.root)

    def test_a_complete_package_has_none(self):
        self.assertEqual(self.found(), [])

    def test_each_missing_file_is_named(self):
        for name in FILES:
            self.assertEqual(self.found(PACKAGED - {name}), [f"demo: the package has no {name}"])

    def test_a_changed_copy_is_named_and_line_ends_do_not_count(self):
        (self.crate / "LICENSE-MIT").write_bytes(b"mit\r\n")
        self.assertEqual(self.found(), [])
        (self.crate / "LICENSE-MIT").write_text("other\n")
        self.assertEqual(
            self.found(), ["demo: LICENSE-MIT differs from the root's (run with --write)"]
        )

    def test_a_notice_of_another_crate_is_named(self):
        (self.crate / "NOTICE").write_text("other is ours.\n")
        self.assertEqual(self.found(), ["demo: NOTICE doesn't start with the crate's name"])

    def test_a_path_outside_the_package_is_named(self):
        for path in ("src/a.rs", "third-party/x/LICENSE"):
            self.assertIn("which the package doesn't hold", "\n".join(self.found(PACKAGED - {path})))
        (self.crate / "NOTICE").write_text("demo (https://example.org/a-b/c-d) has src/b.rs, c.rs and gone/.\n")
        self.assertEqual(
            self.found(),
            [f"demo: NOTICE names {path}, which the package doesn't hold"
             for path in ("src/b.rs", "c.rs", "gone")],
        )


if __name__ == "__main__":
    unittest.main()
