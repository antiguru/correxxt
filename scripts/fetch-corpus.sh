#!/bin/bash
# Fetches the real-program corpus into third_party/corpus/, checked against pinned
# sha256 hashes. Nothing fetched is committed: PPWizard's licence allows distributing its archive
# only in full. CI runs only the Sparrac group.
set -eu
cd "$(dirname "$0")/.."
dir=third_party/corpus
case ${1:-all} in
    all | --legacy | --sparrac) selection=${1:-all} ;;
    *) echo "usage: $0 [--legacy | --sparrac]" >&2; exit 2 ;;
esac
PPWIZARD_URL=http://dennisbareis.com/zips_fw/ppwall.zip
PPWIZARD_SHA256=c538b4d899a88f612c108470f91fd6aee82d7e3d335b0332f75b3055a031ec8c
PPWIZARD_REX_SHA256=d6853c2959ab8d75e778b3419ab701fe576f65f7d6ee4ef07b6ad1906b88b235
PARSER_COMMIT=33cf252de3a7ca99b0dbe89a8fe2adb81c9c824b
PARSER_URL=https://github.com/JosepMariaBlasco/rexx-parser/archive/$PARSER_COMMIT.tar.gz
PARSER_SHA256=7b6c0a8e0a78beed1eee6c7ecb52b3407120a1200741751e3766427b877ee8ae

fetch() { # URL SHA256 FILE
    [ -f "$3" ] || curl -sSfL -o "$3.part" "$1"
    [ -f "$3" ] || mv "$3.part" "$3"
    echo "$2  $3" | sha256sum -c --quiet
}

# Before the corpus moved here it was fetched into corpus/ at the root, which now holds the
# checked-in corpus. A fetched tree left there would be added with it, and PPWizard may not be
# distributed in part.
for old in corpus/ppwizard corpus/ppwizard.part corpus/rexx-parser corpus/rexx-parser.part \
    corpus/downloads; do
    if [ -e "$old" ]; then
        echo "$old is left from an earlier fetch: move it into $dir/ or delete it" >&2
        exit 1
    fi
done

mkdir -p $dir/downloads
if [ "$selection" != --legacy ]; then
    while read -r repo revision hash; do
        archive=$dir/downloads/$repo-$revision.tar.gz
        fetch "https://github.com/sparrac/$repo/archive/$revision.tar.gz" "$hash" "$archive"
        unpack=$dir/$repo-$revision
        if [ ! -d "$unpack" ]; then
            mkdir "$unpack.part"
            tar -xzf "$archive" -C "$unpack.part" --strip-components=1
            if [ "$repo" = oorexx-gnuplot ]; then
                # Gnuplot reads from the FIFO; the Rexx session must open the writing end.
                # Remove this adaptation when the upstream fix is in the pinned revision.
                file=$unpack.part/GnuplotSession.rex
                [ "$(grep -Fc 'self~stream~open("read")' "$file")" = 1 ]
                sed 's/self~stream~open("read")/self~stream~open("write")/' "$file" > "$file.fixed"
                mv "$file.fixed" "$file"
            fi
            mv "$unpack.part" "$unpack"
        fi
    done < scripts/sparrac-corpus.tsv
    echo "Sparrac corpus is ready"
fi
[ "$selection" != --sparrac ] || exit 0

fetch "$PPWIZARD_URL" "$PPWIZARD_SHA256" $dir/downloads/ppwall.zip
fetch "$PARSER_URL" "$PARSER_SHA256" $dir/downloads/rexx-parser.tar.gz

if [ ! -d $dir/ppwizard ]; then
    mkdir $dir/ppwizard.part
    unzip -q $dir/downloads/ppwall.zip -d $dir/ppwizard.part
    echo "$PPWIZARD_REX_SHA256  $dir/ppwizard.part/ppwizard.rex" | sha256sum -c --quiet
    # The licence allows modifying the code. PPWizard's interpreter detection takes ooRexx for
    # OS/2: these two one-word changes make it treat
    # Linux as UNIX and read the environment through ooRexx's selector.
    LC_ALL=C sed \
        -e 's/^if RexSystemOpSys="BEOS" then/if RexSystemOpSys="BEOS" | RexSystemOpSys="LINUX" | RexSystemOpSys="AIX" | RexSystemOpSys="DARWIN" then/' \
        -e "s/^RexEnvVarPool='OS2ENVIRONMENT'/RexEnvVarPool='ENVIRONMENT'/" \
        $dir/ppwizard.part/ppwizard.rex >$dir/ppwizard.part/ppwizard-oorexx.rex
    [ "$(LC_ALL=C grep -ac 'RexSystemOpSys="LINUX"\|^RexEnvVarPool=.ENVIRONMENT.' \
        $dir/ppwizard.part/ppwizard-oorexx.rex)" = 2 ]
    mv $dir/ppwizard.part $dir/ppwizard
fi

if [ ! -d $dir/rexx-parser ]; then
    mkdir $dir/rexx-parser.part
    tar -xzf $dir/downloads/rexx-parser.tar.gz -C $dir/rexx-parser.part --strip-components=1
    mv $dir/rexx-parser.part $dir/rexx-parser
fi
echo "$dir/ppwizard and $dir/rexx-parser are ready"
