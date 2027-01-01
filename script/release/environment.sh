#!/bin/bash
# Run before entering the environment, and again when retrying the release job.
set -euo pipefail
if [[ "$GITHUB_REPOSITORY" != tanaka-takuto/alloc-tilt || "$GITHUB_EVENT_NAME" != push ||
      "$GITHUB_REF" != refs/heads/main || "$GITHUB_REF_PROTECTED" != true ]]; then
    echo "::error::Signing requires a protected upstream main push."
    exit 1
fi
repo="repos/$GITHUB_REPOSITORY"
if ! gh api "$repo/rules/branches/main" | jq -e '
    any(.[]; .type == "pull_request") and
    any(.[]; .type == "non_fast_forward") and
    any(.[]; .type == "deletion") and
    any(.[]; .type == "required_status_checks" and
        .parameters.strict_required_status_checks_policy == true and
        ([.parameters.required_status_checks[] | select(.integration_id == 15368) | .context]
          | contains(["macos", "pr-title"])))
' >/dev/null; then
    echo "::error::Check main rules and required GitHub Actions checks. See docs/releases.md."
    exit 1
fi
endpoint="$repo/environments/release"
if ! gh api "$endpoint" | jq -e '.deployment_branch_policy.custom_branch_policies == true' >/dev/null; then
    echo "::error::Configure the release environment with selected branches. See docs/releases.md, then rerun all jobs."
    exit 1
fi
if ! gh api "$endpoint/deployment-branch-policies?per_page=100" | jq -e '
    .total_count == 1 and (.branch_policies | length) == 1 and
    .branch_policies[0].type == "branch" and .branch_policies[0].name == "main"
' >/dev/null; then
    echo "::error::The release environment must allow only branch main, without any tags."
    exit 1
fi
