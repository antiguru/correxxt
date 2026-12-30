"""Controls for the test entry preflight."""

from contextlib import redirect_stderr
from io import StringIO
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import test_preflight as preflight


def svn_id(revision):
    return f"Subject\n\ngit-svn-id: https://svn.example/code/trunk@{revision} 0b6c\n\n"


class Prerequisites(unittest.TestCase):
    def test_empty_checkout_reports_native_suite_and_docs_paths(self):
        with tempfile.TemporaryDirectory() as directory:
            missing = preflight.missing_inputs(Path(directory))
        self.assertIn("build/lib/librxregexp.so", missing)
        self.assertIn("ootest/ooTest.frm", missing)
        self.assertIn("oodocs/rexxref/en-US/fundclasses.xml", missing)

    def test_complete_inputs_pass_and_missing_leaf_is_reported(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for path in (*preflight.NATIVE, *preflight.SUITE_FILES, *preflight.DOCS):
                target = root / path
                target.parent.mkdir(parents=True, exist_ok=True)
                target.touch()
            for path in preflight.SUITE_DIRS:
                (root / path).mkdir(parents=True, exist_ok=True)
            self.assertEqual(preflight.missing_inputs(root), [])
            (root / "build/lib/librxmath.so").unlink()
            self.assertEqual(preflight.missing_inputs(root), ["build/lib/librxmath.so"])

    def test_oracle_sibling_cannot_satisfy_checkout_local_inputs(self):
        with tempfile.TemporaryDirectory() as directory:
            parent = Path(directory)
            library = parent / "oracle/build/lib/librxregexp.so"
            library.parent.mkdir(parents=True)
            library.touch()
            root = parent / "worktree"
            root.mkdir()
            self.assertIn("build/lib/librxregexp.so", preflight.missing_inputs(root))

    def test_standalone_needs_no_native_library(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for path in (*preflight.SUITE_FILES, *preflight.DOCS):
                target = root / path
                target.parent.mkdir(parents=True, exist_ok=True)
                target.touch()
            for path in preflight.SUITE_DIRS:
                (root / path).mkdir(parents=True, exist_ok=True)
            self.assertEqual(preflight.missing_inputs(root, standalone=True), [])
            self.assertIn("build/lib/librxmath.so", preflight.missing_inputs(root))

    def test_standalone_still_reports_a_missing_suite_checkout(self):
        with tempfile.TemporaryDirectory() as directory:
            missing = preflight.missing_inputs(Path(directory), standalone=True)
        self.assertIn("ootest/ooTest.frm", missing)
        self.assertIn("oodocs/rexxref/en-US/fundclasses.xml", missing)
        self.assertNotIn("build/lib/librxmath.so", missing)

    def test_missing_tool_blocks_command_with_all_standalone_inputs_present(self):
        stderr = StringIO()
        with (
            patch.object(preflight, "missing_inputs", return_value=[]),
            patch.object(preflight.shutil, "which",
                         side_effect=lambda name: None if name == "c++" else f"/bin/{name}"),
            patch.object(preflight.os, "execvp") as execute,
            redirect_stderr(stderr),
        ):
            self.assertEqual(preflight.main(["--standalone", "--", "cargo", "nextest"]), 1)
        self.assertIn("Rust test tools missing from PATH: c++", stderr.getvalue())
        self.assertIn("Install git and a C/C++ toolchain", stderr.getvalue())
        execute.assert_not_called()

    def test_cc_override_does_not_replace_the_compiler_the_tests_call(self):
        stderr = StringIO()
        with (
            patch.dict(preflight.os.environ, {"CC": "/toolchain/gcc"}),
            patch.object(preflight, "missing_inputs", return_value=[]),
            patch.object(preflight.shutil, "which",
                         side_effect=lambda name: None if name == "cc" else name),
            patch.object(preflight.os, "execvp") as execute,
            redirect_stderr(stderr),
        ):
            self.assertEqual(preflight.main(["--standalone", "--", "cargo", "nextest"]), 1)
        self.assertIn("Rust test tools missing from PATH: cc", stderr.getvalue())
        execute.assert_not_called()

    def test_fresh_checkout_does_not_get_move_aside_advice(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            stderr = StringIO()
            with (
                patch.object(preflight, "__file__", root / "scripts/test_preflight.py"),
                patch.object(preflight.shutil, "which", side_effect=lambda name: name),
                redirect_stderr(stderr),
            ):
                self.assertEqual(preflight.main(["--standalone"]), 1)
        self.assertNotIn("Move", stderr.getvalue())
        self.assertIn("scripts/setup-third-party.sh --standalone", stderr.getvalue())

    def test_incomplete_checkout_gets_the_standalone_remedy(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "ootest").mkdir()
            stderr = StringIO()
            with (
                patch.object(preflight, "__file__", root / "scripts/test_preflight.py"),
                patch.object(preflight.shutil, "which", side_effect=lambda name: name),
                redirect_stderr(stderr),
            ):
                self.assertEqual(preflight.main(["--standalone"]), 1)
        self.assertIn("Move the incomplete ootest checkout aside", stderr.getvalue())
        self.assertIn("scripts/setup-third-party.sh --standalone", stderr.getvalue())
        self.assertNotIn("Move the existing build path aside", stderr.getvalue())

    def test_existing_build_directory_gets_the_full_setup_remedy(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for path in preflight.NATIVE:
                target = root / path
                target.parent.mkdir(parents=True, exist_ok=True)
                target.touch()
            stderr = StringIO()
            with (
                patch.object(preflight, "__file__", root / "scripts/test_preflight.py"),
                patch.object(preflight.shutil, "which", side_effect=lambda name: name),
                redirect_stderr(stderr),
            ):
                self.assertEqual(preflight.main([]), 1)
                (root / "build").rename(root / "oracle")
                (root / "build").symlink_to("oracle", target_is_directory=True)
                with redirect_stderr(StringIO()) as linked_stderr:
                    self.assertEqual(preflight.main([]), 1)
                self.assertNotIn("Move the existing build path aside", linked_stderr.getvalue())
                with redirect_stderr(StringIO()) as standalone_stderr:
                    (root / "build").unlink()
                    (root / "oracle").rename(root / "build")
                    self.assertEqual(preflight.main(["--standalone"]), 1)
                self.assertNotIn("Move the existing build path aside", standalone_stderr.getvalue())
        self.assertIn("Move the existing build path aside", stderr.getvalue())
        self.assertIn("scripts/setup-third-party.sh\n", stderr.getvalue())

    def test_complete_stale_checkout_blocks_the_command(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for path in (*preflight.SUITE_FILES, *preflight.DOCS):
                target = root / path
                target.parent.mkdir(parents=True, exist_ok=True)
                target.touch()
            for path in preflight.SUITE_DIRS:
                (root / path).mkdir(parents=True, exist_ok=True)
            metadata = root / "corpus/docs/hierarchy-edges.txt"
            metadata.parent.mkdir(parents=True)
            metadata.write_text("# derived-at: oodocs/rexxref/en-US r13624\n", encoding="utf-8")
            (metadata.parent.parent / "suite-revision.txt").write_text("13623\n", encoding="utf-8")
            stderr = StringIO()
            command = ["--standalone", "--", "cargo", "nextest"]
            with (
                patch.object(preflight, "__file__", root / "scripts/test_preflight.py"),
                patch.object(preflight.shutil, "which", side_effect=lambda name: name),
                patch.object(preflight.os, "execvp") as execute,
                patch.object(preflight.subprocess, "run") as git,
                redirect_stderr(stderr),
            ):
                git.return_value.returncode = 0
                git.return_value.stdout = svn_id(13624)
                self.assertEqual(preflight.main(command), 1)
                execute.assert_not_called()
                git.assert_any_call(
                    ["git", "--git-dir", str(root / "ootest/.git"), "log", "-1", "--format=%B"],
                    capture_output=True, text=True, check=False,
                )
                self.assertIn("ootest is at r13624. Setup moves it to r13623", stderr.getvalue())
                self.assertNotIn("oodocs is at", stderr.getvalue())
                git.return_value.stdout = "A commit of another repository\n"
                self.assertEqual(preflight.main(command), 1)
                self.assertIn("Move ootest aside. It is not a checkout", stderr.getvalue())
                execute.assert_not_called()
                git.side_effect = [
                    preflight.subprocess.CompletedProcess([], 0, svn_id(13623)),
                    preflight.subprocess.CompletedProcess([], 0, svn_id(13624)),
                ]
                self.assertEqual(preflight.main(command), 0)
                execute.assert_called_once_with("cargo", ["cargo", "nextest"])


if __name__ == "__main__":
    unittest.main()
