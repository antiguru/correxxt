#!/usr/bin/env python3
"""Compare release interpreters on a pinned, fixed-work Linux scorecard."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import signal
from statistics import median
import subprocess
import sys
import tarfile
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[1]
DOCS = "https://svn.code.sf.net/p/oorexx/code-0/docs/trunk"
WORD_REF = "1d475861d7141ef2fafff293d9339f56e4b0f5db"
PARSER_REF = "33cf252de3a7ca99b0dbe89a8fe2adb81c9c824b"
CAP = 8 * 1024**3
DEFAULT_CASES = ("cps", "svg", "wordcount", "parser")
LOCAL_CASES = {
    "compound-update": ("bench/parity/compound-update.rex", b"300000 600000 900000\n"),
    "grid-bfs": ("bench/parity/grid-bfs.rex", b"342 249408 48391080\n"),
    "interpret": ("bench/programs/interpret.rex", b"540000\n"),
    "listops": ("bench/programs/listops.rex", b"100000 1 100000 4800000\n"),
    "parse-delimiters": (
        "bench/parity/parse-delimiters.rex",
        b"[Soup in my largest ][ettle bubbles]\n"
        b"[in my largest ][ettle bubbles Soup]\n"
        b"[my largest ][ettle bubbles Soup in]\n"
        b"[largest ][ettle bubbles Soup in my]\n",
    ),
}
CASES = (*DEFAULT_CASES, "mqzos", "shipment-rollup", "forum-rank", *LOCAL_CASES)
ASSETS = {
    "mqzos.rexx": (
        "https://raw.githubusercontent.com/ibm-messaging/mq-rexx-utils/"
        "1f03bf758a8a281a564110f4611c3ca5691ebdec/mqzos.rexx",
        "93fc765544b3422e49259bee9b17a21b8edf5efdf456b8cf354dffe59c89ed40",
    ),
    "ebnf2svg.rex": (
        f"{DOCS}/tools/RailRoadDiagrams/ebnf2svg.rex?p=13932",
        "6951c267e904677ad9f94dcf8bea98e591262c8eb097c9cab0793ed8e696a76c",
    ),
    "utilityclasses.ebnf": (
        f"{DOCS}/rexxref/en-US/images/classes/utilityclasses.ebnf?p=13932",
        "8b4845a2382c413376091970362c93c305fc049b19de66b97a027d00cc87ff98",
    ),
    "wordcount.rex": (
        "https://raw.githubusercontent.com/acmeism/RosettaCodeData/"
        f"{WORD_REF}/Task/Word-frequency/REXX/word-frequency-1.rexx",
        "b8c0ab7fb67d5ad5262b036b5dd624ca8af9d703b5368da0e85e7f2ad777adf4",
    ),
    "parser.tgz": (
        f"https://codeload.github.com/JosepMariaBlasco/rexx-parser/tar.gz/{PARSER_REF}",
        "7b6c0a8e0a78beed1eee6c7ecb52b3407120a1200741751e3766427b877ee8ae",
    ),
}
FORUM_OUTPUT_SHA = "74f353396eeb845cf9ad518871f64274a258e72c6ee7409bed2ad1cd733f7e64"
SHIPMENT_OUTPUT_SHA = "95748a5f9a4e93a0a8d2ae68a1b2fa4bda7496a003402e360b6aff1be97ceee5"
MQZOS_OUTPUT_SHA = "2507384ae6bdd5ed1dff1f1dd44de39666d9e7c0008cf0cf1bbc8e836ad44418"
PARSER_SHA = "f981639bf52c0346e9ea3ebb9976643bb3a767a06e05cdabb2bbbb4f23c1023e"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def file_sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def require(ok, message):
    if not ok:
        raise ValueError(message)


def prepare(cache, output, cases, fetch, oracle=None):
    needed = set()
    if "svg" in cases or "parser" in cases:
        needed.add("ebnf2svg.rex")
    if "svg" in cases or "wordcount" in cases:
        needed.add("utilityclasses.ebnf")
    if "wordcount" in cases:
        needed.add("wordcount.rex")
    if "parser" in cases:
        needed.add("parser.tgz")
    if "mqzos" in cases:
        needed.add("mqzos.rexx")
    paths = {}
    if fetch and needed:
        cache.mkdir(parents=True, exist_ok=True)
    for name in sorted(needed):
        url, digest = ASSETS[name]
        path = cache / name
        if not path.exists():
            require(fetch, f"Missing {path}; populate the cache or pass --fetch")
            data = subprocess.check_output(
                ["curl", "-fsSL", "--retry", "2", "--max-time", "90", url]
            )
            require(sha(data) == digest, f"{name}: downloaded SHA-256 mismatch")
            with path.open("xb") as f:
                f.write(data)
        require(file_sha(path) == digest, f"{path}: SHA-256 mismatch")
        paths[name] = path
    if "wordcount" in cases:
        paths["words"] = output / "words.txt"
        paths["words"].write_bytes(paths["utilityclasses.ebnf"].read_bytes() * 64)
    if "parser" in cases:
        with tarfile.open(paths["parser.tgz"]) as tar:
            tar.extractall(output, filter="data")
        paths["parser"] = output / f"rexx-parser-{PARSER_REF}/bin/rxcheck.rex"
        require(file_sha(paths["parser"]) == PARSER_SHA, "rxcheck.rex: SHA-256 mismatch")
    if "cps" in cases:
        paths["cps"] = ROOT / "bench/rexxcps/rexxcps.rex"
    if "mqzos" in cases:
        paths["mqdefs"] = output / "mq-defs.in"
        paths["mqdefs"].write_bytes((
            " CSQM408I )MQBENCH header\n"
            + "".join(
                f" QUEUE(Q{i:06d})\n DESCR(Queue number {i:06d})\n"
                " MAXDEPTH(1000)\n DEFPSIST(YES)\n CSQ9022I END\n"
                for i in range(1, 4097)
            )
        ).encode("ascii"))
    if "shipment-rollup" in cases:
        paths["shipment-rollup"] = ROOT / "bench/data-intensive/shipment-rollup.rex"
        paths["shipment-generator"] = ROOT / "bench/data-intensive/generate-shipments.rex"
        directory = output / "shipment-data"
        paths["shipments"] = directory / "shipments.tbl"
        generate_fixture(oracle, [paths["shipment-generator"], "150000", paths["shipments"]], directory)
        require(
            file_sha(paths["shipments"]) == "e828cdf0cb3a911429ae52c512180eb55c7208e3dfd2026a47e86acdfd5d0eb9",
            "shipment fixture SHA-256 mismatch",
        )
    if "forum-rank" in cases:
        paths["forum-rank"] = ROOT / "bench/data-intensive/forum-rank.rex"
        paths["forum-generator"] = ROOT / "bench/data-intensive/generate-forum.rex"
        directory = output / "forum-data"
        generate_fixture(oracle, [paths["forum-generator"], "12000", "300", "240000", directory], directory)
        for name, digest in {
            "people.tbl": "d8968f1b42462da3feabebe4f9699b1461aa3d269120dd4921c69483c2f031af",
            "forums.tbl": "c17b398f7e197b8f0ed068acfa2568b0d8181c7f8a14ad02d59ebdb05a90b12f",
            "memberships.tbl": "c09a2a19b18b2a977e4ee44b786ce7f08ebcaf5dd489ad7b6c739de2cf4de938",
            "posts.tbl": "2c8492b4191e1373dd664625250418a26a8e0c81bc9be24ced58cbeae92b1c3f",
        }.items():
            path = directory / name
            require(file_sha(path) == digest, f"{path}: generated SHA-256 mismatch")
            paths[f"forum-{name}"] = path
    for case in cases:
        if case in LOCAL_CASES:
            filename, _ = LOCAL_CASES[case]
            paths[case] = ROOT / filename
    return paths


def normalized_output(case, result, run_dir):
    if case == "cps":
        rate = re.search(rb"^\s*Performance:\s*(\d+)", result, re.M)
        require(
            rate and int(rate[1]) > 0 and b"Averaged:" in result
            and b"Failed" not in result and b"NoValue" not in result,
            f"{run_dir}: invalid REXXCPS result",
        )
        return b"\n".join(
            line for line in result.splitlines()
            if not re.match(rb"^\s*(Performance:|REXX version is:)", line)
        ), int(rate[1])
    if case == "parser":
        require(result == b"No errors found.\n", f"{run_dir}: invalid parser result")
    if case == "wordcount":
        lines = result.splitlines()
        require(
            len(lines) >= 5 and lines[0] == b"We found 352 different words"
            and re.fullmatch(rb" +datetime +1 +4928", lines[3])
            and re.fullmatch(rb"[0-9]+(?:\.[0-9]+)? seconds elapsed", lines[-1]),
            f"{run_dir}: invalid word frequency result",
        )
        result = b"\n".join(lines[:-1]) + b"\n"
    if case == "mqzos":
        require(
            result == b"Reading file: defs.in\noutput file: defs.out\n"
            b"Found queue manager name:)MQBENCH\n",
            f"{run_dir}: invalid mqzos result",
        )
    if case == "forum-rank":
        require(sha(result) == FORUM_OUTPUT_SHA, f"{run_dir}: invalid forum ranking")
    if case == "shipment-rollup":
        require(sha(result) == SHIPMENT_OUTPUT_SHA, f"{run_dir}: invalid shipment rollup")
    if case in LOCAL_CASES:
        _, expected = LOCAL_CASES[case]
        require(result == expected, f"{run_dir}: invalid {case} result")
    return result, None


def terminate(process):
    try:
        os.killpg(process.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass


def stop_api_daemons(api_dir, variable):
    """Stop only rxapi processes started with this run's private directory."""
    marker = os.fsencode(f"{variable}={api_dir}")
    start = time.monotonic()
    while True:
        elapsed = time.monotonic() - start
        found = False
        for proc in Path("/proc").iterdir():
            if not proc.name.isdecimal():
                continue
            try:
                if (proc / "comm").read_bytes() != b"rxapi\n":
                    continue
                # Pin the process before reading its environment and signaling it,
                # so a reused PID cannot redirect the signal to an unrelated task.
                fd = os.pidfd_open(int(proc.name))
                try:
                    if ((proc / "comm").read_bytes() == b"rxapi\n"
                            and marker in (proc / "environ").read_bytes().split(b"\0")):
                        found = True
                        sig = signal.SIGTERM if elapsed < 1 else signal.SIGKILL
                        signal.pidfd_send_signal(fd, sig)
                finally:
                    os.close(fd)
            except (FileNotFoundError, ProcessLookupError, PermissionError):
                # /proc may hide unrelated processes, or a helper may have exited.
                continue
        if not found:
            return
        require(elapsed < 5, f"rxapi did not stop for {api_dir}")
        time.sleep(0.05)


