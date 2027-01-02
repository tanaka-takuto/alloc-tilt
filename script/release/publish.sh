#!/bin/bash
set -euo pipefail
[[ "$(git rev-parse HEAD)" == "$GITHUB_SHA" ]]
script/release/version.sh "$TAG"
repo="repos/$GITHUB_REPOSITORY"
# Never force or move a tag. Peel annotated tags before comparing commits.
if ! gh api "$repo/git/ref/tags/$TAG" --silent 2>/dev/null; then
    gh api "$repo/git/refs" -f "ref=refs/tags/$TAG" -f "sha=$GITHUB_SHA" --silent
fi
verify_target() {
    [[ "$(gh api "$repo/commits/$TAG" --jq .sha)" == "$GITHUB_SHA" ]]
}
verify_target
marker="<!-- alloc-tilt:$GITHUB_SHA -->"
if gh release view "$TAG" --json isDraft,body --jq '[.isDraft,.body]' > "$RUNNER_TEMP/release-state"; then
    jq -e --arg marker "$marker" '.[0] == true and (.[1] | endswith($marker))' "$RUNNER_TEMP/release-state"
else
    fields=(-f "tag_name=$TAG")
    if [[ -n "${PREVIOUS_TAG:-}" ]]; then
        fields+=(-f "previous_tag_name=$PREVIOUS_TAG")
    fi
    body=$(gh api "$repo/releases/generate-notes" --method POST "${fields[@]}" --jq .body)
    notes="$body

$marker"
    gh release create "$TAG" --draft --verify-tag --target "$GITHUB_SHA" --title "$TAG" --notes "$notes"
fi
gh release upload "$TAG" --clobber target/dist/Alloc-Tilt-arm64.zip target/dist/appcast.xml
verify_target
gh release edit "$TAG" --title "$TAG" --draft=false --latest
