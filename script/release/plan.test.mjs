import test from "node:test";
import assert from "node:assert/strict";
import { writeFileSync, mkdtempSync, rmSync, copyFileSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { execFileSync } from "node:child_process";
import { level, plan, stamp } from "./plan.mjs";

const pull = (title, merge_commit_sha = "head") =>
  ({ title, merge_commit_sha, merged_at: "today", base: { ref: "main" } });
const first = {
  initial: "v0.1.0", tags: new Map(), published: new Set(),
  history: ["head", "previous", "base"], pulls: [pull("feat: first")],
};
const after = { ...first, tags: new Map([["v1.9.9", "base"]]), published: new Set(["v1.9.9"]) };

test("classify titles without evaluating user input", () => {
  for (const kind of ["fix", "perf", "build", "refactor", "chore", "style", "revert"])
    assert.equal(level(kind + ": $(exit 1)"), 1);
  for (const kind of ["ci", "docs", "test"]) assert.equal(level(kind + ": x"), 0);
  assert.equal(level("feat(#5): 機能"), 2);
  assert.equal(level("docs(ui)!: 互換性なし"), 3);
  for (const title of ["typo: error", "fix: ", "feat", "constructor: x", "fix(): x"])
    assert.throws(() => level(title));
});

test("initial release uses Cargo and only a merged PR at HEAD triggers distribution", () => {
  assert.equal(plan(first), "v0.1.0");
  for (const p of [pull("feat: old", "previous"), { ...pull("fix: x"), merged_at: null },
    { ...pull("fix: x"), base: { ref: "dev" } }, pull("docs: only")])
    assert.equal(plan({ ...first, pulls: [p] }), null);
});

test("highest level since release wins, older PRs and unrelated branches do not count", () => {
  const choose = title => plan({ ...after, pulls: [pull("docs: x"), pull(title, "previous"),
    pull("feat!: old", "base"), pull("feat!: foreign", "other")] });
  assert.equal(choose("fix: x"), "v1.9.10");
  assert.equal(choose("feat: x"), "v1.10.0");
  assert.equal(choose("fix!: x"), "v2.0.0");
  assert.equal(choose("ci: x"), null);
  assert.throws(() => choose("unknown: x"));
});

test("retry only for the same tag and commit, never replace a release", () => {
  const pending = { ...first, tags: new Map([["v0.1.0", "head"]]) };
  assert.equal(plan(pending), "v0.1.0");
  assert.equal(plan({ ...pending, published: new Set(["v0.1.0"]) }), null);
  assert.throws(() => plan({ ...pending, history: ["new", "head"], pulls: [pull("fix: x", "new")] }));
});

test("dry run changes only the application version in both Cargo files", t => {
  const dir = mkdtempSync(join(tmpdir(), "alloc-version-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const name of ["Cargo.toml", "Cargo.lock"]) {
    const dest = join(dir, name);
    copyFileSync(name, dest);
    stamp(dest, "v7.8.9");
    assert.match(readFileSync(dest, "utf8"), /name = "alloc-tilt"\nversion = "7.8.9"/);
  }
  const cargo = readFileSync(join(dir, "Cargo.toml"), "utf8");
  assert.ok(cargo.includes('[package]'));
  assert.throws(() => stamp(join(dir, "Cargo.toml"), "v1.0.0\nINJECT=1"));
});

test("publish dry run uses the CI SHA, resumes an owned draft and rejects a moved tag", t => {
  const dir = mkdtempSync(join(tmpdir(), "alloc-publish-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const sha = execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim();
  const version = readFileSync("Cargo.toml", "utf8").match(/^version = "([^"]+)"/m)[1];
  const stub = join(dir, "gh");
  writeFileSync(stub, `#!/bin/bash
echo "$*" >> "$RUNNER_TEMP/calls"
case "$1 $2" in
  "api "*/git/ref/*) [[ "$MODE" != new ]] ;;
  "api "*/commits/*) if [[ "$MODE" == moved ]]; then echo wrong; else echo "$GITHUB_SHA"; fi ;;
  "api "*/releases/generate-notes)
    [[ "$MODE" != failure ]] || exit 1
    printf '## Changes\n\n* Example #42\n' ;;
  "release create") printf '%s' "\${!#}" > "$RUNNER_TEMP/body" ;;
  "release view")
    case "$MODE" in
      resume|published) jq -Rs --arg mode "$MODE" '[$mode == "resume", .]' "$RUNNER_TEMP/body" ;;
      foreign) echo '[true,"<!-- alloc-tilt:other -->"]' ;;
      *) exit 1 ;;
    esac ;;
  *) exit 0 ;;
esac
`, { mode: 0o755 });
  const run = (mode, previous = "") => {
    writeFileSync(join(dir, "calls"), "");
    execFileSync("script/release/publish.sh", { env: { ...process.env,
      PATH: dir + ":" + process.env.PATH, MODE: mode, GITHUB_SHA: sha, PREVIOUS_TAG: previous,
      GITHUB_REPOSITORY: "test/fixture", RUNNER_TEMP: dir, TAG: "v" + version, VERSION: version } });
    return readFileSync(join(dir, "calls"), "utf8");
  };
  const calls = run("new");
  assert.ok(calls.includes("sha=" + sha));
  assert.match(calls, /release create[\s\S]*release upload[\s\S]*release edit/);
  assert.ok(calls.includes("api repos/test/fixture/releases/generate-notes --method POST -f tag_name=v" + version));
  assert.doesNotMatch(calls, /previous_tag_name/);
  assert.ok(calls.includes("--title v" + version + " --notes"));
  assert.match(run("new", "v0.0.9"), /generate-notes .* -f previous_tag_name=v0\.0\.9/);
  const body = readFileSync(join(dir, "body"), "utf8");
  assert.match(body, /^Apple Silicon \/ macOS 15 以降。Developer ID 署名・公証なし。/);
  assert.ok(body.endsWith("\n\n## Changes\n\n* Example #42\n\n<!-- alloc-tilt:" + sha + " -->"));
  const retry = run("resume");
  assert.doesNotMatch(retry, /generate-notes|release create|--notes/);
  assert.match(retry, /release upload[\s\S]*release edit/);
  const publish = `release edit v${version} --title v${version} --draft=false --latest`;
  assert.ok(calls.includes(publish));
  assert.ok(retry.includes(publish));
  writeFileSync(join(dir, "body"), `Legacy notice\n<!-- alloc-tilt:${sha} -->`);
  const legacy = run("resume");
  assert.ok(legacy.includes(publish));
  assert.doesNotMatch(legacy, /generate-notes|release create|--notes/);
  for (const mode of ["moved", "foreign", "published", "failure"]) {
    assert.throws(() => run(mode));
    assert.doesNotMatch(readFileSync(join(dir, "calls"), "utf8"), /release create|release upload|release edit/);
  }
});

test("only upstream protected main can deploy, with or without reviewers", t => {
  const dir = mkdtempSync(join(tmpdir(), "alloc-guard-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, "gh"), `#!/bin/bash
case "$2" in
  */rules/branches/main) echo "$RULES" ;;
  */release) echo "$ENVIRONMENT" ;;
  */deployment-branch-policies*) echo "$POLICIES" ;;
  *) exit 1 ;;
esac
`, { mode: 0o755 });
  const protectedEnv = { deployment_branch_policy: { custom_branch_policies: true },
    protection_rules: [{ type: "required_reviewers", reviewers: [{ type: "User" }] }] };
  const main = { type: "branch", name: "main" };
  const tag = { type: "tag", name: "v*" };
  const checks = ["macos", "pr-title"].map(context => ({ context, integration_id: 15368 }));
  const branchRules = ["non_fast_forward", "deletion", "pull_request"].map(type => ({type}));
  branchRules.push({ type: "required_status_checks", parameters: {
    strict_required_status_checks_policy: true, required_status_checks: checks
  } });
  const check = (env, rules, overrides = {}) => execFileSync("script/release/environment.sh", {
    env: { PATH: dir + ":" + process.env.PATH, GITHUB_REF: "refs/heads/main",
      GITHUB_REPOSITORY: "tanaka-takuto/alloc-tilt", GITHUB_EVENT_NAME: "push",
      GITHUB_REF_PROTECTED: "true", RULES: JSON.stringify(branchRules),
      ENVIRONMENT: JSON.stringify(env), POLICIES: JSON.stringify({total_count: rules.length, branch_policies: rules}),
      ...overrides }
  });
  check(protectedEnv, [main]);
  check({ ...protectedEnv, protection_rules: [] }, [main]);
  assert.throws(() => check({}, [main]));
  for (const rules of [[main, tag], [tag], [{type:"branch", name:"*"}], []])
    assert.throws(() => check(protectedEnv, rules));
  for (const overrides of [
    { GITHUB_EVENT_NAME: "pull_request" }, { GITHUB_REPOSITORY: "fork/alloc-tilt" },
    { GITHUB_REF: "refs/tags/v1.0.0" }, { GITHUB_REF: "refs/heads/Main" },
    { GITHUB_REF_PROTECTED: "false" }, { RULES: "[]" },
    { RULES: JSON.stringify(branchRules.slice(1)) }
  ]) assert.throws(() => check(protectedEnv, [main], overrides));
});

test("missing signing seed cannot produce a feed or reach Sparkle", t => {
  const dir = mkdtempSync(join(tmpdir(), "alloc-no-key-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  assert.throws(() => execFileSync("script/release/sign.sh",
    [join(dir, "app.zip"), "0.1.0", "test", "https://example.invalid/fixture.zip"],
    { env: { PATH: process.env.PATH }, stdio: "pipe" }),
    err => err.stderr.toString().includes("Missing or invalid Sparkle seed"));
  assert.throws(() => readFileSync(join(dir, "appcast.xml")), { code: "ENOENT" });
});

test("plan CLI reads the merged PR and rejects tags even on retries", t => {
  const dir = mkdtempSync(join(tmpdir(), "alloc-merged-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, "git"), `#!/bin/bash
case "$1" in
  rev-parse) if [[ "$2" == HEAD ]]; then echo head; else echo base; fi ;;
  rev-list) printf 'head\\nbase\\n' ;;
  tag) echo "$PREVIOUS" ;;
  *) exit 1 ;;