def run_environment(binary, run_dir):
    run_dir.mkdir(mode=0o700)
    (run_dir / "tmp").mkdir(mode=0o700)
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("REXX_", "VALGRIND_", "LD_", "RXQUEUE"))
           and k not in ("XDG_RUNTIME_DIR", "RXAPISESSION")}
    env.update(
        LC_ALL="C",
        TMPDIR=str(run_dir / "tmp"),
        REXX_HASH_SEED="1",
        LD_LIBRARY_PATH=f"{binary.parent}:{binary.parent.parent / 'lib'}",
        PATH=f"{binary.parent}:{os.defpath}",
    )
    return env


def generate_fixture(oracle, args, run_dir):
    require(oracle is not None, "generated fixtures need an ooRexx executable")
    env = run_environment(oracle, run_dir)
    status, _, _ = run_private(oracle, args, run_dir, env, 120, "oracle")
    require(status == 0 and not (run_dir / "stderr").stat().st_size,
            f"{run_dir}: fixture generation failed; see stdout and stderr")


def run(binary, case, paths, run_dir, regex_class, timeout, arm):
    env = run_environment(binary, run_dir)
    if case == "cps":
        args = [paths["cps"]]
    elif case == "svg":
        (run_dir / "svg").mkdir()
        args = [paths["ebnf2svg.rex"], "--out", "svg", paths["utilityclasses.ebnf"]]
    elif case == "wordcount":
        args = [paths["wordcount.rex"], f"{paths['words']},10"]
    elif case == "mqzos":
        (run_dir / "defs.in").write_bytes(paths["mqdefs"].read_bytes())
        args = [paths["mqzos.rexx"], "defs.in", "defs.out"]
    elif case == "shipment-rollup":
        args = [paths[case], paths["shipments"]]
    elif case == "forum-rank":
        args = [paths[case], "32", "20", paths["forum-posts.tbl"].parent]
    elif case in LOCAL_CASES:
        args = [paths[case]]
    else:
        (run_dir / "rxregexp.cls").write_bytes(regex_class.read_bytes())
        env["REXX_PATH"] = f"{run_dir}:{paths['parser'].parent}"
        env["PATH"] = f"{env['REXX_PATH']}:{env['PATH']}"
        args = [paths["parser"], paths["ebnf2svg.rex"]]

    returncode, usage, wall = run_private(binary, args, run_dir, env, timeout, arm)
    require(returncode == 0 and not (run_dir / "stderr").stat().st_size,
            f"{run_dir}: exit {returncode} or nonempty stderr")
    stdout = (run_dir / "stdout").read_bytes().replace(os.fsencode(run_dir), b"<RUN>")
    stdout, rate = normalized_output(case, stdout, run_dir)
    svg = sorted((run_dir / "svg").glob("*.svg"))
    if case == "svg":
        require(len(svg) == 346, f"{run_dir}: expected 346 SVG files, got {len(svg)}")
    outputs = [(p.name, file_sha(p)) for p in svg]
    if case == "mqzos":
        output_digest = file_sha(run_dir / "defs.out")
        require(output_digest == MQZOS_OUTPUT_SHA, f"{run_dir}: unexpected normalized MQ file")
        outputs.append(("defs.out", output_digest))
    digest = sha(json.dumps([sha(stdout), outputs]).encode())
    return {
        "cpu_s": usage.ru_utime + usage.ru_stime, "wall_s": wall,
        "peak_rss_kib": usage.ru_maxrss, "rexxcps": rate, "output_sha256": digest,
    }


