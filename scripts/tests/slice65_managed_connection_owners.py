#!/usr/bin/env python3
"""Close Engine-managed SQLite opener categories across current Rust owners."""

import argparse
from collections import Counter
from functools import lru_cache
import hashlib
import json
import os
from pathlib import Path
import re

from rust_source_lex import braced_item_span, outer_attributes, rust_mask


ROLES = ("Writer", "ReaderWorker", "ProjectionDispatcher", "ProjectionWorker", "RuntimeProbe")
EXPECTED_CALLS = Counter({
    ("open.rs", "open_managed_connection", "Writer"): 1,
    ("open.rs", "open_managed_connection", "ReaderWorker"): 1,
    ("projection_worker.rs", "open_runtime_connection", "ProjectionDispatcher"): 1,
    ("projection_worker.rs", "open_runtime_connection", "ProjectionWorker"): 1,
    ("projection_worker.rs", "open_runtime_connection", "RuntimeProbe"): 1,
    ("projection_commit.rs", "open_runtime_connection", "ProjectionWorker"): 1,
    ("wal_runtime.rs", "open_managed_connection", "RuntimeProbe"): 2,
    ("read_api.rs", "open_managed_connection", "RuntimeProbe"): 1,
    ("connection_runtime.rs", "open_runtime_connection", "RuntimeProbe"): 2,
    ("connection_runtime.rs", "open_managed_connection", "category"): 1,
})
CALL = re.compile(r"\b(open_managed_connection|open_runtime_connection)\s*\(")
CLASSIFIED_CALL = re.compile(
    r"\b(?:(open_managed_connection)\s*\(\s*[^,]+,\s*"
    r"|(open_runtime_connection)\s*\(\s*[^,]+,\s*[^,]+,\s*)"
    r"(?:#\[cfg[^\]]*\]\s*)?(?:ManagedConnectionCategory::(\w+)|(category))\s*,",
    re.S,
)
RAW_OPEN = re.compile(r"(?<![A-Za-z0-9_])Connection::(open\w*)\s*\(")
FUNCTION = re.compile(r"(?m)^(?:pub(?:\([^)]*\))?\s+)?fn\s+(\w+)\s*\(")
RO_FLAGS = (
    "rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY|"
    "rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX|"
    "rusqlite::OpenFlags::SQLITE_OPEN_URI,"
)
EXPECTED_RAW_OPENS = Counter({
    # Per-call private property FTS corpus: no database path or persistent-store role.
    # Exact owner, constructor, empty arguments and count; file opens remain forbidden.
    ("search.rs", "open_historical_property_corpus", "open_in_memory", ""): 1,
    ("connection_runtime.rs", "open_managed_connection", "open", "path"): 1,
    ("open.rs", "read_effective_schema_version", "open_with_flags", "read_only_sqlite_uri(path)," + RO_FLAGS): 1,
    # Pre-runtime persisted-policy probe: read-only, local RAII scope, no returned
    # connection or managed runtime lifetime. Exact owner and flags remain audited.
    ("erasure_maintenance.rs", "validate_policy_before_open", "open_with_flags", "path,rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY"): 1,
    # Slice 103 shares WAL admission across truncate and owed-erasure recovery.
    ("operator/data_plane.rs", "open_recovery_connection", "open_with_flags", "immutable_sqlite_uri(&canonical_path)," + RO_FLAGS): 1,
    ("operator/data_plane.rs", "open_recovery_connection", "open_with_flags", "sqlite_uri(&canonical_path,\"mode=rw\"),rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE|rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX|rusqlite::OpenFlags::SQLITE_OPEN_URI,"): 1,
    ("operator/data_plane.rs", "validate_effective_recovery_schema", "open_with_flags", "read_only_sqlite_uri(path)," + RO_FLAGS): 1,
    ("operator/data_plane.rs", "inspect_data_plane_integrity", "open_with_flags", "immutable_sqlite_uri(&canonical_path),OpenFlags::SQLITE_OPEN_READ_ONLY|OpenFlags::SQLITE_OPEN_NO_MUTEX|OpenFlags::SQLITE_OPEN_URI,"): 1,
    ("operator/data_plane.rs", "inspect_data_plane_integrity", "open_with_flags", "read_only_sqlite_uri(&canonical_path),OpenFlags::SQLITE_OPEN_READ_ONLY|OpenFlags::SQLITE_OPEN_NO_MUTEX|OpenFlags::SQLITE_OPEN_URI,"): 1,
    # 0.8.34 Slice 20 un-gated offline Schema 37..=39 -> 40 migration runner (read-only preflights, history probe, restore verify, and exclusive-locked upgrade connection).
    ("migration_runner.rs", "restore_migration_backup", "open_with_flags", "immutable_uri(&part_path)," + RO_FLAGS): 1,
    ("migration_runner.rs", "read_migration_history", "open_with_flags", "read_only_sqlite_uri(&canonical_db)," + RO_FLAGS): 1,
    ("migration_runner.rs", "read_migration_history", "open_with_flags", "immutable_uri(&canonical_db)," + RO_FLAGS): 1,
    ("migration_runner.rs", "run_stage2_readonly_preflights", "open_with_flags", "immutable_uri(canonical_path)," + RO_FLAGS): 1,
    ("migration_runner.rs", "run_stage2_readonly_preflights", "open_with_flags", "read_only_sqlite_uri(canonical_path)," + RO_FLAGS): 1,
    ("migration_runner.rs", "open_hardened_rw_connection", "open_with_flags", "sqlite_uri(canonical_path,\"mode=rw\"),rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE|rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX|rusqlite::OpenFlags::SQLITE_OPEN_URI,"): 1,
    # 0.8.34 Slice 30 streaming logical export/import v2 (read-only export snapshot + exclusive-locked staged import target).
    ("logical_export_v2.rs", "export_under_lock", "open_with_flags", "read_only_sqlite_uri(canonical_db)," + RO_FLAGS): 1,
    ("logical_export_v2.rs", "export_under_lock", "open_with_flags", "immutable_uri(canonical_db)," + RO_FLAGS): 1,
    ("logical_export_v2.rs", "build_and_verify_staged_db", "open_with_flags", "sqlite_uri(part_path,\"mode=rw\"),rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE|rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX|rusqlite::OpenFlags::SQLITE_OPEN_URI,"): 1,
    # 0.8.34 Slice 40 Day-2 ops (hot backup immutable verify, verify-export immutable verify, offline compact preflight + RW).
    ("day2_ops.rs", "verify_backup_part_integrity", "open_with_flags", "immutable_uri(part_path)," + RO_FLAGS): 1,
    ("day2_ops.rs", "verify_export_file", "open_with_flags", "immutable_uri(&sqlite_probe_path)," + RO_FLAGS): 1,
    ("day2_ops.rs", "compact_offline", "open_with_flags", "read_only_sqlite_uri(&canonical_path)," + RO_FLAGS): 1,
    ("day2_ops.rs", "compact_offline", "open_with_flags", "sqlite_uri(&canonical_path,\"mode=rw\"),rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE|rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX|rusqlite::OpenFlags::SQLITE_OPEN_URI,"): 1,
})


