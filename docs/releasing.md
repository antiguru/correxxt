# Releasing

A release is one `vX.Y.Z` tag and one GitHub release, and every crate shares the workspace version.
On every push to `main`, `release-plz.yml` runs release-plz, which keeps a release pull request open
with the next version and the changelog. It publishes the crates only when the commit on `main` is
that pull request merged (`release_always = false` in `release-plz.toml`). `release.yml` then builds
the binaries and attaches them to the GitHub release. That release stays a draft until the owner
publishes it, which is the last of the steps below.

## Make a release

1. **Check the version and `CHANGELOG.md` in the release pull request.** The version is a proposal.
   release-plz reads only the crates' API and the commits under their directories, so a change of
   behaviour recorded only in `spec/` or the user guide needs both edited by hand.
   Where the version changed, also bring `fuzz/Cargo.lock` up to date on that branch with
   `cargo metadata --format-version 1 --manifest-path fuzz/Cargo.toml > /dev/null`. It records the
   version of each of our crates that the fuzz targets use, release-plz updates only the workspace's
   lock file, and the `clippy` job fails where this one is out of date. Push to `main` only once the
   release is merged: after a commit of yours on the release branch, a push makes release-plz close
   the pull request and open another.
2. **Start the required checks.** release-plz opens the pull request with `GITHUB_TOKEN`, whose
   events start no workflows. Run `test.yml` on its branch from the Actions tab, or close and reopen
   the pull request.
3. **Merge it.** release-plz publishes the crates, makes the tag and a draft release, and
   `release-plz.yml` starts `release.yml`.
