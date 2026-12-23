# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0](https://github.com/antiguru/correxxt/releases/tag/v0.1.0) - YYYY-MM-DD

The first release of correxxt, a Rust implementation of the ooRexx language.

### What it is

- An interpreter for ooRexx programs (`rexx`), with the compiler `rexxc`, the IR printer `rexx-ir`, the `rxapi` service and its `rxqueue` and `rxsubcom` clients.
- Correxxt aims to match program output and exit status from the pinned ooRexx revision (SVN r14230), except where the specification documents a Deviation or leaves behavior unspecified. The Linux x86-64 conformance report records the tested scope, exclusions and mismatches. Untested behavior may differ.
- It keeps ooRexx's dynamic object model and replaces the execution model. It uses a register IR, stackless activities under a scheduler, and value representations a program cannot observe.
- `librexx` and `librexxapi` provide ooRexx's C API. Extensions built against the headers in `include/` load through the `librexx.so.4` and `librexxapi.so.4` names on Linux (`librexx.4.dylib` and `librexxapi.4.dylib` on macOS, `rexx.dll` and `rexxapi.dll` on Windows).
- The `correxxt` crate embeds the interpreter in Rust programs.
- It ships its own `json.cls`, `yaml.cls`, `csvStream.cls`, `dateparser.cls`, `checksum.cls` and `logicalwrapper.cls`, and its own `hostemu` library, not ooRexx's. The specification's Packages and hostemu chapters list where they differ from ooRexx's.

### Platforms

- Supported platforms are the ones CI tests: Linux on x86-64 and 32-bit x86, macOS 15 on Apple silicon, and Windows x64. They are tested to different depths; the user guide's Known limits says how.
- The release has an archive for each platform, a Debian package for amd64 with its debug symbols package, and SHA-256 sums for all of them.
- The Windows archive has `rexx`, `rxapi`, `rxqueue` and `rxsubcom` with the two DLLs and their import libraries. `rexxc` and `rexx-ir` are not included there.
- The Linux archives and the Debian package are built on Ubuntu 24.04 and need glibc 2.39 at most, so they run on Ubuntu 24.04 and newer and on Debian 13. Older systems, such as Debian 12, are not supported.

### Before moving from ooRexx

- Read the user guide's section "Differences to check when moving from ooRexx", and the deviation list. The differences include hash collections iterating in insertion order, instances following later changes to their class, and one `.environment` per interpreter instance.
- Check error codes and subcodes, not message text: the text can differ.
- These ooRexx packages are not included: the ooSockets extension (`oosockets.cls`, which only a nightly build with `--features correxxt/nightly` includes), `rxftp.cls`, `parser.cls` and `ncurses.cls`. A program that requires one of them finds it only when a copy is on the search path.
- Compiled images are not promised to work across releases. Keep the source.

### Compatibility from here

What later releases keep stable is in the user guide's "What stays the same between releases". It covers the behaviour the specification states, the C API, the public Rust API, and the command line and documented environment variables. Before 1.0, a minor version bump may break any of these.
