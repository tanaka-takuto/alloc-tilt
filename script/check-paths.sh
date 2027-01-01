#!/bin/bash
# 改行を含むファイル名も1件として検査する。
set -eu
paths=$(mktemp)
trap 'rm -f "$paths"' EXIT
shopt -s nocasematch
for tree in "$@"; do
    git ls-tree -rz --name-only "$tree" > "$paths"
    while IFS= read -r -d '' path; do
        case "$path" in
            *.json*|private/*|data/*|.env|.env.*|*/.env|*/.env.*)
                printf '非公開データの可能性があるため拒否しました。対象 %q (%s)\n' "$path" "$tree" >&2
                exit 1 ;;
        esac
    done < "$paths"
done
