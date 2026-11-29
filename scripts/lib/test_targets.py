#!/usr/bin/env python3
"""Read every workspace test target and the feature set it requires.

Shared by the feature-complete test gate (`scripts/test-feature-complete.sh`),
the fast-tier coverage check (`scripts/check-test-target-coverage.py`), and
other release tooling. A target's requirements are its Cargo
`required-features` plus any file-level `#![cfg(...)]`, parsed here by a small
parser for Rust source cfgs. Nothing is built.

`--write-matrix` regenerates `scripts/test-feature-matrix.toml`, the committed
list of per-crate requirement sets; the coverage check fails when the source
and that file disagree, so a new set arrives as a reviewed diff.
"""

from __future__ import annotations

import argparse
from itertools import combinations
import json
from pathlib import Path
import re
import subprocess
import sys
from typing import Any, Callable, Iterable, Sequence

try:
    import tomllib
except ModuleNotFoundError:  # pragma: no cover - Python 3.10 fallback
    import tomli as tomllib  # type: ignore[import-not-found,no-redef]


REPO_ROOT = Path(__file__).resolve().parents[2]
MATRIX_PATH = REPO_ROOT / "scripts" / "test-feature-matrix.toml"
ALLOWLIST_PATH = REPO_ROOT / "scripts" / "test-skip-allowlist.toml"
MAX_CANONICAL_ATOMS = 12
ALLOWLIST_CLASSES = frozenset(
    {"ignored-by-design", "opt-in-experiment", "benign-message", "platform-excluded"}
)
PROFILE_ATOMS = {"debug_assertions": True, "test": True}
# Dependency features that build only where their cfg holds. Cargo cannot say
# this (the Metal backends are plain optional dependencies that fail to compile
# off Apple), so it is recorded here, as the cfg of the hosts where they build.
# A crate feature that reaches one of these, through any workspace crate, is
# not host-buildable where the cfg is false.
PLATFORM_DEPENDENCY_FEATURES = {
    "candle-core/metal": 'target_os = "macos"',
    "candle-nn/metal": 'target_os = "macos"',
    "candle-transformers/metal": 'target_os = "macos"',
}
PLATFORM_NAMES = frozenset(
    {
        "unix",
        "windows",
        "target_os",
        "target_arch",
        "target_family",
        "target_env",
        "target_vendor",
        "target_pointer_width",
        "target_endian",
    }
)

Cfg = (
    tuple  # ("atom", name, value|None) | ("not", [x]) | ("any", [...]) | ("all", [...])
)


class TestTargetsError(Exception):
    """Unreadable manifests, unparseable cfgs, or unsatisfiable requirements."""


# --------------------------------------------------------------------------
# Rust cfg syntax


_TOKEN = re.compile(
    r'\s*(?:(?P<ident>[A-Za-z_][A-Za-z0-9_]*)|(?P<string>"(?:[^"\\]|\\.)*")|(?P<punct>[(),=]))'
)


def parse_cfg(text: str) -> Cfg:
    """Parse the inside of a `cfg(...)` attribute into a predicate tree."""

    tokens: list[tuple[str, str]] = []
    position = 0
    stripped = text.rstrip()
    while position < len(stripped):
        match = _TOKEN.match(stripped, position)
        if match is None:
            raise TestTargetsError(f"unparseable cfg {text!r} at {position}")
        kind = match.lastgroup or ""
        tokens.append((kind, match.group(kind)))
        position = match.end()
    index = 0

    def peek(value: str) -> bool:
        return index < len(tokens) and tokens[index][1] == value

    def expect(value: str) -> None:
        nonlocal index
        if not peek(value):
            raise TestTargetsError(f"unparseable cfg {text!r}: expected {value!r}")
        index += 1

    def predicate() -> Cfg:
        nonlocal index
        if index >= len(tokens) or tokens[index][0] != "ident":
            raise TestTargetsError(f"unparseable cfg {text!r}: expected a name")
        name = tokens[index][1]
        index += 1
        if name in ("any", "all", "not") and peek("("):
            expect("(")
            operands: list[Cfg] = []
            while not peek(")"):
                operands.append(predicate())
                if not peek(")"):
                    expect(",")
            expect(")")
            if name == "not" and len(operands) != 1:
                raise TestTargetsError(
                    f"unparseable cfg {text!r}: not() takes one predicate"
                )
            return (name, operands)
        if peek("="):
            expect("=")
            if index >= len(tokens) or tokens[index][0] != "string":
                raise TestTargetsError(f"unparseable cfg {text!r}: expected a string")
            value = tokens[index][1][1:-1]
            index += 1
            return ("atom", name, value)
        return ("atom", name, None)

    result = predicate()
    if index != len(tokens):
        raise TestTargetsError(f"unparseable cfg {text!r}: trailing tokens")
    return result


