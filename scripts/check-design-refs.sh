#!/usr/bin/env bash
# check-design-refs.sh — TC-92 (DOC-HYGIENE-3): A REQUIREMENT ID MUST HAVE
# DESIGN COVERAGE AT THE MOMENT IT IS MINTED.
#
# ---------------------------------------------------------------------------
# THE MEASURED FAILURE
# ---------------------------------------------------------------------------
# At the Slice 22 commission, the legacy commission manifest exited 1:
#     ZERO design docs matched 0.8.20 Slice 22 (tokens: TC-67, TC-68, R-20-VC)
# — its TC-37 vacuous-pass guard, working exactly as designed, refusing to emit a
# brief whose required-reading list would be empty.
#
# THE GUARD WAS RIGHT AND THE ALARM WAS REAL, but the diagnosis was NOT "the
# design does not exist". It existed for every leg and was found in minutes:
# TC-67 in `record-lifecycle-protocol/projection-registry-and-async-embed.md`,
# TC-68 in `0.8.18-slice-5-vector-equivalence-probe.md`, decision #18 in
# `errors.md`, sqlite-vec #99 in `vector.md`. None of them MENTIONED TC-67,
# TC-68 or R-20-VC, because those ids were minted 2026-07-27, long after the
# documents were written. A LITERAL TOKEN SCAN CANNOT SEE A DEPENDENCY THAT RUNS
# BACKWARD IN TIME, which is the normal direction for a reserved-gap slice
# consuming older design.
#
# THE CONSEQUENCE IS BIMODAL, and the quiet half is the dangerous one. Zero
# matches HARD-FAILS and cannot be commissioned at all — loud, recoverable, and
# what happened to Slice 22. ONE weak incidental match emits a brief whose
# required reading is thin but LOOKS complete. Slice 21 was that shape: it
# matched exactly one document, on TC-71, and the manifest honestly printed
# `NO design doc mentions: ac_002, TC-57, R-20-CR`. The line was correct and was
# easy to read past.
#
# ---------------------------------------------------------------------------
# WHAT IS ALREADY FIXED, AND WHY THIS IS STILL NEEDED
# ---------------------------------------------------------------------------
# Slice 22 was unblocked by hand-annotating five documents with a "Requirement
# traceability" blockquote. That approach is SUPERSEDED by `design_refs` — a
# curated per-ladder-entry citation list on the state file (d30ef52f) — and is
# not the remedy here.
#
# THE UNFIXED HALF IS THE DISCIPLINE GAP: nothing requires a back-link at the
# moment a requirement id is minted. TC-92 records that as remedy (a), "a
# checklist item at exactly the moment the knowledge exists". A checklist is a
# convention; this file is the mechanical version, and `scripts/hooks/pre-commit`
# fires it exactly when the state file or the design tier is staged — which is
# the commit in which a new id gets minted.
#
# ---------------------------------------------------------------------------
# THE PREDICATE
# ---------------------------------------------------------------------------
# For every ladder entry of every `dev/plans/release-state-*.json`, every token
# the entry declares must have DESIGN COVERAGE, by one of:
#   (i)  a design document whole-token matches it under the manifest's own
#        selectors — i.e. it was back-linked; or
#   (ii) one of the entry's curated `design_refs` documents whole-token matches
#        it — the route for a document the manifest's walker cannot reach; or
#   (iii) it is listed in the FROZEN BASELINE EXEMPTION table below.
# Anything else is a hard failure naming the slice, the token and both remedies.
#
# WHY PER-TOKEN AND NOT PER-ENTRY. "The entry has SOME `design_refs`, therefore
# every token it declares is covered" would be a blanket pass: mint a new
# requirement id on a slice that already carries one curated citation and the
# check would never fire. That is precisely the quiet mode TC-92 is about, and
# it would make this a snapshot rather than a ratchet. Coverage is asked
# token-by-token, which is also the granularity the manifest itself reports at.
#
# WHY NOT "SKIP LANDED SLICES". That is the cheap way to make the baseline green
# and it is wrong: it would let a NEW gap through on a landed slice, and landed
# slices are re-commissioned (a historical regeneration is an explicitly
# supported manifest mode). The two known-uncovered tokens are enumerated
# individually instead, so the set can only shrink by accident and can only grow
# by a deliberate edit here.
#
# SELF-CONTAINED SCANNER (G1-01, 0.8.33). This check owns `DESIGN_ROOTS`,
# `slice_tokens()`, and the TC-100 whole-token boundary matcher directly without
# relying on the retired Steward/manifest tooling. Default sweeps scope to active
# releases (skipping closed historical release-state files); an explicit
# `--release` or `--slice` still inspects any named release.
#
# ---------------------------------------------------------------------------
# `--staged-only` JUDGES THE INDEX, NOT THE WORKING TREE
# ---------------------------------------------------------------------------
# A commit-time gate must reason about THE CONTENT THAT WILL BE COMMITTED. This
# is the same lesson `check-staged-ledger-sidecars.sh` records for TC-88: reading
# the worktree goes green for the author and red for everyone downstream. Under a
# PARTIAL COMMIT a worktree read is wrong in both directions:
#   * FALSE PASS — a staged ladder entry mints an id, and the back-link exists
#     only as an UNSTAGED edit. The commit lands with no design of record and the
#     gate said nothing. That is exactly the quiet mode TC-92 is about, arriving
#     through the gate built to stop it.
#   * FALSE BLOCK — an unrelated unstaged edit removes coverage, and a clean
#     staged commit is refused. On the ACTIVE commit path that is the TC-121
#     hazard: `seat-path-guard.sh` false-positived and two independent agents
#     learned to route around it.
#
# SO THE SWEEP RUNS OVER A SNAPSHOT OF THE INDEX. `git checkout-index --all
# --prefix` materialises exactly the bytes `git commit` is about to write into a
# throwaway tree, and the self-contained sweep runs THERE.
#
# NO GIT WRITE, EVER — AND THAT IS A STRUCTURAL PROPERTY, NOT A PROMISE (TC-128)
# This script invokes exactly four git commands, and every one of them is
# READ-ONLY:
#     git rev-parse --show-toplevel        (resolve the repo root)
#     git --no-optional-locks diff --cached --name-only   (the trigger scan)
#     git ls-files --unmerged              (the cannot-certify probe)
#     git checkout-index --all --prefix=…  (writes ONLY inside $SNAPSHOT)
# There is NO `git init`, no `git config`, no `git add`, no `git stash`, nothing
# that can alter a repository. The snapshot is made a git repository BY HAND with
# `mkdir` and `printf`; no git binary is involved in creating it.
#
# WHY IT IS BUILT THAT WAY, measured twice on 2026-07-29 (18:14:51 and 18:26:28).
# An earlier version called `git init "$SNAPSHOT"`. A real linked-worktree
# pre-commit hook — how every orchestrated commit in this repo is made — exports
# `GIT_DIR` as an ABSOLUTE path, and with GIT_DIR set `git init` DOES NOT create
# `$SNAPSHOT/.git`: GIT_DIR wins and git reinitialises the repository GIT_DIR
# names. Both times that was the PRIMARY CHECKOUT, whose `.git/config` gained
# `bare = true`, breaking every work-tree operation there while `git rev-parse
# HEAD` still resolved — half-alive, not obviously broken. (A plain checkout
# exports no `GIT_DIR` and a RELATIVE `GIT_INDEX_FILE`, which is why testing only
# that shape reproduces the harmless case and misses this one entirely.)
#
# Ordering the environment scrub correctly WOULD also have fixed it. That was
# rejected: it leaves a gate on the commit path whose worst-case failure is
# corrupting the repository it guards, and which any later edit moving one line
# can re-arm. With no write anywhere in the path, the worst case of a leaked
# GIT_* is a WRONG ANSWER FROM A DOCS-HYGIENE GATE. Take the route where damage
# is impossible, not the one where it is unlikely.
#
# THE ENVIRONMENT BOUNDARY STILL MATTERS FOR CORRECTNESS (not for safety):
#   REAL-REPO SIDE, environment INTACT: the trigger scan, the unmerged probe and
#     `checkout-index` MUST see the hook's `GIT_INDEX_FILE`, because a PARTIAL
#     commit (`git commit -- <paths>`) puts the content that will be committed
#     into a TEMPORARY index and names it there (measured:
#     `.git/next-index-*.lock`). Scrubbing before them would snapshot the wrong
#     tree and silently reintroduce the worktree-vs-index defect.
#   SNAPSHOT SIDE, environment SCRUBBED: the manifest, and the self-check below.
# And the snapshot is required to RESOLVE TO ITSELF before the sweep runs, so a
# git call can never quietly answer about a different tree.
#
# THE RESIDUAL, NAMED RATHER THAN IMPLIED. Two states cannot be certified and are
# reported LOUDLY and then let through (exit 0), never failed: an UNMERGED index,
# and a snapshot that cannot be built. This deliberately diverges from
# `check-staged-ledger-sidecars.sh`, which exits 2 on an unmerged path — that
# gate protects an invariant which conflict resolution actively breaks, whereas
# this one is a coverage discipline where a refusal nobody can act on costs more
# than the miss. A merge commit touching `dev/design/**` must not be blocked by a
# gate that simply could not look.
#
# READ-ONLY, and LOCAL-ONLY. It writes nothing inside the repository (the
# snapshot lives under `mktemp -d` and is removed on exit). It is wired into the
# pre-commit hook and deliberately NOT into `preflight.sh --landing` (every check
# there is paired with a mirrored CI job, and this one has no mirror) nor into
# `agent-test.sh` nor `.github/**`.
#
# Usage:
#   scripts/check-design-refs.sh                      # sweep every release
#   scripts/check-design-refs.sh --release 0.8.20     # one release
#   scripts/check-design-refs.sh --release 0.8.20 --slice 22
#   scripts/check-design-refs.sh --staged-only        # pre-commit: self-gates
#                                                     # and judges the INDEX
# Exit: 0 = every declared token has coverage (or a frozen exemption), or
#           --staged-only found nothing relevant staged, or it announced that it
#           could not certify this commit (unmerged index / no snapshot);
#       1 = an uncovered token; 2 = the gate could not run.
set -euo pipefail

