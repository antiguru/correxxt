#!/bin/sh
# Fails when a tracked text file names the licence of ooRexx, by its name or
# by its abbreviation. correxxt is MIT OR Apache-2.0 and is written in its own
# words, so no file of it may carry or mention that licence. The exceptions are
# the REXXCPS benchmark, which is under that licence, and NOTICE, which says so.
# Submodules are not searched.
#
# The pattern is split so that this script does not match itself.
set -eu
cd "$(git rev-parse --show-toplevel)"
found=$(git ls-files -z -- . | perl -0 -ne '
  chomp;
  next if m{^(?:NOTICE|bench/rexxcps/(?:LICENSE-[C]PL|README\.md|rexxcps\.rex))$};
  next unless -f $_ && -T $_;
  open my $f, "<", $_ or die "$_: $!";
  local $/;
  my $text = <$f>;
  print "$_\n" if $text =~ /\bC[P]L\b|Common\s+Public\s+License/i;
')
if [ -n "$found" ]; then
  echo "These files name the ooRexx licence:" >&2
  echo "$found" >&2
  exit 1
fi
