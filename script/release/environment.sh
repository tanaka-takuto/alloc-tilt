#!/bin/bash
# Check before referencing the environment. GitHub can otherwise create an
# unprotected environment when a job starts.
set -euo pipefail
endpoint="repos/$GITHUB_REPOSITORY/environments/release"
if ! gh api "$endpoint" | jq -e '
    .deployment_branch_policy.custom_branch_policies == true and
    any(.protection_rules[]; .type == "required_reviewers" and (.reviewers | length > 0))
' >/dev/null; then
    echo "::error::Configure the release environment with reviewers and selected branches/tags. See docs/releases.md, then rerun all jobs."
    exit 1
fi
if ! gh api "$endpoint/deployment-branch-policies?per_page=100" | jq -e --arg ref "$GITHUB_REF" '
    (.branch_policies | map(.type + ":" + .name) | sort) as $rules |
    .total_count == (.branch_policies | length) and
    ($rules == ["branch:main", "tag:v*"] or
     ($rules == ["branch:main"] and $ref == "refs/heads/main"))
' >/dev/null; then
    echo "::error::Allow only branch main and optionally tag v* in the release environment."
    exit 1
fi