4. **If you want [recorded builds](#recorded-builds), start them now**, while the release is a
   draft.
5. **Wait for the job "Attach to the release".** With recorded builds, wait for the one of the run
   you started by hand.
6. **Publish the draft.** Immutable releases are on for this repository, so a published release
   takes no more assets.

Before you claim macOS browser-install support, [test a download](#test-a-macos-download).

## What a release holds

`release.yml` builds these files:

* An archive for each supported platform: Linux on x86-64 and 32-bit x86, macOS 15 on Apple silicon,
  and Windows x64. `scripts/stage-release.sh` packs those for Linux and macOS.
* The Debian packages: runtime, development (`correxxt-dev`) and debug symbols.
* `SHA256SUMS` over all of them.

The Linux builds run on Ubuntu 24.04, older than CI's 26.04, so that they need glibc 2.39 at most,
the floor the user guide gives. `scripts/check-glibc-floor.sh` fails the build if they need more.
The `spec` job runs the specification's examples with the x86-64 archive's `rexx`.

### Third-party notices

Every archive and the Debian package hold `THIRD-PARTY-NOTICES.txt`, which
`scripts/third_party_notices.py` writes during the build. It names the crates that `Cargo.lock`
resolves for the shipped packages on that platform, with the licence, copyright and notice files
each crate's package holds. It adds the standard library's copyright file from the toolchain that
built it. The file is never committed, so it cannot fall behind `Cargo.lock`. When you add a release
package to the build command, add it to `PACKAGES` in that script too.

## How the release workflow starts

What `release.yml` does depends on what starts it:

| Started by | What it does |
|---|---|
| `release-plz.yml`, once it has made a release | builds, and attaches the assets to the draft |
| a tag pushed by a person | the same, and makes a draft release when the tag has none |
| hand, for an existing tag | replaces that tag's assets while its release is a draft; stops before building anything when the release is published |
| hand, with no tag | a dry run of the chosen branch |
| a pull request that changes the workflow, its scripts, the release-plz setup or a manifest that shapes the builds | a dry run, without a tag or a release |

The manifests are the workspace's and those of `src/correxxt`, `src/capi` and `src/capi-rxapi`.
release-plz's own tag starts no workflow, which is why `release-plz.yml` calls this one. It makes
its release as a draft (`git_release_draft`), because only a draft takes assets. Only a run by hand
replaces assets: the run that the tag itself starts fails at "Attach to the release" when the draft
has assets already. That difference matters for recorded builds.

## Recorded builds

Releases are ordinary builds. Laying them out by a recorded run (profile-guided optimization) is
opt-in. To make such builds, run `release.yml` by hand for the tag, with `recorded` ticked, while
its release is a draft. `scripts/record-profile.sh` then builds the interpreter with counters and
runs the programs of `bench/programs` with it, and the build after it inlines and places code by
those counts. A job that can't record, or whose build doesn't match the recording, fails.

Publish the release once **that** run's "Attach to the release" job has passed. The run that the tag
itself starts may end first, and its ordinary builds are then replaced. Or it ends last, and it then
fails and leaves the recorded ones.

Recorded builds win speed: most benchmarks take 5 to 25% less time, `rexxcps` 15% (Linux x86-64).
Work of a kind that no recorded program does can get slower, so add a program for it. They cost
about twice the time for each build job, and the exact rebuild. Two ordinary builds of a commit in
one directory are the same with `SOURCE_DATE_EPOCH` set. The counts differ a little from run to run,
so a recorded build comes out the same only with the same recording, which the workflow doesn't
keep.

### On your machine

You can record and build locally. Run the last two commands with the same packages and environment.
The script's header says why, and how `--check` tells that the build matched.

```sh
rustup component add llvm-tools
scripts/record-profile.sh target/recorded.profdata -p correxxt -p correxxt-capi
RUSTFLAGS="-Cprofile-use=$PWD/target/recorded.profdata" cargo build --release --locked -p correxxt -p correxxt-capi --lib --bins
```

Compare benchmarks on ordinary builds, which don't change with what was recorded.

### After a change to the recording

A pull request's dry run makes ordinary builds. After a change to `scripts/record-profile.sh` or to
how the workflow uses it, run the workflow by hand on the branch, with no tag and with `recorded`.

## Test a macOS download

Do this before claiming macOS browser-install support. The CI acceptance job does not cover it: it
downloads an Actions artifact, not a quarantined browser download.

1. On Apple silicon, download the final tagged archive and `SHA256SUMS` through a browser.
2. Verify the archive and extract it.
3. Test the [download quickstart](downloads.md#linux-and-macos-archives), including the documented
   per-executable approval path if Gatekeeper refuses an unsigned or unnotarized executable.

Do not remove quarantine marks or disable Gatekeeper.

## Crates

### Publishing to crates.io

Publishing uses crates.io trusted publishing: the workflow holds no registry token. Trusted
publishing cannot create a crate. So a new publishable crate needs its name published by hand first,
and a trusted publisher entry on crates.io naming this repository and `release-plz.yml`.
The new `correxxt-abi` crate needs this setup before the first release that includes it;
its version must be available before `correxxt-api` and `correxxt-capi-rxapi`.

### What each crate must hold

crates.io publishes each crate on its own, without the files of the root. Every crate without
`publish = false` must therefore build from its packaged tarball:

* It reads no file from outside its directory.
* A dev-dependency on a crate that depends on it is path-only, without a version, so packaging drops
  it.

Each of these crates also holds `LICENSE-MIT`, `LICENSE-APACHE` and a `NOTICE` of its own:

* The two licences are symbolic links to the root's, and packaging puts the texts in their place.
  Publish from Linux, as `release-plz.yml` does, since a Windows checkout can hold the path of a
  link in place of the text.
* Code or data adapted from elsewhere is named in the crate's `NOTICE` and in the root's, with the
  licence text it needs under `third-party/` in the crate.

The `packaged crates build` CI job checks both, without the `third_party/` submodule:

```sh
cargo publish --workspace --dry-run
python3 scripts/crate_licences.py
```

The second builds the packages and fails when one lacks a file, holds a licence that isn't the
root's text, or has a `NOTICE` that names a path the package doesn't hold.
