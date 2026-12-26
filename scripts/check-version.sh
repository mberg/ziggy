#!/usr/bin/env bash
# Usage: scripts/check-version.sh <tag>
# Fails unless the tag, e.g. v0.4.0, is the version in Cargo.toml, which the player shows.
set -euo pipefail
cd "$(dirname "$0")/.."
TAG=${1:?usage: scripts/check-version.sh <tag>}
VERSION=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
[ -n "$VERSION" ] || { echo "No version in Cargo.toml" >&2; exit 1; }
if [ "$TAG" != "v$VERSION" ]; then
    echo "The tag is $TAG but Cargo.toml says $VERSION, so the tag should be v$VERSION" >&2
    exit 1
fi
echo "$TAG matches Cargo.toml"