def render_atom(atom: Cfg) -> str:
    return atom[1] if atom[2] is None else f'{atom[1]} = "{atom[2]}"'


def cfg_atoms(node: Cfg) -> set[Cfg]:
    if node[0] == "atom":
        return {node}
    return set().union(*(cfg_atoms(child) for child in node[1])) if node[1] else set()


def evaluate(node: Cfg, assign: Callable[[Cfg], bool]) -> bool:
    if node[0] == "atom":
        return assign(node)
    if node[0] == "not":
        return not evaluate(node[1][0], assign)
    if node[0] == "any":
        return any(evaluate(child, assign) for child in node[1])
    return all(evaluate(child, assign) for child in node[1])


def conjunction(nodes: Iterable[Cfg]) -> Cfg | None:
    items = list(nodes)
    if not items:
        return None
    return items[0] if len(items) == 1 else ("all", items)


def canonical_cfg(node: Cfg | None) -> str | None:
    """Sign a predicate semantically: the minimal sum-of-products over its
    sorted atoms (fewest terms, then fewest literals, then lexicographically
    smallest rendering). `None` means always true; `any()` never true."""

    if node is None:
        return None
    atoms = sorted(cfg_atoms(node), key=render_atom)
    if len(atoms) > MAX_CANONICAL_ATOMS:
        raise TestTargetsError(
            f"cfg has {len(atoms)} atoms; more than {MAX_CANONICAL_ATOMS} is not canonicalized"
        )
    width = len(atoms)
    names = [render_atom(atom) for atom in atoms]
    position = {atom: n for n, atom in enumerate(atoms)}
    true_rows = [
        row
        for row in range(1 << width)
        if evaluate(node, lambda atom: bool(row >> position[atom] & 1))
    ]
    if len(true_rows) == 1 << width:
        return None
    if not true_rows:
        return "any()"
    primes = _prime_implicants(true_rows, width)

    def covers(term: tuple[int, int], row: int) -> bool:
        value, care = term
        return row & care == value

    def literals(term: tuple[int, int]) -> list[str]:
        value, care = term
        rendered = [
            names[bit] if value >> bit & 1 else f"not({names[bit]})"
            for bit in range(width)
            if care >> bit & 1
        ]
        return sorted(rendered)

    def render_term(term: tuple[int, int]) -> str:
        parts = literals(term)
        return parts[0] if len(parts) == 1 else f"all({', '.join(parts)})"

    # Every essential prime implicant is in every minimal cover; search only
    # the rows they leave uncovered.
    rows_to_primes = {row: [p for p in primes if covers(p, row)] for row in true_rows}
    essential = sorted({ps[0] for ps in rows_to_primes.values() if len(ps) == 1})
    remaining = [row for row in true_rows if not any(covers(p, row) for p in essential)]
    optional = [
        p
        for p in primes
        if p not in essential and any(covers(p, row) for row in remaining)
    ]

    def score(chosen: Sequence[tuple[int, int]]) -> tuple[int, int, str]:
        terms = sorted(render_term(term) for term in chosen)
        text = terms[0] if len(terms) == 1 else f"any({', '.join(terms)})"
        return (len(chosen), sum(len(literals(term)) for term in chosen), text)

    best: tuple[int, int, str] | None = None
    for size in range(0, len(optional) + 1):
        for extra in combinations(optional, size):
            if all(any(covers(term, row) for term in extra) for row in remaining):
                key = score(essential + list(extra))
                if best is None or key < best:
                    best = key
        if best is not None:
            return best[2]
    raise TestTargetsError("cfg canonicalization found no cover")  # unreachable


