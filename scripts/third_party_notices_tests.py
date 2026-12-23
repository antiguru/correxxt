"""Controls for the third-party notices of the release files."""

from pathlib import Path
import tempfile
import unittest

import third_party_notices as notices


class Notices(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def write(self, path, text):
        target = self.root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding="utf-8")

    def crate(self, name):
        self.write(f"{name}/Cargo.toml", "")
        return {
            "name": name,
            "version": "1.0.0",
            "license": "MIT",
            "repository": None,
            "manifest_path": str(self.root / name / "Cargo.toml"),
        }

    def test_every_spelling_of_a_notice_file_is_found_and_nothing_else(self):
        held = [
            "Apache-LICENSE",
            "COPYING",
            "COPYRIGHT",
            "LICENSE-Apache-2.0_WITH_LLVM-exception",
            "LICENSE.txt",
            "LICENSES/ISC.txt",
            "NOTICE",
            "UNLICENSE",
            "license-mit",
            "vendored/library/LICENCE",
        ]
        for path in [*held, "README.md", "src/license.rs", "tests/data/LICENSE", "src/noticed.txt"]:
            self.write(f"a/{path}", path)
        found = notices.notice_files(self.root / "a")
        self.assertEqual({p.relative_to(self.root / "a").as_posix() for p in found}, set(held))

    def test_a_text_two_crates_share_is_written_once_under_both(self):
        crates = [self.crate("a"), self.crate("b"), self.crate("c")]
        self.write("a/LICENSE", "Shared terms\n")
        self.write("b/LICENSE-MIT", "Shared terms  \r\n")
        self.write("c/LICENSE", "Terms of c\n")
        text = notices.crate_notices(crates)
        self.assertEqual(text.count("Shared terms"), 1)
        self.assertIn("a 1.0.0: LICENSE\nb 1.0.0: LICENSE-MIT\n", text)
        self.assertIn("Terms of c", text)

    def test_a_crate_without_a_notice_file_fails_by_name(self):
        with self.assertRaisesRegex(notices.MissingNotice, "bare 1.0.0"):
            notices.crate_notices([self.crate("bare")])

    def test_the_standard_library_page_becomes_text_with_the_licences_it_names(self):
        docs = "share/doc/rust"
        self.write(
            f"{docs}/COPYRIGHT-library.html",
            "<style>p { top: 0 }</style><p>License: MIT OR Unicode-3.0</p>\n<p>A &amp; B</p>",
        )
        for name in ("MIT", "Unicode-3.0", "GPL-2.0-only"):
            self.write(f"{docs}/licenses/{name}.txt", f"text of {name}")
        text = notices.standard_library_notices(self.root)
        self.assertIn("A & B", text)
        self.assertIn("text of MIT", text)
        self.assertIn("text of Unicode-3.0", text)
        self.assertNotIn("text of GPL", text)
        self.assertNotIn("top: 0", text)

    def test_a_toolchain_without_the_page_fails(self):
        with self.assertRaisesRegex(notices.MissingNotice, "COPYRIGHT-library.html"):
            notices.standard_library_notices(self.root)


if __name__ == "__main__":
    unittest.main()
