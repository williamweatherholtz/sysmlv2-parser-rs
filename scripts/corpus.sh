#!/bin/sh
# Fetch the official SysML v2 release corpus at the pinned commit into target/corpus.
# The corpus test parses every .sysml and .kerml file in it. The tarball of the
# commit comes from codeload, which serves any commit and needs no git.
set -e
COMMIT=15e8a465123a86a928d0021febdcaddcd8294679
DIR="${SYSML_CORPUS:-$(dirname "$0")/../target/corpus}"
if [ -f "$DIR/.commit" ] && [ "$(cat "$DIR/.commit")" = "$COMMIT" ]; then
    echo "corpus at $COMMIT in $DIR"
    exit 0
fi
rm -rf "$DIR"
mkdir -p "$DIR"
curl -fsSL "https://codeload.github.com/Systems-Modeling/SysML-v2-Release/tar.gz/$COMMIT" \
    | tar xz -C "$DIR" --strip-components=1
echo "$COMMIT" > "$DIR/.commit"
echo "corpus at $COMMIT in $DIR"