if ! TOPLEVEL="$(git rev-parse --show-toplevel 2>/dev/null)"; then
  printf 'check-design-refs: not inside a git repository\n' >&2
  exit 2
fi
cd "$TOPLEVEL"

usage() {
  cat <<'USAGE'
usage:
  scripts/check-design-refs.sh [--release <rel>] [--slice <n>] [--staged-only]

  --release <rel>  restrict to dev/plans/release-state-<rel>.json
  --slice <n>      restrict to one ladder entry (requires --release)
  --staged-only    exit 0 unless this commit stages (or DELETES) a release-state
                   file or a path under dev/design/ — the pre-commit shape. The
                   sweep then runs over a snapshot of the INDEX, not the worktree.
USAGE
}

ONLY_RELEASE=""
ONLY_SLICE=""
STAGED_ONLY=0
while [ "$#" -gt 0 ]; do
  case "$1" in
    -h|--help) usage; exit 0 ;;
    --release) ONLY_RELEASE="${2:-}"; shift 2 ;;
    --slice) ONLY_SLICE="${2:-}"; shift 2 ;;
    --staged-only) STAGED_ONLY=1; shift ;;
    *) printf 'check-design-refs: unknown option %s\n' "$1" >&2; usage >&2; exit 2 ;;
  esac