def _prime_implicants(rows: list[int], width: int) -> list[tuple[int, int]]:
    """Quine-McCluskey prime implicants as (value, care-mask) pairs."""

    full = (1 << width) - 1
    current = {(row, full) for row in rows}
    primes: set[tuple[int, int]] = set()
    while current:
        merged: set[tuple[int, int]] = set()
        used: set[tuple[int, int]] = set()
        for value, care in current:
            for bit in range(width):
                mask = 1 << bit
                if (
                    care & mask
                    and value & mask == 0
                    and (value | mask, care) in current
                ):
                    merged.add((value, care & ~mask))
                    used.update(((value, care), (value | mask, care)))
        primes.update(current - used)
        current = merged
    return sorted(primes)


def canonical_cfg_text(text: str) -> str | None:
    return canonical_cfg(parse_cfg(text))


def host_assignment(triple: str) -> Callable[[Cfg], bool]:
    """Truth of platform and profile atoms for a test build on `triple`.
    Features are not handled here; unknown names fail closed."""

    parts = triple.split("-")
    arch = parts[0]
    os_name = (
        "linux"
        if "linux" in parts
        else ("windows" if "windows" in parts else parts[2] if len(parts) > 2 else "")
    )
    if os_name == "darwin":
        os_name = "macos"
    family = "windows" if os_name == "windows" else "unix"
    env = parts[3] if len(parts) > 3 else ""
    if env.startswith("gnu"):
        env = "gnu"
    values = {
        "target_arch": arch,
        "target_os": os_name,
        "target_family": family,
        "target_env": env,
        "target_vendor": parts[1] if len(parts) > 1 else "",
        "target_pointer_width": "32" if arch in ("i686", "armv7", "arm") else "64",
        "target_endian": "little",
    }

    def assign(atom: Cfg) -> bool:
        name, value = atom[1], atom[2]
        if name in PROFILE_ATOMS and value is None:
            return PROFILE_ATOMS[name]
        if name == "unix" and value is None:
            return family == "unix"
        if name == "windows" and value is None:
            return family == "windows"
        if name in values and value is not None:
            return values[name] == value
        raise TestTargetsError(f"cannot evaluate cfg atom {render_atom(atom)!r}")

    return assign


# --------------------------------------------------------------------------
# Workspace reading


class Target:
    """One integration-test target: `source` is relative to its crate."""

    __slots__ = ("crate", "name", "source", "required_features", "ast", "cfg")

    def __init__(
        self,
        crate: str,
        name: str,
        source: str,
        required_features: tuple[str, ...],
        ast: Cfg | None,
    ) -> None:
        self.crate = crate
        self.name = name
        self.source = source
        self.required_features = required_features
        self.ast = ast
        self.cfg = canonical_cfg(ast)

    @property
    def id(self) -> str:
        return f"{self.crate}::{self.name}"


class Crate:
    """A workspace member with its feature graph and test targets."""

    __slots__ = ("name", "directory", "features", "targets")

    def __init__(
        self,
        name: str,
        directory: Path,
        features: dict[str, list[str]],
        targets: list[Target],
    ) -> None:
        self.name = name
        self.directory = directory
        self.features = features
        self.targets = targets


def _load_toml(path: Path) -> dict[str, Any]:
    try:
        return tomllib.loads(path.read_text(encoding="utf-8"))
    except (OSError, tomllib.TOMLDecodeError) as exc:
        raise TestTargetsError(f"cannot read {path}: {exc}") from exc


_INNER_ATTRIBUTE = re.compile(r"#!\[\s*cfg\s*\(")


