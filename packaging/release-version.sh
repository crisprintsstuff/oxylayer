#!/usr/bin/env bash
# Print the full workspace version for every package, including prerelease identifiers.
set -euo pipefail
tag=${1:-}
prerelease=${2:-false}
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
if [[ ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$ ]]; then
    echo "Unsupported workspace release version: $version" >&2
    exit 1
fi
if [[ -n "$tag" || ${GITHUB_EVENT_NAME:-} == release ]]; then
    if [[ "$tag" != "v$version" ]]; then
        echo "Expected release tag v$version, got $tag" >&2
        exit 1
    fi
    if [[ "$version" == *-* && "$prerelease" != true ]]; then
        echo "Mark $tag as a prerelease" >&2
        exit 1
    fi
fi
echo "$version"
