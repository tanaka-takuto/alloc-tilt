#!/bin/bash
set -euo pipefail
mkdir -p target
archive=$(mktemp target/sparkle.XXXXXXXX)
curl --proto '=https' --proto-redir '=https' --fail --location --silent --show-error --retry 3 \
    https://github.com/sparkle-project/Sparkle/releases/download/2.11.2/Sparkle-2.11.2.tar.xz -o "$archive"
echo "5bf1bedbee125ed4de7fa2499969976ba5bd8e2a5bd0c2e3a6ad8757178ac528  $archive" | shasum -a 256 -c -
dir=$(mktemp -d target/framework.XXXXXXXX)
tar -xf "$archive" -C "$dir"
export SPARKLE_DIR="$PWD/$dir"