def file_cfg(text: str) -> Cfg | None:
    """The conjunction of the leading `#![cfg(...)]` inner attributes."""

    position = 0
    found: list[Cfg] = []
    while position < len(text):
        if text[position].isspace():
            position += 1
            continue
        if text.startswith("//", position):
            end = text.find("\n", position)
            position = len(text) if end < 0 else end + 1
            continue
        if text.startswith("/*", position):
            end = text.find("*/", position)
            position = len(text) if end < 0 else end + 2
            continue
        if not text.startswith("#![", position):
            break
        end = _bracket_end(text, position + 2)
        attribute = text[position:end]
        match = _INNER_ATTRIBUTE.match(attribute)
        if match is not None:
            inner = attribute[match.end() : attribute.rindex(")")]
            found.append(parse_cfg(inner))
        position = end
    return conjunction(found)


def _bracket_end(text: str, position: int) -> int:
    depth = 0
    in_string = False
    while position < len(text):
        char = text[position]
        if in_string:
            if char == "\\":
                position += 1
            elif char == '"':
                in_string = False
        elif char == '"':
            in_string = True
        elif char == "[":
            depth += 1
        elif char == "]":
            depth -= 1
            if depth == 0:
                return position + 1
        position += 1
    raise TestTargetsError("unterminated attribute")


def _read_crate(directory: Path) -> Crate:
    manifest = _load_toml(directory / "Cargo.toml")
    package = manifest.get("package") or {}
    name = package.get("name")
    if not isinstance(name, str):
        raise TestTargetsError(f"{directory / 'Cargo.toml'} has no package name")
    features = {k: list(v) for k, v in (manifest.get("features") or {}).items()}
    declared: dict[str, tuple[str, tuple[str, ...]]] = {}
    targets: list[Target] = []
    for entry in manifest.get("test") or []:
        target_name = entry["name"]
        source = entry.get("path", f"tests/{target_name}.rs")
        if not (directory / source).is_file() and "path" not in entry:
            nested = f"tests/{target_name}/main.rs"
            if (directory / nested).is_file():
                source = nested
        declared[source] = (
            target_name,
            tuple(sorted(entry.get("required-features", []))),
        )
    discovered: list[str] = []
    if package.get("autotests", True) and (directory / "tests").is_dir():
        discovered = sorted(
            [
                p.relative_to(directory).as_posix()
                for p in (directory / "tests").glob("*.rs")
            ]
            + [
                p.relative_to(directory).as_posix()
                for p in (directory / "tests").glob("*/main.rs")
            ]
        )
    for source in sorted(set(declared) | set(discovered)):
        if source in declared:
            target_name, required = declared[source]
        else:
            target_name = (
                Path(source).parent.name
                if source.endswith("/main.rs")
                else Path(source).stem
            )
            required = ()
        path = directory / source
        if not path.is_file():
            raise TestTargetsError(
                f"{name}: test target {target_name} has no source {source}"
            )
        targets.append(
            Target(
                name,
                target_name,
                source,
                required,
                file_cfg(path.read_text(encoding="utf-8")),
            )
        )
    targets.sort(key=lambda target: target.name)
    return Crate(name, directory, features, targets)


def read_workspace(root: Path) -> list[Crate]:
    """Every workspace member (or the root package alone) with its targets."""

    manifest = _load_toml(root / "Cargo.toml")
    members = (manifest.get("workspace") or {}).get("members")
    if members:
        directories = [root / member for member in members]
    elif "package" in manifest:
        directories = [root]
    else:
        raise TestTargetsError(f"{root / 'Cargo.toml'} has no members or package")
    return sorted((_read_crate(d) for d in directories), key=lambda crate: crate.name)


def feature_closure(crate: Crate, features: Iterable[str]) -> frozenset[str]:
    """Features enabled by `features` through the crate's own feature graph."""

    enabled: set[str] = set()
    pending = list(features)
    while pending:
        feature = pending.pop()
        if feature in enabled:
            continue
        enabled.add(feature)
        for implied in crate.features.get(feature, []):
            if "/" not in implied and not implied.startswith("dep:"):
                pending.append(implied)
    return frozenset(enabled)


