#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Whether the checkout can be released as a version: `scripts/release-check.sh 0.7.0`. Lists every place that says
# another version and fails if there is one; changes nothing. The job `candidate` of .github/workflows/release.yml runs
# it for the tag's version, before anybody is asked to approve.
set -euo pipefail
cd "$(dirname "$0")/.."
version=${1:-}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] || { echo "usage: scripts/release-check.sh <version>, e.g. 0.7.0" >&2; exit 2; }

wrong=0
says() { # where, the version it says
    [ "$2" = "$version" ] && return
    wrong=$((wrong + 1))
    echo "$1: says version ${2:-(none)}, not $version"
    if [ -n "${GITHUB_ACTIONS:-}" ]; then echo "::error file=${1%% *}::says version ${2:-(none)}, not $version"; fi
}
says Cargo.toml "$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)"
# The crates name each other by version, and Cargo.lock names them all.
while read -r crate said; do
    says "Cargo.toml ($crate)" "$said"
done < <(sed -nE 's/^(verkodo-[a-z]+) = \{.* version = "([^"]*)".*/\1 \2/p' Cargo.toml)
while read -r crate said; do
    says "Cargo.lock ($crate)" "$said"
done < <(awk -F'"' '/^name = /{ name = $2 } /^version = / && name ~ /^verkodo(-|$)/ { print name, $2 }' Cargo.lock)
says api/openapi.json "$(jq -r .info.version api/openapi.json)"
says editors/vscode/package.json "$(jq -r .version editors/vscode/package.json)"

if [ "$wrong" -gt 0 ]; then
    echo "$wrong problem(s): $version cannot be released from here" >&2
    exit 1
fi
echo "$version can be released: every version is in order"
