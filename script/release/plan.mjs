import { execFileSync } from "node:child_process";
import { appendFileSync, readFileSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const stable = /^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;
const types = { docs: 0, test: 0, ci: 0, build: 1, chore: 1, fix: 1,
  perf: 1, refactor: 1, revert: 1, style: 1, feat: 2 };

export function level(title) {
  const m = /^([a-z]+)(?:\([^()\r\n]+\))?(!)?: \S/.exec(title);
  if (!m || !Object.hasOwn(types, m[1])) throw Error("Expected a Conventional Commits PR title");
  return m[2] ? 3 : types[m[1]];
}

function parts(tag) {
  const match = stable.exec(tag);
  if (!match) throw Error("Expected vX.Y.Z");
  return match.slice(1).map(BigInt);
}

function compare(a, b) {
  const right = parts(b);
  for (const [i, n] of parts(a).entries()) {
    if (n !== right[i]) return n > right[i] ? 1 : -1;
  }
  return 0;
}

// history is newest first. Only completed, stable releases consume PRs.
export function plan({ history, tags, published, pulls, initial, manual }) {
  const [sha] = history;
  const latest = [...published].sort(compare).at(-1);
  if (latest && !tags.has(latest)) throw Error("Published tag missing");
  const end = latest ? history.indexOf(tags.get(latest)) : history.length;
  if (end === 0) return null;
  if (end < 0) throw Error("Published release outside main history");
  let tag = manual;
  if (!manual) {
    const range = new Set(history.slice(0, end));
    const merged = pulls.filter(p => p.merged_at && p.base.ref === "main" && range.has(p.merge_commit_sha));
    if (!merged.some(p => p.merge_commit_sha === sha)) return null;
    const change = merged.reduce((max, p) => Math.max(max, level(p.title)), 0);
    if (!change) return null;
    tag = initial;
    if (latest) {
      const next = parts(latest);
      next[3 - change]++;
      next.fill(0n, 4 - change);
      tag = "v" + next.join(".");
    }
  }
  parts(tag);
  if (latest && compare(tag, latest) <= 0) throw Error("Version must increase");
  for (const [name, target] of tags) {
    if (name === tag && target === sha) continue;
    if (target === sha || !published.has(name)) throw Error("Conflicting or unfinished stable tag");
  }
  return tag;
}

export function stamp(file, tag) {
  parts(tag);
  const text = readFileSync(file, "utf8");
  const pattern = /(^\[package\]\nname = "alloc-tilt"\nversion = "|^\[\[package\]\]\nname = "alloc-tilt"\nversion = ")\d+\.\d+\.\d+"$/gm;
  if (text.match(pattern)?.length !== 1) throw Error("Unexpected Cargo package");
  writeFileSync(file, text.replace(pattern, (_, prefix) => prefix + tag.slice(1) + '"'));
}

const run = (cmd, ...args) => execFileSync(cmd, args, { encoding: "utf8", maxBuffer: 64 << 20 }).trim();
const git = (...args) => run("git", ...args);
const api = endpoint => JSON.parse(run("gh", "api", "--paginate", "--slurp",
  "repos/{owner}/{repo}/" + endpoint)).flat();

function current() {
  const { GITHUB_SHA: sha, GITHUB_REF: ref } = process.env;
  if (git("rev-parse", "HEAD") !== sha) throw Error("Checkout differs from CI");
  const manual = ref.startsWith("refs/tags/") ? ref.slice(10) : null;
  if (!manual && ref !== "refs/heads/main") throw Error("Unexpected ref");
  const history = git("rev-list", "--first-parent", "origin/main").split("\n");
  const start = history.indexOf(sha);
  if (start < 0) throw Error("Commit is not on main");
  const tags = new Map(git("tag", "--list", "v*").split("\n").filter(t => stable.test(t))
    .map(t => [t, git("rev-parse", t + "^{commit}")]));
  if (manual && tags.get(manual) !== sha) throw Error("Tag differs from checkout");
  const releases = api("releases?per_page=100");
  const published = new Set(releases.filter(r => !r.draft && !r.prerelease && stable.test(r.tag_name))
    .map(r => r.tag_name));
  if ([...published].some(t => history.indexOf(tags.get(t)) >= 0 && history.indexOf(tags.get(t)) < start))
    return null; // A newer CI run finished first.
  const pulls = manual ? [] : api("pulls?state=closed&base=main&per_page=100");
  const initial = "v" + JSON.parse(run("cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"))
    .packages.find(p => p.name === "alloc-tilt").version;
  return plan({ history: history.slice(start), tags, published, pulls, initial, manual });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv[2] === "title") level(process.env.PR_TITLE);
  else if (process.argv[2] === "stamp") {
    for (const file of ["Cargo.toml", "Cargo.lock"]) stamp(file, process.env.TAG);
  } else {
    const tag = current();
    console.log(tag ?? "No release for this commit");
    if (tag && process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, "tag=" + tag + "\n");
  }
}