def _satisfied(
    target: Target,
    crate: Crate,
    enabled: frozenset[str],
    platform: Callable[[Cfg], bool],
) -> bool:
    if not set(target.required_features) <= enabled:
        return False
    if target.ast is None:
        return True

    def assign(atom: Cfg) -> bool:
        if atom[1] == "feature" and atom[2] is not None:
            return atom[2] in enabled
        return platform(atom)

    return evaluate(target.ast, assign)


def requirement(crate: Crate, target: Target) -> tuple[str, ...]:
    """The smallest feature set (then lexicographically first) under which the
    target compiles in a dev test build on some platform."""

    mentioned = {
        atom[2]
        for atom in (cfg_atoms(target.ast) if target.ast is not None else set())
        if atom[1] == "feature" and atom[2] is not None and atom[2] in crate.features
    }
    candidates = sorted(mentioned | set(target.required_features))
    platform_atoms = sorted(
        (
            atom
            for atom in (cfg_atoms(target.ast) if target.ast is not None else set())
            if atom[1] != "feature"
        ),
        key=render_atom,
    )
    for atom in platform_atoms:
        if atom[1] not in PLATFORM_NAMES and atom[1] not in PROFILE_ATOMS:
            raise TestTargetsError(
                f"{target.id}: cannot evaluate cfg atom {render_atom(atom)!r}"
            )
    for size in range(len(candidates) + 1):
        for chosen in combinations(candidates, size):
            enabled = feature_closure(crate, chosen)
            if not set(target.required_features) <= enabled:
                continue
            for row in range(1 << len(platform_atoms)):
                truth = {
                    atom: bool(row >> n & 1) for n, atom in enumerate(platform_atoms)
                }

                def platform(atom: Cfg, truth: dict[Cfg, bool] = truth) -> bool:
                    if atom[1] in PROFILE_ATOMS and atom[2] is None:
                        return PROFILE_ATOMS[atom[1]]
                    return truth[atom]

                if _satisfied(target, crate, enabled, platform):
                    return tuple(chosen)
    raise TestTargetsError(f"{target.id}: no feature set satisfies its requirements")


def dependency_features(
    crates: Sequence[Crate], crate_name: str, features: Iterable[str]
) -> frozenset[str]:
    """Every `<dependency>/<feature>` that `features` of `crate_name` enables
    outside the workspace, following workspace crates' own feature graphs."""

    by_name = {crate.name: crate for crate in crates}
    seen: set[tuple[str, str]] = set()
    external: set[str] = set()
    pending = [(crate_name, feature) for feature in features]
    while pending:
        owner, feature = pending.pop()
        if (owner, feature) in seen:
            continue
        seen.add((owner, feature))
        for implied in by_name[owner].features.get(feature, []):
            if implied.startswith("dep:"):
                continue
            if "/" not in implied:
                pending.append((owner, implied))
                continue
            dependency, _, dependency_feature = implied.partition("/")
            dependency = dependency.rstrip("?")
            if dependency in by_name:
                pending.append((dependency, dependency_feature))
            else:
                external.add(f"{dependency}/{dependency_feature}")
    return frozenset(external)


def host_buildable_features(
    crates: Sequence[Crate],
    crate_name: str,
    host: str,
    platform_features: dict[str, str] | None = None,
) -> tuple[str, ...]:
    """The crate's features (never `default`) that can build on `host`: those
    reaching no dependency feature whose platform cfg is false there."""

    table = (
        PLATFORM_DEPENDENCY_FEATURES if platform_features is None else platform_features
    )
    platform = host_assignment(host)
    crate = next(crate for crate in crates if crate.name == crate_name)
    buildable = []
    for feature in sorted(crate.features):
        if feature == "default":
            continue
        reached = dependency_features(crates, crate_name, [feature])
        if all(
            evaluate(parse_cfg(table[name]), platform)
            for name in reached
            if name in table
        ):
            buildable.append(feature)
    return tuple(buildable)


def derive_matrix(crates: Iterable[Crate]) -> list[tuple[str, tuple[str, ...]]]:
    """Every distinct (crate, requirement set), sorted."""

    return sorted(
        {
            (crate.name, requirement(crate, target))
            for crate in crates
            for target in crate.targets
        }
    )


