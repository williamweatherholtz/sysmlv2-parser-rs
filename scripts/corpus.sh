#!/bin/sh
# Fetch the official SysML v2 release corpus at the pinned commit into target/corpus.
# The corpus test parses every .sysml and .kerml file in it.
set -e
COMMIT=15e8a465123a86a928d0021febdcaddcd8294679
DIR="${SYSML_CORPUS:-$(dirname "$0")/../target/corpus}"
if [ ! -d "$DIR/.git" ]; then
    mkdir -p "$DIR"
    git -C "$DIR" init -q
    git -C "$DIR" remote add origin https://github.com/Systems-Modeling/SysML-v2-Release
fi
git -C "$DIR" fetch -q --depth 1 origin "$COMMIT"
git -C "$DIR" checkout -q FETCH_HEAD
echo "corpus at $COMMIT in $DIR"