def production(source: str) -> str:
    source = re.sub(r"(?ms)^#\[cfg\(test\)\]\s*\nmod \w+ \{.*?^}\s*\n?", "", source)
    if not re.search(r"#\[\s*test\s*\]", source):
        return re.sub(r"(?m)//[^\n]*", "", source)
    code = rust_mask(source, literals=True)
    test_spans = []
    for match in FUNCTION.finditer(code):
        if "#[test]" in outer_attributes(source, match.start()):
            # Rust's built-in #[test] removes the function from ordinary builds.
            # Comments/literals cannot impersonate this attribute or its braces.
            start = list(re.finditer(r"#\[\s*test\s*\]", code[:match.start()]))[-1].start()
            _, end = braced_item_span(source, match.start())
            test_spans.append((start, end))
    for start, end in reversed(test_spans):
        source = source[:start] + "\n" * source[start:end].count("\n") + source[end:]
    return re.sub(r"(?m)//[^\n]*", "", source)


def source_inventory(
    src: Path,
    overrides: dict[str, Path] | None = None,
    cache_file: Path | None = None,
) -> dict[str, str]:
    overrides = overrides or {}
    cache: dict[str, str] = {}
    cache_dirty = False
    if cache_file is not None and cache_file.is_file():
        try:
            loaded = json.loads(cache_file.read_text(encoding="utf-8"))
            if isinstance(loaded, dict):
                cache = loaded
        except (OSError, json.JSONDecodeError):
            cache = {}

    root = overrides.get("lib.rs", src / "lib.rs").read_text()
    test_modules = set(re.findall(r"#\[cfg\(test\)\]\s*\nmod\s+(\w+);", root))
    excluded = {f"{name}.rs" for name in test_modules}
    result: dict[str, str] = {}
    for path in sorted(src.rglob("*.rs")):
        rel = path.relative_to(src).as_posix()
        if rel in excluded or ("unit_tests" in test_modules and rel.startswith("unit_tests/")):
            continue
        raw = overrides.get(rel, path).read_text()
        if cache_file is not None:
            digest = hashlib.sha256(raw.encode("utf-8")).hexdigest()
            cached = cache.get(digest)
            if cached is None:
                cached = production(raw)
                cache[digest] = cached
                cache_dirty = True
            result[rel] = cached
        else:
            result[rel] = production(raw)

    if cache_file is not None and cache_dirty:
        tmp = cache_file.with_name(f"{cache_file.name}.{os.getpid()}.tmp")
        tmp.write_text(json.dumps(cache), encoding="utf-8")
        tmp.replace(cache_file)
    return result