def render_matrix(
    entries: Iterable[tuple[str, tuple[str, ...]]],
    extras: Iterable[tuple[str, tuple[str, ...]]] = (),
) -> str:
    lines = [
        "# Generated; do not edit. `[[entry]]`: every distinct feature set a workspace",
        "# test target requires (Cargo `required-features` plus file-level",
        "# `#![cfg(...)]`), written by `python3 scripts/lib/test_targets.py",
        "# --write-matrix`. `[[extra]]`: the smallest sets under which tests behind",
        "# item-level `#[cfg(feature = ...)]` that no target requires are built,",
        "# derived from test listings by `scripts/test-feature-complete.sh",
        "# --write-matrix`. The feature-complete gate runs each set's tests that the",
        "# workspace gate cannot; scripts/check-test-target-coverage.py fails on",
        "# `[[entry]]` drift and stale `[[extra]]` sets, the gate on `[[extra]]` drift.",
    ]
    for table, rows in (("entry", entries), ("extra", extras)):
        for crate, features in sorted(set(rows)):
            lines += [
                "",
                f"[[{table}]]",
                f"crate = {json.dumps(crate)}",
                f"features = {json.dumps(list(features))}",
            ]
    return "\n".join(lines) + "\n"


def load_matrix(path: Path) -> list[tuple[str, tuple[str, ...]]]:
    data = _load_toml(path)
    return sorted(
        (entry["crate"], tuple(entry["features"])) for entry in data.get("entry", [])
    )


def load_extra_sets(path: Path) -> list[tuple[str, tuple[str, ...]]]:
    data = _load_toml(path)
    return sorted(
        (entry["crate"], tuple(entry["features"])) for entry in data.get("extra", [])
    )


def load_allowlist(path: Path) -> list[dict[str, str]]:
    data = _load_toml(path)
    return [dict(entry) for entry in data.get("entry", [])]


# --------------------------------------------------------------------------
# Coverage


def _index(crates: Sequence[Crate]) -> dict[str, tuple[Crate, Target]]:
    return {target.id: (crate, target) for crate in crates for target in crate.targets}


def _entry_target(
    entry_id: str, targets: dict[str, tuple[Crate, Target]]
) -> str | None:
    parts = entry_id.split("::")
    if len(parts) >= 2 and "::".join(parts[:2]) in targets:
        return "::".join(parts[:2])
    return None


