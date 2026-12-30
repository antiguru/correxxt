#!/bin/bash
# Fetches the unmodified test inputs. --standalone skips the oracle build.
set -eu
if [ "$#" -ne 0 ] && { [ "$#" -ne 1 ] || [ "$1" != --standalone ]; }; then
    echo "usage: setup-third-party.sh [--standalone]" >&2
    exit 2
fi
cd "$(dirname "$0")/.."
# Commits of the 5.3.0 branches of ooRexx's GitHub mirrors, and the SVN revisions they stand for.
OOTEST_REVISION=14477
OOTEST_COMMIT=14a585807bf111dc0dd5da1d6627b94aa12b2c27
OODOCS_REVISION=14435
OODOCS_COMMIT=0a9c0257de3eb2846dc41215c27a50065559fc72

# clone DIR REPOSITORY COMMIT REVISION [SUBDIRECTORY ...]
# Brings DIR to COMMIT, without history. COMMIT has to be SVN revision REVISION of the 5.3.0
# branch. Stops rather than move a DIR that has local changes. With subdirectories, only those are
# checked out, beside the ones that DIR has already.
clone() {
    local dir=$1 repository=$2 url=https://github.com/ooRexx/$2 commit=$3 revision=$4 head
    shift 4
    # Another worktree's checkout, which is not this one's to move.
    [ ! -L "$dir" ] || return 0
    if [ -e "$dir" ] && [ ! -e "$dir/.git" ]; then
        echo "Move $dir aside before running setup. It is not a git checkout." >&2
        exit 1
    fi
    if [ ! -e "$dir" ]; then
        git init -q "$dir"
        git -C "$dir" remote add origin "$url"
        if [ "$#" -ne 0 ]; then
            # Fetch a file's contents only when it is checked out.
            git -C "$dir" config remote.origin.promisor true
            git -C "$dir" config remote.origin.partialclonefilter blob:none
            git -C "$dir" sparse-checkout set --cone
        fi
    fi
    if ! GIT_NO_LAZY_FETCH=1 git -C "$dir" cat-file -e "$commit^{commit}" 2>/dev/null; then
        git -C "$dir" fetch -q --depth 1 origin "$commit"
    fi
    # A new clone has no HEAD yet.
    if head=$(git -C "$dir" rev-parse -q --verify HEAD) && [ "$head" != "$commit" ] &&
        [ -n "$(git -C "$dir" status --porcelain)" ]; then
        echo "Move $dir aside before running setup. It has local changes, and the pin has moved." >&2
        exit 1
    fi
    git -C "$dir" -c advice.detachedHead=false checkout -q "$commit"
    [ "$#" -eq 0 ] || git -C "$dir" sparse-checkout add "$@"
    if ! git -C "$dir" log -1 --format=%B |
        grep -q "^git-svn-id: .*/$repository/branches/5\.3\.0/trunk@$revision "; then
        echo "Commit $commit of $url is not SVN revision $revision of the 5.3.0 branch." >&2
        exit 1
    fi
}

books=(rexxref)
if [ "$#" -eq 0 ]; then
    if [ -e build ] && [ ! -L build ]; then
        echo "Move the existing build path aside before running setup so it can link build to third_party/oracle." >&2
        exit 1
    fi
    git submodule update --init third_party/ooRexx
    # The compile date is observable through .RexxInfo and PARSE VERSION.
    export SOURCE_DATE_EPOCH=1785412800
    cmake -S third_party/ooRexx -B third_party/oracle \
        -DCMAKE_POLICY_VERSION_MINIMUM=3.5 -DCMAKE_BUILD_TYPE=Release
    cmake --build third_party/oracle -j"${JOBS:-4}"
    ln -sfn third_party/oracle build
    # The other books the spec is read against.
    books+=(rexxpg rexxapi rexxextensions rxmath rxsock unixextensions orxncurses)
fi
clone ootest test "$OOTEST_COMMIT" "$OOTEST_REVISION"
clone oodocs docs "$OODOCS_COMMIT" "$OODOCS_REVISION" "${books[@]}"
