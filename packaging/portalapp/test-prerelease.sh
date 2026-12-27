#!/usr/bin/env bash
# Run before the workspace builds. Share Cargo's target directory, isolate dist/.
set -euo pipefail
fixture=$(mktemp -d)
git archive HEAD | tar -x -C "$fixture"
ln -s "$PWD/target" "$fixture/target"
cd "$fixture"

sed -i 's/^version = ".*"$/version = "0.2.0-alpha.1"/' Cargo.toml
sed -i '/^name = "oxylayer-.*"$/ {n; s/^version = ".*"$/version = "0.2.0-alpha.1"/;}' Cargo.lock
version=$(bash packaging/release-version.sh v0.2.0-alpha.1 true)
test "$version" = 0.2.0-alpha.1
if bash packaging/release-version.sh v0.2.0 true ||
   bash packaging/release-version.sh v0.2.0-alpha.1 false ||
   bash packaging/release-version.sh v0.2.0-alpha.1+ci true; then
    echo "Accepted an invalid release" >&2
    exit 1
fi

# Exercise the same publisher check used before and after release uploads.
check_release() {
    jq -e --arg tag "v$version" -f packaging/portalapp/verify-release.jq >/dev/null
}
release='{"tag_name":"v0.2.0-alpha.1","draft":false,"prerelease":true,"author":{"id":3594146},
"assets":[{"name":"oxylayer-0.2.0-alpha.1-linux-x86_64.portalapp","state":"uploaded","uploader":{"id":41898282}}]}'
check_release <<< "$release"
jq '.assets[0].uploader.id = 3594146' <<< "$release" | check_release
for change in '.draft = true' '.author.id = 1' '.assets[0].uploader.id = 1' '.assets[0].state = "new"'; do
    if jq "$change" <<< "$release" | check_release; then
        echo "Accepted an invalid publisher or asset: $change" >&2
        exit 1
    fi
done

cargo build --locked --profile dist -p oxylayer-app -p oxylayer-tool
test "$(target/dist/oxylayer-app --version)" = "OxyLayer $version"
bash packaging/portalapp/pack.sh "$version" linux-x86_64 target/dist/oxylayer-tool
target/dist/portalapp inspect dist/oxylayer-0.2.0-alpha.1-linux-x86_64.portalapp |
    jq -e '.version == "0.2.0-alpha.1" and .min_portal == "0.0.1-alpha.1" and .protocol == "v1"'

# The host checks the installed worker's Start reply against the manifest.
xvfb-run -a -s "-extension MIT-SHM -screen 0 1600x1000x24" bash packaging/portalapp/smoke.sh "$version"