def check_coverage(
    crates: Sequence[Crate],
    workspace_features: dict[str, frozenset[str]],
    matrix: Sequence[tuple[str, tuple[str, ...]]],
    allowlist: Sequence[dict[str, str]],
    host: str,
    extras: Sequence[tuple[str, tuple[str, ...]]] = (),
) -> tuple[list[str], list[str]]:
    """Return (failures, targets only the feature-complete gate covers).
    `extras` are the gate-derived extra sets; only their static validity is
    checked here (the gate derives them again from test listings)."""

    failures: list[str] = []
    platform = host_assignment(host)
    derived = derive_matrix(crates)
    committed = sorted(set(matrix))
    if derived != committed:
        added = sorted(set(derived) - set(committed))
        removed = sorted(set(committed) - set(derived))
        failures.append(
            "feature matrix drift (run `python3 scripts/lib/test_targets.py --write-matrix`): "
            f"source-only {added}, matrix-only {removed}"
        )
    by_name = {crate.name: crate for crate in crates}
    for crate_name, features in extras:
        crate = by_name.get(crate_name)
        if crate is None:
            failures.append(
                f"stale extra set {crate_name} {list(features)}: no such crate"
            )
        elif not features or any(
            f == "default" or f not in crate.features for f in features
        ):
            failures.append(
                f"stale extra set {crate_name} {list(features)}: not declared features"
            )
        elif (crate_name, tuple(features)) in set(derived):
            failures.append(
                f"redundant extra set {crate_name} {list(features)}: a target requires it"
            )
    targets = _index(crates)
    excluded: set[str] = set()
    applies: dict[int, bool] = {}
    for n, entry in enumerate(allowlist):
        if entry.get("class") != "platform-excluded":
            continue
        predicate = entry.get("excluded_on")
        if not isinstance(predicate, str) or not predicate.strip():
            failures.append(
                f"platform-excluded entry {entry.get('id')!r} needs an excluded_on host predicate"
            )
            continue
        applies[n] = evaluate(parse_cfg(predicate), platform)
        if applies[n]:
            excluded.add(str(entry.get("id")))
    gate_only: list[str] = []
    covered_on_host: dict[str, bool] = {}
    for target_id, (crate, target) in sorted(targets.items()):
        workspace = feature_closure(
            crate, workspace_features.get(crate.name, frozenset())
        )
        by_workspace = _satisfied(target, crate, workspace, platform)
        # The gate runs a target only under its own requirement set.
        needed = requirement(crate, target)
        by_matrix = (crate.name, needed) in committed and _satisfied(
            target, crate, feature_closure(crate, needed), platform
        )
        covered_on_host[target_id] = by_workspace or by_matrix
        if by_workspace:
            continue
        if by_matrix:
            gate_only.append(target_id)
        elif target_id not in excluded:
            failures.append(
                f"{target_id} is not covered by the workspace gate or the feature matrix "
                f"(requires {list(requirement(crate, target))}"
                f"{', cfg ' + target.cfg if target.cfg else ''})"
            )
    for n, entry in enumerate(allowlist):
        entry_id = str(entry.get("id", ""))
        entry_class = entry.get("class")
        if entry_class not in ALLOWLIST_CLASSES:
            failures.append(
                f"allowlist entry {entry_id!r} has unknown class {entry_class!r}"
            )
            continue
        if not str(entry.get("reason", "")).strip():
            failures.append(f"allowlist entry {entry_id!r} has no reason")
            continue
        target_id = _entry_target(entry_id, targets)
        parts = entry_id.split("::")
        if (
            target_id is None
            and entry_class != "platform-excluded"
            and len(parts) >= 3
            and parts[1] == "lib"
            and all(parts[2:])
            and parts[0] in by_name
        ):
            crate = by_name[parts[0]]
            manifest = _load_toml(crate.directory / "Cargo.toml")
            library = manifest.get("lib") or {}
            source = crate.directory / library.get("path", "src/lib.rs")
            if (
                ("lib" in manifest or manifest["package"].get("autolib", True))
                and library.get("test", True)
                and source.is_file()
            ):
                # Exact library tests are checked for staleness by the runtime
                # skip contract; integration-target coverage is unchanged.
                target_id = "::".join(parts[:2])
        if target_id is None:
            failures.append(f"stale allowlist entry {entry_id!r}: no such test target")
            continue
        # The gate never runs an opt-in experiment, so its entry excludes one
        # test; nothing else may be excluded.
        if (entry_class == "opt-in-experiment") != bool(entry.get("exclude")) or (
            entry.get("exclude") and entry_id == target_id
        ):
            failures.append(
                f"allowlist entry {entry_id!r}: an opt-in-experiment entry must set "
                "exclude = true for a single test, and only such an entry may exclude"
            )
            continue
        if entry_class == "platform-excluded":
            if n not in applies:
                continue
            _, target = targets[target_id]
            has_platform = target.ast is not None and any(
                atom[1] in PLATFORM_NAMES for atom in cfg_atoms(target.ast)
            )
            if entry_id != target_id or not has_platform:
                failures.append(
                    f"stale allowlist entry {entry_id!r}: target has no platform cfg"
                )
            elif applies[n] and covered_on_host[target_id]:
                failures.append(
                    f"stale allowlist entry {entry_id!r}: target is covered on {host}"
                )
        elif entry_id == target_id and target_id not in gate_only:
            # Single tests in workspace-run targets can be gated item by item
            # and run by the feature-complete gate; a whole target cannot.
            failures.append(
                f"stale allowlist entry {entry_id!r}: the feature-complete gate does not run {target_id}"
            )
    return failures, gate_only