def raw_call_args(source: str, start: int) -> str:
    depth = 1
    end = start
    while depth:
        if source[end] == "(":
            depth += 1
        elif source[end] == ")":
            depth -= 1
        end += 1
    return re.sub(r"\s+", "", source[start:end - 1])


@lru_cache(maxsize=512)
def _scan_file_calls(
    path: str, source: str
) -> tuple[tuple[tuple[str, str, str], ...], tuple[tuple[str, str, str, str], ...], tuple[str, ...]]:
    matched_starts = set()
    calls: list[tuple[str, str, str]] = []
    raw_sites: list[tuple[str, str, str, str]] = []
    file_errors: list[str] = []
    for match in CLASSIFIED_CALL.finditer(source):
        prefix = source[max(0, match.start() - 16):match.start()]
        if re.search(r"\bfn\s*$", prefix):
            continue
        opener = match.group(1) or match.group(2)
        role = match.group(3) or match.group(4)
        calls.append((path, opener, role))
        matched_starts.add(match.start())
    for match in CALL.finditer(source):
        prefix = source[max(0, match.start() - 16):match.start()]
        if re.search(r"\bfn\s*$", prefix):
            continue
        if match.start() not in matched_starts:
            file_errors.append(f"unclassified managed opener call in {path}")
    for match in RAW_OPEN.finditer(source):
        functions = list(FUNCTION.finditer(source, 0, match.start()))
        function = functions[-1].group(1) if functions else "<module>"
        raw_sites.append((path, function, match.group(1), raw_call_args(source, match.end())))
    return tuple(calls), tuple(raw_sites), tuple(file_errors)


def owner_errors(sources: dict[str, str]) -> list[str]:
    errors = []
    wal = sources.get("wal_runtime.rs", "")
    enum = re.search(r"(?ms)^pub\(crate\) enum ManagedConnectionCategory \{(.*?)^}", wal)
    variants = tuple(re.findall(r"(?m)^\s+(\w+),\s*$", enum.group(1))) if enum else ()
    if variants != ROLES:
        errors.append(f"WAL runtime category enum differs: {variants!r}")
    if "ManagedConnectionCategory" in sources.get("lib.rs", ""):
        errors.append("root carries managed connection category")

    connection = sources.get("connection_runtime.rs", "")
    factory = re.search(r"(?ms)^pub\(crate\) fn open_managed_connection\(.*?^}", connection)
    factory_body = factory.group() if factory else ""
    registration = factory_body.find("managed_connections.record_open(category);")
    raw_open = factory_body.find("Connection::open(path)")
    if ("category: ManagedConnectionCategory" not in factory_body or registration < 0
            or raw_open < 0 or registration > raw_open):
        errors.append("managed factory lacks typed category registration before SQLite open")
    runtime = re.search(r"(?ms)^pub\(crate\) fn open_runtime_connection\(.*?^}", connection)
    runtime_body = runtime.group() if runtime else ""
    if ("category: ManagedConnectionCategory" not in runtime_body
            or not re.search(r"open_managed_connection\(\s*path,\s*(?:#\[cfg[^\]]*\]\s*)?category,\s*"
                             r"(?:#\[cfg[^\]]*\]\s*)?managed_connections,", runtime_body, re.S)):
        errors.append("runtime opener does not forward typed category to managed factory")

    calls = Counter()
    raw_sites = Counter()
    for path, source in sources.items():
        file_calls, file_raw_sites, file_errors = _scan_file_calls(path, source)
        calls.update(file_calls)
        raw_sites.update(file_raw_sites)
        errors.extend(file_errors)
    if calls != EXPECTED_CALLS:
        missing = EXPECTED_CALLS - calls
        unexpected = calls - EXPECTED_CALLS
        errors.append(f"managed call inventory differs: missing={dict(missing)!r} unexpected={dict(unexpected)!r}")
    if raw_sites != EXPECTED_RAW_OPENS:
        missing = EXPECTED_RAW_OPENS - raw_sites
        unexpected = raw_sites - EXPECTED_RAW_OPENS
        errors.append(f"direct SQLite open outside sole audited factory or scoped standalone probes: missing={dict(missing)!r} unexpected={dict(unexpected)!r}")
    return errors


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("src", type=Path)
    parser.add_argument("--override", action="append", default=[], metavar="RELATIVE=PATH")
    parser.add_argument("--cache-file", type=Path, default=None)
    args = parser.parse_args()
    overrides = {}
    for item in args.override:
        name, sep, path = item.partition("=")
        if not sep:
            parser.error(f"invalid override {item!r}")
        overrides[name] = Path(path)
    errors = owner_errors(source_inventory(args.src, overrides, cache_file=args.cache_file))
    for error in errors:
        print(error)
    return bool(errors)


if __name__ == "__main__":
    raise SystemExit(main())
