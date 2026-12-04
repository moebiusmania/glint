#!/usr/bin/env bash
# Stamp a release version into Cargo.toml and Cargo.lock, replacing the
# committed placeholder. Usage: packaging/set-version.sh v1.2.3
set -euo pipefail
tag="${1:?usage: set-version.sh <tag>}"
version="${tag#v}"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.-]+)?$ ]] ||
    { echo "set-version: '$tag' is not a semver tag (vX.Y.Z)" >&2; exit 1; }
cd "$(dirname "$0")/.."
placeholder="0.0.0-dev"
grep -q "^version = \"$placeholder\"" Cargo.toml ||
    { echo "set-version: Cargo.toml has no $placeholder placeholder" >&2; exit 1; }
sed -i "0,/^version = \"$placeholder\"/s//version = \"$version\"/" Cargo.toml
perl -0pi -e "s/(name = \"glint\"\nversion = \")\Q$placeholder\E\"/\${1}$version\"/" Cargo.lock
grep -q "^version = \"$version\"" Cargo.toml
grep -A1 '^name = "glint"' Cargo.lock | grep -q "\"$version\""
