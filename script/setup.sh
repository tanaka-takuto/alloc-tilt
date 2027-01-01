#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
test "$(uname -s)" = Darwin
xcrun --sdk macosx --show-sdk-path
rustup show active-toolchain
cargo fmt --version
cargo clippy --version
cargo fetch --locked --target "$(rustc -vV | sed -n 's/^host: //p')"
git config --local core.hooksPath .githook
printf '%s\n' 'セットアップが完了しました。cargo run --locked で起動できます。'