done

# ---------------------------------------------------------------------------
# SCOPE GATE — get out of the way of unrelated commits.
# ---------------------------------------------------------------------------
# A gate that taxed every commit in the repo would be turned off, and a gate that
# gets turned off is worse than no gate (the standing lesson from TC-88's own
# wiring, and from TC-121, where a guard that false-positived was routed around
# by two different agents). The trigger set is exactly the two places a
# requirement id can be minted or its design of record can move.
SNAPSHOT=""
cleanup() {
  [ -n "$SNAPSHOT" ] || return 0
  case "$SNAPSHOT" in
    "${TMPDIR:-/tmp}"/*|/tmp/*) rm -rf "$SNAPSHOT" ;;
    *) printf 'refusing to remove unexpected temp path: %s\n' "$SNAPSHOT" >&2 ;;
  esac
}
trap cleanup EXIT

if [ "$STAGED_ONLY" -eq 1 ]; then
  # NO `--diff-filter=ACMR` HERE. Deletions are exactly the case that matters:
  # a commit that REMOVES the only design document naming a token deletes that
  # token's coverage, and filtering deletions out of the trigger scan let it
  # through the early exit untouched. Deleted paths decide only WHETHER to run —
  # the sweep reads the index snapshot and so never tries to open one.
  # `--no-optional-locks` so even this read cannot write: a plain `git diff` may
  # refresh the index's stat cache, which is a write into the repository being
  # gated. Harmless, but the claim in the header is that this gate writes
  # NOTHING, and a claim with an exception is a claim nobody can rely on.
  STAGED="$(git --no-optional-locks diff --cached --name-only)"
  if ! grep -qE '^dev/plans/release-state-.*\.json$|^dev/design/' <<<"$STAGED"; then
    exit 0
  fi

  # CANNOT-CERTIFY #1 — an unmerged index has no stage 0, so there is no single
  # "content that will be committed" to snapshot. Loud, then out of the way: see
  # THE RESIDUAL in the header for why this is exit 0 and not a refusal.
  # NOT `git ls-files --unmerged | grep -q .`. `grep -q` leaves at its first
  # match while `git` is still writing, so on a long conflict list git dies of
  # SIGPIPE, `pipefail` makes 141 the rc of the condition, and `set -e` is
  # suspended inside `if` — the condition evaluates FALSE and this warning is
  # silently skipped. It would fail open exactly when it should fire, because
  # only a long list can lose that race. Read the producer to completion into a
  # variable and test the value: no early consumer, so nothing to race.
  UNMERGED="$(git ls-files --unmerged)"
  if [ -n "$UNMERGED" ]; then
    printf 'check-design-refs: NOT CHECKED — the index has UNMERGED paths, so the content\n' >&2
    printf '  that will be committed cannot be snapshotted. Design coverage for this commit\n' >&2
    printf '  is UNVERIFIED (TC-92). Resolve the conflict and re-run:\n' >&2
    printf '    scripts/check-design-refs.sh\n' >&2
    exit 0
  fi

  SNAPSHOT="$(mktemp -d)"
  # ---- REAL-REPO SIDE OF THE BOUNDARY — the git environment stays INTACT ----
  # `:0:` semantics for the whole tree: exactly the bytes `git commit` writes.
  #
  # `GIT_INDEX_FILE` MUST STILL BE SET HERE, and this is load-bearing rather than
  # incidental. A PARTIAL commit (`git commit -- <paths>`) builds a TEMPORARY
  # index holding exactly the content that will be committed and names it in
  # `GIT_INDEX_FILE` (measured: `.git/next-index-<pid>.lock`). Scrubbing the
  # environment before this line would snapshot the repository's ordinary index
  # instead — the wrong tree — and silently reintroduce the worktree-vs-index
  # defect in a subtler form. The same applies to the `git diff --cached` and
  # `git ls-files --unmerged` calls above.
  if ! git checkout-index --all --prefix="$SNAPSHOT/" 2>/dev/null; then
    printf 'check-design-refs: NOT CHECKED — could not materialise the index into a\n' >&2
    printf '  snapshot; git checkout-index --all failed. Design coverage for this commit\n' >&2
    printf '  is UNVERIFIED (TC-92). Re-run against the worktree after committing:\n' >&2
    printf '    scripts/check-design-refs.sh\n' >&2
    exit 0
  fi

  # ================= THE BOUNDARY — everything below is SNAPSHOT-SIDE ========
  # Defence in depth, NOT the safety argument. Everything below is read-only by
  # construction (see NO GIT WRITE, EVER, in the header), so a leaked GIT_* can
  # at worst produce a WRONG ANSWER from a docs-hygiene gate — never a damaged
  # repository. The scrub is here anyway because a wrong answer is still bad.
  unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
        GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR GIT_PREFIX

  # ---- THE SNAPSHOT IS MADE A REPOSITORY BY HAND: mkdir + printf, NO GIT -----
  # `git init` USED TO BE HERE AND IT CAUSED TWO LIVE INCIDENTS (TC-128). With
  # GIT_DIR exported — which a real linked-worktree pre-commit hook always does,
  # as an ABSOLUTE path — `git init "$SNAPSHOT"` does not create
  # `$SNAPSHOT/.git` at all. GIT_DIR wins, and git REINITIALISES THE REPOSITORY
  # GIT_DIR NAMES: on 2026-07-29 at 18:14:51 and again at 18:26:28 that was the
  # primary checkout, whose `.git/config` was rewritten with `bare = true`,
  # breaking every work-tree operation there (`git add`, `git commit`,
  # `git status` all refusing with "must be run in a work tree") while
  # `git rev-parse HEAD` still resolved, so it read as half-alive rather than
  # broken. Repaired both times with `git config core.bare false`; blast radius
  # assessed as exactly that one line, with refs, remote, identity and
  # `core.hooksPath` intact.
  #
  # THE FIX IS NOT A BETTER-ORDERED SCRUB, IT IS REMOVING THE ONLY WRITE. A guard
  # on the commit path must not be ABLE to damage the thing it guards. `git init`
  # was the single git call in this whole path that writes anything; with it gone
  # the write-safety is structural rather than dependent on getting an
  # environment scrub exactly right forever.
  #
  # MEASURED: this is all `git rev-parse --show-toplevel` needs, from the root and
  # from any subdirectory. No git binary is invoked to build it.
  mkdir -p "$SNAPSHOT/.git/objects" "$SNAPSHOT/.git/refs/heads"
  printf 'ref: refs/heads/main\n' >"$SNAPSHOT/.git/HEAD"
  printf '[core]\n\trepositoryformatversion = 0\n\tbare = false\n' >"$SNAPSHOT/.git/config"

  cd "$SNAPSHOT"

  # ---- BELT AND BRACES: prove the snapshot is self-contained before using it --
  # Without a resolvable toplevel the manifest's `cd "$(git rev-parse
  # --show-toplevel)"` degrades to `cd ""` — a bash no-op returning 0 — and the
  # sweep would limp along on behaviour POSIX leaves unspecified. Worse, a git
  # call that resolved OUTSIDE the snapshot would silently answer about the wrong
  # tree. So require the snapshot to resolve to ITSELF, and refuse to proceed on
  # anything else. `rev-parse` is read-only, and `env -u` scrubs on the same
  # invocation so this check cannot be broken by a later edit moving a line.
  SNAP_TOP="$(env -u GIT_DIR -u GIT_WORK_TREE -u GIT_INDEX_FILE \
                  -u GIT_OBJECT_DIRECTORY -u GIT_ALTERNATE_OBJECT_DIRECTORIES \
                  -u GIT_COMMON_DIR -u GIT_PREFIX \
                  git rev-parse --show-toplevel 2>/dev/null || true)"
  # `cd`+`pwd -P`, NOT `readlink -f`. This is the repo's existing portable idiom
  # (scripts/preflight.sh `abs_dir`, whose comment says why): BSD/macOS
  # `readlink` has no `-f`. That mattered here in the worst possible way — BOTH
  # sides of the comparison would have degraded to the empty string, `"" != ""`
  # is FALSE, and this guard would have SILENTLY PASSED. A check that goes green
  # because both of its inputs failed identically is the same vacuous-green class
  # as the arm-17 that watched a live defect go by, and this is the one guard
  # whose entire job is to prove the toplevel resolved INSIDE the snapshot.
  # An EMPTY argument is rejected explicitly. `cd ""` SUCCEEDS in bash and
  # `pwd -P` then returns THE CURRENT DIRECTORY — which right here IS the
  # snapshot — so an empty toplevel would normalise to the very value it is being
  # compared against and the guard would silently pass. Measured.
  abs_dir() { [ -n "$1" ] || return 1; ( cd "$1" 2>/dev/null && pwd -P ); }
  # NO `:-` DEFAULT, and `|| true` on both. A default of `/nonexistent` was what
  # turned the empty case into a FAILING `cd`, and under `set -e` a failing
  # command substitution in an assignment EXITS THE SCRIPT — which made the
  # `NOT CHECKED` branch below unreachable in exactly the circumstance it was
  # written for, so the hook got a bare `exit 1` with no message: a silent false
  # BLOCK on the commit path. Both substitutions must therefore yield the empty
  # string on failure and let the `-z` tests below decide. Do not reinstate a
  # default here.
  SNAP_TOP_ABS="$(abs_dir "$SNAP_TOP" || true)"
  SNAPSHOT_ABS="$(abs_dir "$SNAPSHOT" || true)"
  # FAIL CLOSED. An empty normalisation means the path was not a reachable
  # directory, so there is nothing to compare — never let empty-equals-empty be a
  # reachable pass.
  if [ ! -d "$SNAPSHOT/.git" ] \
     || [ -z "$SNAP_TOP_ABS" ] || [ -z "$SNAPSHOT_ABS" ] \
     || [ "$SNAP_TOP_ABS" != "$SNAPSHOT_ABS" ]; then
    printf 'check-design-refs: NOT CHECKED — the index snapshot does not resolve to itself\n' >&2
    printf '  (toplevel came back as "%s"). Refusing to sweep, because a git call that\n' "$SNAP_TOP" >&2
    printf '  resolves outside the snapshot would answer about the wrong tree. Design\n' >&2
    printf '  coverage for this commit is UNVERIFIED (TC-92). Re-run after committing:\n' >&2
    printf '    scripts/check-design-refs.sh\n' >&2
    exit 0
  fi
fi

if ! command -v python3 >/dev/null 2>&1; then
  printf 'check-design-refs: python3 not found; the state-file parser cannot run.\n' >&2
  printf '  A gate that cannot run must not report a pass (TC-37).\n' >&2
  exit 2
fi

ONLY_RELEASE="$ONLY_RELEASE" ONLY_SLICE="$ONLY_SLICE" STAGED_ONLY="$STAGED_ONLY" python3 - <<'PY'
import glob
import json
import os
import re
import subprocess
import sys

ONLY_RELEASE = os.environ.get("ONLY_RELEASE") or ""
ONLY_SLICE = os.environ.get("ONLY_SLICE") or ""
STAGED_ONLY = os.environ.get("STAGED_ONLY") == "1"

STATE_GLOB = "dev/plans/release-state-*.json"
CLOSED_MARKER = "closed — historical record"

# The three design-authority roots scanned for back-linked tokens (TC-94).
DESIGN_ROOTS = ("dev/design", "dev/adr", "dev/interfaces")

# Keep the exemption table empty: any new uncovered token in an active release
# is a hard failure, including on landed slices.
EXEMPTIONS = {}

# Whole-token boundary matcher (TC-100): guards both leading and trailing edges
# even for tokens starting with `#` (e.g. `#18` must not match `#180`, and `C-1`
# must not match `TC-15`).
LOOKBEHIND = r"(?<![0-9A-Za-z_])"
LOOKAHEAD = r"(?![0-9A-Za-z_])"

TOKEN_PATS = (
    r"\b[a-z][a-z0-9]*(?:_[a-z0-9]+)+\b",
    r"\bTC-[0-9]+\b",
    r"\bR-[0-9]+-[A-Za-z0-9]+\b",
    r"\bC-[0-9]+\b",
    r"\bAC-[0-9]+\b",
    r"\bRUBRIC-[A-Za-z0-9]+\b",
    r"\b[A-Z]{2,}-[0-9]+\b",
    r"(?<![0-9A-Za-z_])#[0-9]{2,}(?![0-9A-Za-z_])",
)


def die(lines, code=2):
    for ln in lines:
        print(ln, file=sys.stderr)
    sys.exit(code)


def read(path):
    with open(path, "r", encoding="utf-8", errors="replace") as fh:
        return fh.read()


def token_re(tok):
    return re.compile(LOOKBEHIND + re.escape(tok) + LOOKAHEAD)


def slice_tokens(entry):
    blob = "%s %s" % (entry.get("short") or "", entry.get("title") or "")
    tokens = []
    for pat in TOKEN_PATS:
        for tok in re.findall(pat, blob):
            if tok not in tokens:
                tokens.append(tok)
    return tokens


def load_design_corpus():
    docs = []
    for root in DESIGN_ROOTS:
        if not os.path.isdir(root):
            continue
        for dirpath, dirnames, filenames in os.walk(root):
            dirnames.sort()
            for fname in sorted(filenames):
                if fname.endswith(".md"):
                    full = os.path.join(dirpath, fname)
                    docs.append((full, read(full)))
    return docs


def board_is_closed(board_path):
    if not os.path.isfile(board_path):
        return False
    with open(board_path, "r", encoding="utf-8", errors="replace") as fh:
        head = "".join(fh.readline() for _ in range(15))
    return CLOSED_MARKER in head.casefold()


def active_states_from_filesystem(all_states):
    active = []
    for state_path in all_states:
        try:
            data = json.loads(read(state_path))
        except (OSError, ValueError) as exc:
            die(["FAIL check-design-refs: `%s` is not parseable as JSON: %s" % (state_path, exc)])
        if isinstance(data.get("published"), dict):
            continue
        board = data.get("board") or ""
        if board and board_is_closed(board):
            continue
        active.append(state_path)
    return active


def resolve_states(all_states):
    if ONLY_RELEASE:
        want = "dev/plans/release-state-%s.json" % ONLY_RELEASE
        matched = [s for s in all_states if s == want]
        if not matched:
            die(["FAIL check-design-refs: no release-state file at `%s`." % want])
        return matched

    if STAGED_ONLY or not os.path.isfile("scripts/release-current.py"):
        return active_states_from_filesystem(all_states)

    proc = subprocess.run(
        [sys.executable, "scripts/release-current.py"],
        capture_output=True, text=True, check=False,
    )
    if proc.returncode != 0:
        die(["FAIL check-design-refs: `scripts/release-current.py` failed (rc=%d):" % proc.returncode,
             *("    " + ln for ln in (proc.stderr or proc.stdout).splitlines()[:20])])
    active = []
    for line in proc.stdout.splitlines():
        parts = line.split("\t")
        if len(parts) >= 3 and parts[2].strip():
            active.append(parts[2].strip())
    return active


def curated_refs(entry):
    raw = entry.get("design_refs")
    return [p for p in raw if isinstance(p, str) and p.strip()] if isinstance(raw, list) else []


def curated_hit(refs, tok):
    rx = token_re(tok)
    for path in refs:
        if os.path.isfile(path) and rx.search(read(path)):
            return path
    return None


all_states = sorted(glob.glob(STATE_GLOB))
if not all_states:
    die(["FAIL check-design-refs: ZERO release-state files under %s." % STATE_GLOB,
         "  The sweep loop never ran, so exiting 0 would vouch for nothing (TC-37)."])

states = resolve_states(all_states)
if not states:
    print("check-design-refs: 0 active release(s) — skipped %d closed historical release-state file(s)."
          % len(all_states))
    sys.exit(0)

corpus = load_design_corpus()
problems = []
checked_slices = 0
checked_tokens = 0
used_exemptions = set()
lines = []

for state_path in states:
    release = re.sub(r"^dev/plans/release-state-(.*)\.json$", r"\1", state_path)
    try:
        state = json.loads(read(state_path))
    except (OSError, ValueError) as exc:
        die(["FAIL check-design-refs: `%s` is not parseable as JSON: %s" % (state_path, exc)])
    ladder = state.get("ladder") or []
    if not ladder:
        die(["FAIL check-design-refs: `%s` declares an EMPTY ladder, so the sweep"
             % state_path,
             "  checked nothing while looking green (TC-37)."])
    for entry in ladder:
        slice_no = entry.get("slice")
        if ONLY_SLICE and str(slice_no) != str(ONLY_SLICE):
            continue
        tokens = slice_tokens(entry)
        uncovered = []
        for tok in tokens:
            rx = token_re(tok)
            if not any(rx.search(text) for _, text in corpus):
                uncovered.append(tok)
        refs = curated_refs(entry)
        checked_slices += 1
        checked_tokens += len(tokens)
        short = entry.get("short") or "?"
        resolved = []
        for tok in uncovered:
            path = curated_hit(refs, tok)
            if path is not None:
                resolved.append("    %-12s CURATED — named by `%s`" % (tok, path))
                continue
            key = (release, slice_no, tok)
            if key in EXEMPTIONS:
                used_exemptions.add(key)
                resolved.append("    %-12s EXEMPT (frozen baseline, TC-92) — %s"
                                % (tok, EXEMPTIONS[key]))
                continue
            resolved.append("    %-12s ** NO DESIGN COVERAGE **" % tok)
            problems.append((release, slice_no, short, tok, refs))
        head = "check-design-refs: %s Slice %-3s (%s) — %d token(s), %d matched" % (
            release, slice_no, short, len(tokens), len(tokens) - len(uncovered))
        if uncovered:
            head += ", %d unmatched" % len(uncovered)
        lines.append(head)
        lines.extend(resolved)

stale = sorted(set(EXEMPTIONS) - used_exemptions)
for rel, sl, tok in stale:
    lines.append(
        "check-design-refs: STALE EXEMPTION — %s Slice %s / %s now has design coverage."
        % (rel, sl, tok))
    lines.append("    Remove its row from EXEMPTIONS in scripts/check-design-refs.sh.")

print("\n".join(lines))
print("check-design-refs: %d slice(s), %d declared token(s), %d exemption(s) used, "
      "%d gap(s)." % (checked_slices, checked_tokens, len(used_exemptions), len(problems)))

if checked_slices == 0:
    die(["FAIL check-design-refs: ZERO slices checked. A sweep that examined nothing",
         "  has not verified anything, whatever its exit code says (TC-37)."])

if problems:
    out = ["",
           "FAIL check-design-refs: %d requirement/TC token(s) have NO DESIGN OF RECORD"
           % len(problems),
           "  and no frozen exemption (TC-92)."]
    for release, slice_no, short, tok, refs in problems:
        out.append("")
        out.append("  %s Slice %s (%s) declares `%s`, and:" % (release, slice_no, short, tok))
        out.append("    * no document under %s whole-token matches it, and"
                   % ", ".join("`%s/`" % r for r in DESIGN_ROOTS))
        if refs:
            out.append("    * none of its %d curated `design_refs` document(s) names it:"
                       % len(refs))
            for p in refs:
                out.append("        %s" % p)
        else:
            out.append("    * the ladder entry carries no `design_refs`.")
    out += [
        "",
        "  TWO WAYS TO FIX IT, in preference order:",
        "    1. BACK-LINK the id: name it in the design document the leg actually",
        "       depends on, under one of %s, so the" % ", ".join("`%s/`" % r for r in DESIGN_ROOTS),
        "       design-refs scanner finds it.",
        "    2. CURATE `design_refs` on the ladder entry in the release-state file,",
        "       naming the document(s) to read; the cited document must NAME the token.",
    ]
    die(out, code=1)
PY