def run_private(binary, args, run_dir, env, timeout, arm):
    variable = "XDG_RUNTIME_DIR" if arm == "oracle" else "REXX_API_DIR"
    # Keep the Unix socket path short regardless of the output directory's depth.
    with tempfile.TemporaryDirectory(dir="/tmp", prefix="rexx-parity-") as api_dir:
        env[variable] = api_dir
        try:
            return run_measured(binary, args, run_dir, env, timeout)
        finally:
            stop_api_daemons(api_dir, variable)


def run_measured(binary, args, run_dir, env, timeout):
    start = time.monotonic()
    with (run_dir / "stdout").open("wb") as out, (run_dir / "stderr").open("wb") as err:
        process = subprocess.Popen(
            ["prlimit", f"--as={CAP}", "--", binary, *args],
            cwd=run_dir, env=env, stdout=out, stderr=err, start_new_session=True,
        )
        watchdog = threading.Timer(timeout, terminate, (process,))
        watchdog.start()
        try:
            _, status, usage = os.wait4(process.pid, 0)
            wall = time.monotonic() - start
        except BaseException:
            terminate(process)
            process.wait()
            raise
        finally:
            watchdog.cancel()
            watchdog.join()
            # Only same-group children; the private service cleanup handles detached rxapi.
            terminate(process)
        process.returncode = os.waitstatus_to_exitcode(status)
    return process.returncode, usage, wall


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--oracle", type=Path, required=True, help="ooRexx release executable")
    cli.add_argument("--candidate", type=Path, required=True, help="Correxxt release executable")
    cli.add_argument("--inputs", type=Path, required=True, help="cache for the pinned downloads")
    cli.add_argument("--output", type=Path, required=True, help="new directory for raw results")
    cli.add_argument("--fetch", action="store_true", help="download missing inputs; otherwise offline")
    cli.add_argument("--case", choices=CASES, action="append", help="repeatable; default is the original four workloads")
    cli.add_argument("--reps", type=int, default=6)
    cli.add_argument("--timeout", type=int, default=120, help="seconds per process")
    args = cli.parse_args()
    if sys.platform != "linux" or args.reps < 1 or args.timeout < 1:
        cli.error("Linux, positive reps and a positive timeout are required")
    # Fail before starting an interpreter on kernels without Linux pidfds.
    os.close(os.pidfd_open(os.getpid()))
    cases = tuple(dict.fromkeys(args.case or DEFAULT_CASES))
    binaries = {"oracle": args.oracle.absolute(), "candidate": args.candidate.absolute()}
    for binary in binaries.values():
        require(binary.is_file() and os.access(binary, os.X_OK), f"Not executable: {binary}")
    classes = {
        "oracle": binaries["oracle"].parent / "rxregexp.cls",
        "candidate": ROOT / "src/correxxt/packages/rxregexp.cls",
    }
    output = args.output.resolve()
    output.mkdir()
    paths = prepare(args.inputs.resolve(), output, cases, args.fetch, binaries["oracle"])
    (output / "inputs.json").write_text(json.dumps(
        {name: file_sha(path) for name, path in paths.items()}, indent=2) + "\n")
    binaries_metadata = {}
    for arm, path in binaries.items():
        linked = set()
        for directory in (path.parent, path.parent.parent / "lib"):
            linked.update(p.resolve() for p in directory.glob("librexx*.so*") if p.is_file())
            linked.update(p.resolve() for p in directory.glob("librxregexp*.so*") if p.is_file())
        if "parser" in cases:
            linked.add(classes[arm])
        binaries_metadata[arm] = {
            "path": str(path), "sha256": file_sha(path),
            "libraries": {str(p): file_sha(p) for p in sorted(linked)},
        }
    (output / "binaries.json").write_text(json.dumps(binaries_metadata, indent=2) + "\n")
    ratios = {case: [] for case in cases}
    arms = tuple(binaries)
    with (output / "runs.jsonl").open("w") as report:
        for i in range(args.reps):
            for j in range(len(cases)):
                case = cases[(i + j) % len(cases)]
                pair = {}
                for arm in (arms if i % 2 == 0 else reversed(arms)):
                    pair[arm] = run(
                        binaries[arm], case, paths, output / f"{i + 1}-{case}-{arm}",
                        classes[arm], args.timeout, arm,
                    )
                    print(json.dumps({"case": case, "rep": i + 1, "arm": arm, **pair[arm]}),
                          file=report, flush=True)
                require(pair["oracle"]["output_sha256"] == pair["candidate"]["output_sha256"],
                        f"{case} repetition {i + 1}: output mismatch (see {output})")
                ratios[case].append(pair["candidate"]["cpu_s"] / pair["oracle"]["cpu_s"])
    for case, samples in ratios.items():
        print(f"{case}: candidate/oracle CPU {median(samples):.3f}x "
              f"(range {min(samples):.3f}–{max(samples):.3f}, {len(samples)} pairs)")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError, tarfile.TarError) as exc:
        sys.exit(str(exc))
