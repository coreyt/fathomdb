// Slice 40 (DAY2-OPS / HITL-5): TypeScript SDK behavioral & negative tests
// for Engine.backup and Engine.compact through fathomdb-napi.

import test from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, realpathSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

import { Engine, read, type BackupReport, type CompactReport } from "../src/index.js";
import { freshDbPath } from "./helpers.js";

test("Engine.backup creates verified hot snapshot and sha256 sidecar", async () => {
  const dbPath = freshDbPath();
  const outPath = join(dirname(dbPath), "snapshot.sqlite");

  const engine = await Engine.open(dbPath);
  try {
    await engine.write(
      Array.from({ length: 8 }, (_, idx) => ({
        kind: "node" as const,
        logicalId: `ts-node-${idx}`,
        body: `payload-${idx} ${"x".repeat(2048)}`,
        sourceId: "test:slice40-ts",
      })),
    );

    const report: BackupReport = await engine.backup(outPath);
    const normalizePath = (value: string): string =>
      process.platform === "win32" ? value.replace(/^\\\\\?\\/, "") : value;
    assert.equal(normalizePath(report.path), normalizePath(realpathSync(outPath)));
    assert.equal(report.bytes, statSync(outPath).size);
    assert.ok(report.bytes > 0);
    assert.ok(report.schemaVersion >= 40);

    const expectedSha = createHash("sha256").update(readFileSync(outPath)).digest("hex");
    assert.equal(report.sha256, expectedSha);

    const sidecarPath = `${outPath}.sha256`;
    assert.ok(existsSync(sidecarPath));
    assert.ok(readFileSync(sidecarPath, "utf8").trim().startsWith(expectedSha));
    assert.ok(!existsSync(`${outPath}.part`));
    assert.ok(!existsSync(`${outPath}.sha256.part`));
  } finally {
    await engine.close();
  }

  const snap = await Engine.open(outPath, { createIfMissing: false });
  try {
    const node = await read.get(snap, "ts-node-0");
    assert.ok(node !== null);
    assert.equal(node.logicalId, "ts-node-0");
  } finally {
    await snap.close();
  }
});

test("Engine.backup refuses existing target, .part, symlink, NUL byte, and closed engine", async () => {
  const dbPath = freshDbPath();
  const dir = dirname(dbPath);
  const engine = await Engine.open(dbPath);
  try {
    await engine.write([
      {
        kind: "node",
        logicalId: "neg-0",
        body: "seed",
        sourceId: "test:slice40-ts",
      },
    ]);

    const existing = join(dir, "existing.sqlite");
    writeFileSync(existing, "preexisting");
    await assert.rejects(() => engine.backup(existing));
    assert.equal(readFileSync(existing, "utf8"), "preexisting");

    const withPart = join(dir, "with-part.sqlite");
    const partPath = `${withPart}.part`;
    writeFileSync(partPath, "stale-part");
    await assert.rejects(() => engine.backup(withPart));
    assert.equal(readFileSync(partPath, "utf8"), "stale-part");

    if (process.platform !== "win32") {
      const linkPath = join(dir, "link.sqlite");
      symlinkSync(join(dir, "nonexistent-target.sqlite"), linkPath);
      await assert.rejects(() => engine.backup(linkPath));
    }

    await assert.rejects(() => engine.backup(join(dir, "bad\0path.sqlite")));
  } finally {
    await engine.close();
  }

  await assert.rejects(() => engine.backup(join(dir, "after-close.sqlite")));
});

test("Engine.compact reclaims freelist pages incrementally and validates maxPages", async () => {
  const dbPath = freshDbPath();
  const engine = await Engine.open(dbPath);
  try {
    await engine.write(
      Array.from({ length: 40 }, (_, idx) => ({
        kind: "node" as const,
        logicalId: `churn-${idx}`,
        body: `churn-${idx} ${"y".repeat(2048)}`,
        sourceId: "test:slice40-ts-churn",
      })),
    );
    await engine.eraseSource("test:slice40-ts-churn");

    const zeroReport: CompactReport = await engine.compact(0);
    assert.equal(zeroReport.autoVacuumMode, "incremental");
    assert.equal(zeroReport.pagesReclaimed, 0);

    const report: CompactReport = await engine.compact(4096);
    assert.equal(report.autoVacuumMode, "incremental");
    assert.ok(report.freelistBefore >= report.freelistAfter);
    assert.equal(report.pagesReclaimed, report.pageCountBefore - report.pageCountAfter);
    assert.ok(report.pagesReclaimed > 0);

    await assert.rejects(() => engine.compact(-1), RangeError);
    await assert.rejects(() => engine.compact(1.5), RangeError);
    await assert.rejects(() => engine.compact(0x1_0000_0000), RangeError);
    await assert.rejects(() => engine.compact("10" as unknown as number), TypeError);
    await assert.rejects(() => engine.compact(true as unknown as number), TypeError);
  } finally {
    await engine.close();
  }

  await assert.rejects(() => engine.compact());
});