_GROUPED_TEST_GLOBAL_MUTATION_PATTERNS: tuple[tuple[str, re.Pattern[str]], ...] = (
    ("std::env::set_var", re.compile(r"(?<!\.)\b(?:(?:std::)?env::)?set_var\s*\(")),
    ("std::env::remove_var", re.compile(r"(?<!\.)\b(?:(?:std::)?env::)?remove_var\s*\(")),
    ("configure_runtime", re.compile(r"\bconfigure_runtime\s*\(")),
    ("std::env::set_current_dir", re.compile(r"(?<!\.)\b(?:(?:std::)?env::)?set_current_dir\s*\(")),
)
_GROUPED_TEST_EXCLUDED_DIRS = frozenset({"support", "fixtures"})


def check_grouped_test_isolation(root: Path) -> list[str]:
    """Reject process-global mutation calls inside grouped engine test crates.

    Grouped crates under `src/rust/crates/fathomdb-engine/tests/<group>/` share
    one OS process; tests that mutate process-global state must live in a
    standalone `tests/<name>.rs` binary to prevent cross-test flakiness.
    """
    tests_dir = root / "src" / "rust" / "crates" / "fathomdb-engine" / "tests"
    if not tests_dir.is_dir():
        return []
    failures: list[str] = []
    for group_dir in sorted(p for p in tests_dir.iterdir() if p.is_dir()):
        if group_dir.name in _GROUPED_TEST_EXCLUDED_DIRS:
            continue
        if not (group_dir / "main.rs").is_file():
            continue
        for rs_path in sorted(group_dir.rglob("*.rs")):
            rel = rs_path.relative_to(tests_dir).as_posix()
            for lineno, line in enumerate(
                rs_path.read_text(encoding="utf-8", errors="replace").splitlines(),
                start=1,
            ):
                code = line.split("//", 1)[0]
                if not code.strip():
                    continue
                for label, pattern in _GROUPED_TEST_GLOBAL_MUTATION_PATTERNS:
                    if pattern.search(code):
                        failures.append(
                            f"grouped engine test {rel}:{lineno} calls `{label}` "
                            f"(move to a standalone tests/<name>.rs binary to avoid cross-test races)"
                        )
    return failures


def host_triple() -> str:
    output = subprocess.run(
        ["rustc", "-vV"], cwd=REPO_ROOT, check=True, capture_output=True, text=True
    ).stdout
    for line in output.splitlines():
        if line.startswith("host:"):
            return line.split(":", 1)[1].strip()
    raise TestTargetsError("rustc -vV reported no host")


def workspace_features(root: Path, host: str) -> dict[str, frozenset[str]]:
    """Per-member features `cargo test --workspace` enables on `host`."""

    completed = subprocess.run(
        [
            "cargo",
            "metadata",
            "--format-version",
            "1",
            "--offline",
            "--filter-platform",
            host,
        ],
        cwd=root,
        check=False,
        capture_output=True,
        text=True,
    )
    if completed.returncode != 0:
        raise TestTargetsError(f"cargo metadata failed:\n{completed.stderr}")
    metadata = json.loads(completed.stdout)
    members = set(metadata["workspace_members"])
    names = {package["id"]: package["name"] for package in metadata["packages"]}
    return {
        names[node["id"]]: frozenset(node["features"])
        for node in metadata["resolve"]["nodes"]
        if node["id"] in members
    }


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--root", type=Path, default=REPO_ROOT)
    parser.add_argument("--write-matrix", action="store_true")
    args = parser.parse_args(argv)
    try:
        crates = read_workspace(args.root)
        if args.write_matrix:
            path = args.root / "scripts" / "test-feature-matrix.toml"
            # The extra sets come from test listings, not source; keep them.
            extras = load_extra_sets(path) if path.is_file() else []
            path.write_text(
                render_matrix(derive_matrix(crates), extras), encoding="utf-8"
            )
            print(f"wrote {path}")
            return 0
        for crate in crates:
            for target in crate.targets:
                print(
                    f"{target.id}\t{list(requirement(crate, target))}\t{target.cfg or ''}"
                )
        return 0
    except TestTargetsError as exc:
        print(f"test-targets: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
