#!/bin/bash
set -euo pipefail
version=$(cargo metadata --no-deps --locked --format-version 1 | jq -er '.packages[] | select(.name == "alloc-tilt") | .version')
[[ $version =~ ^(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}$ && $1 == "v$version" ]] || {
    echo 'Expected a stable tag matching Cargo.toml' >&2
    exit 1
}
echo "$version"
