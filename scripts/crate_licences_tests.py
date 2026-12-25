#!/usr/bin/env python3
"""Controls for the check of the licence files in the published crates."""

import io
import tarfile
import tempfile
import unittest
from pathlib import Path

from crate_licences import problems, read_package

LICENCES = {"LICENSE-MIT": b"mit\nterms\n", "LICENSE-APACHE": b"apache\n"}
PACKAGE = {
    **LICENCES,
    "NOTICE": b"demo is ours.\n\nsrc/a.rs follows a crate, see third-party/x/.\n",
    "src/a.rs": b"",
    "third-party/x/LICENSE": b"",
}


def found(**changed):
    """The problems of the package with some files changed, or left out where None is given."""
    files = {**PACKAGE, **{name.replace("_", "-"): data for name, data in changed.items()}}
    return without(files, *(name for name, data in files.items() if data is None))


def without(files, *names):
    return problems("demo", {k: v for k, v in files.items() if k not in names}, LICENCES)


class Problems(unittest.TestCase):
    def test_a_complete_package_has_none(self):
        self.assertEqual(found(), [])

    def test_each_missing_file_is_named(self):
        for name in (*LICENCES, "NOTICE"):
            self.assertEqual(without(PACKAGE, name), [f"demo: the package has no {name}"])

    def test_a_link_packaged_as_its_target_is_named(self):
        self.assertEqual(
            found(LICENSE_MIT=b"../../LICENSE-MIT"),
            ["demo: LICENSE-MIT in the package isn't the root's text"],
        )

    def test_line_ends_do_not_count(self):
        self.assertEqual(found(LICENSE_MIT=b"mit\r\nterms\r\n"), [])

    def test_a_notice_of_another_crate_is_named(self):
        self.assertEqual(
            found(NOTICE=b"other is ours.\n"), ["demo: NOTICE doesn't start with the crate's name"]
        )

    def test_a_path_outside_the_package_is_named(self):
        for path, named in (("src/a.rs", "src/a.rs"), ("third-party/x/LICENSE", "third-party/x")):
            self.assertEqual(
                without(PACKAGE, path),
                [f"demo: NOTICE names {named}, which the package doesn't hold"],
            )
        self.assertEqual(
            found(NOTICE=b"demo (https://example.org/a-b/c-d) has src/b.rs, c.rs and gone/.\n"),
            [f"demo: NOTICE names {path}, which the package doesn't hold"
             for path in ("src/b.rs", "c.rs", "gone")],
        )

    def test_an_archive_is_read_by_the_paths_in_the_package(self):
        with tempfile.TemporaryDirectory() as directory:
            archive = Path(directory, "demo-0.1.0.crate")
            with tarfile.open(archive, "w:gz") as files:
                for name, data in PACKAGE.items():
                    member = tarfile.TarInfo(f"demo-0.1.0/{name}")
                    member.size = len(data)
                    files.addfile(member, io.BytesIO(data))
            self.assertEqual(read_package(archive), PACKAGE)


if __name__ == "__main__":
    unittest.main()