esac
`, {mode: 0o755});
  writeFileSync(join(dir, "gh"), `#!/bin/bash
case "$4" in
  */releases*) echo "$RELEASES" ;;
  */pulls*) echo "$PULLS" ;;
  *) exit 1 ;;
esac
`, {mode: 0o755});
  const output = join(dir, "output");
  const run = (ref, previous = "") => execFileSync(process.execPath, ["script/release/plan.mjs"], {
    encoding: "utf8", stdio: "pipe",
    env: {PATH: dir + ":" + process.env.PATH, GITHUB_REF: ref, GITHUB_SHA: "head",
      PREVIOUS: previous, GITHUB_OUTPUT: output,
      RELEASES: JSON.stringify([previous ? [{tag_name: previous}] : []]),
      PULLS: JSON.stringify([[pull("feat: $(exit 42)")]])}
  }).trim();
  const tag = "v" + readFileSync("Cargo.toml", "utf8").match(/^version = "([^"]+)"/m)[1];
  assert.equal(run("refs/heads/main"), tag);
  assert.equal(readFileSync(output, "utf8"), "tag=" + tag + "\nprevious=\n");
  assert.equal(run("refs/heads/main", "v1.2.3"), "v1.3.0");
  assert.ok(readFileSync(output, "utf8").endsWith("tag=v1.3.0\nprevious=v1.2.3\n"));
  assert.throws(() => run("refs/tags/" + tag));
});
