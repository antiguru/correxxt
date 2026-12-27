"""Trial: compare_engines.py with every line that differs, for the programs of the `open:` and platform rows. Not for main."""
import difflib
from pathlib import Path
import sys

import compare_engines as ce

ALL = len(sys.argv) > 1 and "rexx.exe" in sys.argv[1]
WANTED = """event_semaphore_post external_call_dynamic package_external_merge requires_dynamic_search rexxutil_search_path rexxutil_file_search
 platform_qualify rexxutil_temp stream_charin_eof stream_position_arg stream_table_sh sys_semaphore timer_post timer_rem scope_internal_depth scope_setlocal
 rexxutil_file_copy_move rexxutil_file_tests rexxutil_library_requires sys_file_functions sys_wait_event""".split()


def every_difference(ours, theirs, directory):
    for place, name in ((str(directory).encode(), b"<dir>"), (str(ce.CORPUS).encode(), b"<corpus>")):
        ours, theirs = ours.replace(place, name), theirs.replace(place, name)
    sides = [[line.decode("utf-8", "backslashreplace")[:220] for line in side.splitlines()] for side in (ours, theirs)]
    return "\n" + "\n".join(line for line in difflib.unified_diff(*sides, "correxxt", "ooRexx", lineterm="", n=0) if line[:3] not in ("---", "+++"))


ce.first_difference = every_difference
known = ce.programs("")
ce.programs = lambda only: [name for name in known if any(wanted in name for wanted in WANTED)]
sys.exit(ce.main() and 0)
