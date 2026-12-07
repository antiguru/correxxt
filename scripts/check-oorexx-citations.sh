#!/bin/sh
# Fails when a tracked file of the workspace (src/, corpus/, bench/,
# ci/tsan.supp, the Python and Rexx tooling in scripts/, and the root Cargo
# and tool configuration) cites a source file
# of ooRexx: a C++ or Rexx class-library file name such as `Setup.cpp`,
# `ClassClass.hpp` or `CoreClasses.orx`. interrexx's text states behaviour; it
# does not point into the implementation it was checked against. State what the
# oracle does, or the spec rule that requires it, instead.
#
# Not flagged:
#   * names of files this repository tracks itself (its own C++ probe sources);
#   * the files in ALLOW below. They read ooRexx's sources in the upstream
#     tier of the tests, in `interrexx-upstream` (the checked-in tables) or in
#     `rexx-extract-docs` (`DirectiveParser.cpp`), or carry a file name as a
#     literal string or in recorded or derived data. No build script reads an
#     ooRexx source. Do not add to the list.
#
# The patterns are plain regular expressions over file contents. Submodules are
# not searched.
set -eu
cd "$(git rev-parse --show-toplevel)"

# One path (or path prefix ending in /) per line.
ALLOW='
corpus/docs/directive-options.txt
corpus/refusal-sites.tsv
corpus/lang/method_introspection.rex
corpus/lang/package_rexx.rex
src/parse/tests/sourceline_oracle/method_introspection.txt
src/parse/tests/sourceline_oracle/package_rexx.txt
src/classes/tests/
src/upstream/src/main.rs
src/extract/src/docs.rs
src/extract/src/docs/directives.rs
src/api/tests/
src/interrexx/tests/
src/interrexx/src/builtin/tests.rs
src/interrexx/src/parse_template/tests.rs
'

scope="src corpus bench ci/tsan.supp scripts/*.py scripts/*.rex scripts/conformance_summary_tests.sh .cargo .config Cargo.toml Cargo.lock clippy.toml deny.toml rust-toolchain.toml"
own=$(git ls-files -- $scope | sed -n 's/.*\.\(cpp\|hpp\|orx\)$/&/p' | sed 's|.*/||' | sort -u)
export OWN="$own" ALLOW
found=$(git ls-files -z -- $scope | perl -0 -ne '
  chomp;
  BEGIN {
    %own = map { $_ => 1 } split /\n/, $ENV{OWN};
    @allow = grep { length } split /\n/, $ENV{ALLOW};
  }
  next unless -f $_ && -T $_;
  my $path = $_;
  for my $a (@allow) {
    next LINE if $a eq $path || ($a =~ m{/$} && index($path, $a) == 0);
  }
  open my $f, "<", $path or die "$path: $!";
  local $/ = "\n";
  while (my $line = <$f>) {
    while ($line =~ /([A-Za-z_][A-Za-z0-9_]*\.(?:cpp|hpp|orx))\b/g) {
      next if $own{$1};
      chomp(my $text = $line);
      print "$path:$.: $text\n";
      last;
    }
  }
  close $f;
  LINE:
')
if [ -n "$found" ]; then
  echo "These lines cite a source file of ooRexx; state the behaviour instead:" >&2
  echo "$found" >&2
  exit 1
fi
