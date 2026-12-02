// 0.8.34 Slice 20 (HITL-1) TypeScript opt-in `Engine.open(..., { migrate, migrateBackupDir })` tests.

import test from "node:test";
import assert from "node:assert/strict";
import { copyFileSync, mkdtempSync, readdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import {
  DatabaseLockedError,
  Engine,
  IncompatibleSchemaVersionError,
  StorageError,
} from "../src/index.js";

const __dirname = dirname(fileURLToPath(import.meta.url));
const FIXTURES_DIR = resolve(__dirname, "../../../../dev/fixtures");
const GOLDEN_V37 = join(FIXTURES_DIR, "golden-0.8.30-schema37.sqlite");
const GOLDEN_V39 = join(FIXTURES_DIR, "golden-0.8.32-schema39.sqlite");

test("Engine.open defaults to CurrentOnly refusal and migrate=true requires migrateBackupDir", async () => {
  const dir = mkdtempSync(join(tmpdir(), "fathomdb-ts-migrate-refuse-"));
  const db = join(dir, "golden39.sqlite");
  copyFileSync(GOLDEN_V39, db);

  await assert.rejects(
    () => Engine.open(db),
    (err: unknown) => err instanceof IncompatibleSchemaVersionError,
  );

  await assert.rejects(
    () => Engine.open(db, { migrate: true }),
    (err: unknown) => err instanceof StorageError,
  );
});

test("Engine.open with migrate=true upgrades 39 -> 40 and populates openReport", async () => {
  const dir = mkdtempSync(join(tmpdir(), "fathomdb-ts-migrate-39-"));
  const db = join(dir, "golden39.sqlite");
  const backupDir = join(dir, "backups");
  copyFileSync(GOLDEN_V39, db);

  const engine = await Engine.open(db, { migrate: true, migrateBackupDir: backupDir });
  try {
    const report = engine.openReport();
    assert.equal(report.schemaVersionBefore, 39);
    assert.equal(report.schemaVersionAfter, 40);
    assert.equal(report.migrationSteps.length, 1);
    assert.equal(report.migrationSteps[0]?.stepId, 40);
  } finally {
    await engine.close();
  }

  assert.equal(readdirSync(backupDir).length, 2);

  const reopened = await Engine.open(db, { migrate: true, migrateBackupDir: backupDir });
  try {
    const report = reopened.openReport();
    assert.equal(report.schemaVersionBefore, 40);
    assert.equal(report.schemaVersionAfter, 40);
    assert.equal(report.migrationSteps.length, 0);
  } finally {
    await reopened.close();
  }
  assert.equal(readdirSync(backupDir).length, 2);
});

test("Engine.open with migrate=true upgrades 37 -> 40 multi-hop with single backup", async () => {
  const dir = mkdtempSync(join(tmpdir(), "fathomdb-ts-migrate-37-"));
  const db = join(dir, "golden37.sqlite");
  const backupDir = join(dir, "backups");
  copyFileSync(GOLDEN_V37, db);

  const engine = await Engine.open(db, { migrate: true, migrateBackupDir: backupDir });
  try {
    const report = engine.openReport();
    assert.equal(report.schemaVersionBefore, 37);
    assert.equal(report.schemaVersionAfter, 40);
    assert.deepEqual(
      report.migrationSteps.map((s) => s.stepId),
      [38, 39, 40],
    );
  } finally {
    await engine.close();
  }

  assert.equal(readdirSync(backupDir).length, 2);

  const reopened = await Engine.open(db);
  try {
    const report = reopened.openReport();
    assert.equal(report.schemaVersionBefore, 40);
    assert.equal(report.schemaVersionAfter, 40);
  } finally {
    await reopened.close();
  }
});

test("Engine.open with migrate=true rejects empty backup dir, parent collision, and locked DB", async () => {
  const dir = mkdtempSync(join(tmpdir(), "fathomdb-ts-migrate-neg-"));
  const db = join(dir, "golden39.sqlite");
  copyFileSync(GOLDEN_V39, db);

  await assert.rejects(
    () => Engine.open(db, { migrate: true, migrateBackupDir: "" }),
    (err: unknown) => err instanceof StorageError,
  );
  await assert.rejects(
    () => Engine.open(db, { migrate: true, migrateBackupDir: dir }),
    (err: unknown) => err instanceof StorageError,
  );

  const liveDb = join(dir, "live40.sqlite");
  const backupDir = join(dir, "backups");
  const live = await Engine.open(liveDb);
  try {
    await assert.rejects(
      () => Engine.open(liveDb, { migrate: true, migrateBackupDir: backupDir }),
      (err: unknown) => err instanceof DatabaseLockedError,
    );
  } finally {
    await live.close();
  }
});
