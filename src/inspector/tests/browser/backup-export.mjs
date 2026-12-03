import { installedWorkspace } from "./installed-harness.mjs";
import { boundedExecFileSync, closeBrowserBounded, stopChildBounded } from "./helpers.mjs";
import test from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { access, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { createInterface } from "node:readline";

const root = resolve(import.meta.dirname, "../../../..");
const { chromium } = await import(
  pathToFileURL(
    process.env.INSPECTOR_PLAYWRIGHT ??
      "/home/coreyt/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright/index.mjs",
  ),
);

async function workspace(action, fixture = "linked", flags = []) {
  if (process.env.INSPECTOR_QUALIFY_BINARY) {
    return installedWorkspace(
      (page, _child, _iter, meta) => action(page, meta.dir),
      fixture,
      flags,
      false,
    );
  }
  const dir = await mkdtemp(`${tmpdir()}/inspector-backup-export-`);
  let child, browser;
  try {
    const db = boundedExecFileSync(
      `${root}/target/debug/examples/fixture`,
      [dir, fixture],
      { encoding: "utf8" },
      120000,
    ).trim();
    child = spawn(
      `${root}/target/debug/examples/driver`,
      [db, `${root}/target/debug/fathomdb-inspector`, ...flags],
      { stdio: ["pipe", "pipe", "pipe"] },
    );
    const lines = createInterface({ input: child.stdout });
    const iter = lines[Symbol.asyncIterator]();
    const info = JSON.parse((await iter.next()).value);
    browser = await chromium.launch({
      executablePath:
        process.env.INSPECTOR_CHROMIUM ??
        "/home/coreyt/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome",
      headless: true,
      args: ["--no-sandbox", "--disable-background-networking"],
    });
    const page = await browser.newPage();
    await page.goto(pathToFileURL(info.bootstrap).href);
    await page.waitForURL(`http://${info.address}/`);
    await page.getByRole("button", { name: "Attach database", exact: true }).click();
    await page.getByRole("heading", { name: "Database inventory", exact: true }).waitFor();
    await action(page, dir);
  } finally {
    await closeBrowserBounded(browser, 5000);
    await stopChildBounded(child);
    await rm(dir, { recursive: true, force: true });
  }
}

test(
  "Database actions UI runs Backup DB and Export Archive (v2) end-to-end and handles errors without losing session",
  { timeout: 60000 },
  async () =>
    workspace(async (page, dir) => {
      const outDir = await mkdtemp(join(dir, "out-"));
      const backupDest = join(outDir, "ui-backup.db");
      const exportDirDest = join(outDir, "ui-export-dir");
      const exportTarDest = join(outDir, "ui-export.tar");
      const existingDest = join(outDir, "already-exists.db");
      await writeFile(existingDest, "preserve-me");

      // Check viewport overflow at 1042px and 640px.
      for (const width of [1042, 640]) {
        await page.setViewportSize({ width, height: 800 });
        const actual = await page.evaluate(() => ({
          page: document.documentElement.scrollWidth,
          viewport: innerWidth,
        }));
        assert.ok(actual.page <= actual.viewport + 1, `overflow at ${width}px: ${actual.page}`);
      }

      // 1. Backup DB happy path
      await page.getByLabel("Backup destination path", { exact: true }).fill(backupDest);
      await page.getByRole("button", { name: "Backup DB", exact: true }).click();
      const backupStatus = page.getByRole("status", { name: "Backup result" });
      await backupStatus.getByText(/Backup complete/i).waitFor();
      const backupText = await backupStatus.textContent();
      assert.match(backupText, /[0-9a-f]{64}/);
      assert.match(backupText, /schema 40/i);
      await access(backupDest);
      await access(`${backupDest}.sha256`);

      // 2. Backup DB existing-file error stays local and keeps attachment alive
      await page.getByLabel("Backup destination path", { exact: true }).fill(existingDest);
      await page.getByRole("button", { name: "Backup DB", exact: true }).click();
      await backupStatus.getByText(/already exists|destination_unavailable/i).waitFor();
      assert.match(await page.locator("#session-status").textContent(), /Attached database/);

      // 3. Export Archive (v2): Include audit checkbox must be disabled under default policy
      const auditBox = page.getByLabel("Include audit", { exact: true });
      assert.equal(await auditBox.isDisabled(), true, "Include audit must be disabled without --show-erased");

      // Directory export with vectors
      await page.getByLabel("Export destination path", { exact: true }).fill(exportDirDest);
      await page.getByLabel("Export format", { exact: true }).selectOption("dir");
      await page.getByLabel("Include vectors", { exact: true }).check();
      await page.getByRole("button", { name: "Export Archive (v2)", exact: true }).click();
      const exportStatus = page.getByRole("status", { name: "Export result" });
      await exportStatus.getByText(/Export complete/i).waitFor();
      const exportDirText = await exportStatus.textContent();
      assert.match(exportDirText, /[0-9a-f]{64}/);
      assert.match(exportDirText, /dir/i);
      await access(join(exportDirDest, "manifest.json"));

      // TAR export
      await page.getByLabel("Export destination path", { exact: true }).fill(exportTarDest);
      await page.getByLabel("Export format", { exact: true }).selectOption("tar");
      await page.getByRole("button", { name: "Export Archive (v2)", exact: true }).click();
      await exportStatus.getByText(/ui-export\.tar/i).waitFor();
      await access(exportTarDest);

      // Re-check viewport overflow AFTER 64-hex digests and paths are rendered!
      for (const width of [1042, 640]) {
        await page.setViewportSize({ width, height: 800 });
        const actual = await page.evaluate(() => ({
          page: document.documentElement.scrollWidth,
          viewport: innerWidth,
        }));
        assert.ok(actual.page <= actual.viewport + 1, `post-result overflow at ${width}px: ${actual.page}`);
      }

      // Subsequent UI navigation still works cleanly after engine resume!
      await page.getByRole("button", { name: "Canonical nodes", exact: true }).click();
      await page.getByRole("heading", { name: "node records", exact: true }).waitFor();
    }),
);
