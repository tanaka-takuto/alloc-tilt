# 作業中のファイルを混ぜずに検査し、依存クレートのビルド結果は再利用する。
in_snapshot() (
    tree=$1
    shift
    tmp=$(mktemp -d "${TMPDIR:-/tmp}/alloc-tilt.XXXXXXXX")
    trap 'rm -rf "$tmp"' EXIT
    export GIT_INDEX_FILE="$tmp/index"
    git read-tree "$tree"
    git checkout-index --all --prefix="$tmp/work/"
    export CARGO_TARGET_DIR="$PWD/target"
    cd "$tmp/work"
    unset $(git rev-parse --local-env-vars)
    git init -q
    "$@" </dev/null
)
