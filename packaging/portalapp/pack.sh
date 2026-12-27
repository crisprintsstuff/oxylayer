#!/usr/bin/env bash
# Run on the target platform with the final (signed on macOS) worker.
set -euo pipefail
version=$1
target=$2
worker=$3

banner=$("$worker" --version)
if [[ "$banner" != "OxyLayer $version portal-v1" ]]; then
    echo "Unexpected OxyLayer worker version: $banner" >&2
    exit 1
fi

portalapp() {
    cargo run --locked --profile dist -p portalapp -- "$@"
}
portalapp pack oxylayer "$version" "$target" v1 0.0.1-alpha.1 "$worker" dist
portalapp inspect "dist/oxylayer-$version-$target.portalapp"
