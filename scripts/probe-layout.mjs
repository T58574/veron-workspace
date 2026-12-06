#!/usr/bin/env node
/**
 * Grid layout visual probe.
 *
 * Renders the terminal grid in every layout mode and records the geometry of
 * each pane. Used to prove that the keep-alive rewrite keeps the geometry
 * identical to the previous flexbox implementation.
 *
 * Usage:
 *   VERON_URL=http://127.0.0.1:4571 VERON_TOKEN=... node scripts/probe-layout.mjs [outDir]
 */

import { mkdirSync, existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';

const __dirname = dirname(fileURLToPath(import.meta.url));
const ROOT = join(__dirname, '..');
const OUT_DIR = process.argv[2] || join(ROOT, 'artifacts', 'layout-probe');

function findToken() {
  if (process.env.VERON_TOKEN) return process.env.VERON_TOKEN;
  for (const candidate of [
    join(process.env.HOME || '', '.cache', 'veron-layout-probe', 'session.token'),
  ]) {
    if (existsSync(candidate)) return readFileSync(candidate, 'utf8').trim();
  }
  return null;
}

function resolveChromePath() {
  if (process.env.CHROME_PATH && existsSync(process.env.CHROME_PATH)) return process.env.CHROME_PATH;
  const cacheRoots = [join(process.env.HOME || '', '.cache', 'ms-playwright')];
  for (const root of cacheRoots) {
    if (!existsSync(root)) continue;
    const dirs = readdirSync(root)
      .filter((d) => d.startsWith('chromium'))
      .sort()
      .reverse();
    for (const dir of dirs) {
      for (const rel of ['chrome-linux64/chrome', 'chrome-win/chrome.exe']) {
        const candidate = join(root, dir, rel);
        if (existsSync(candidate)) return candidate;
      }
    }
  }
  return null;
}

const require = createRequire(import.meta.url);
const { chromium } = require('playwright-core');

const baseUrl = (process.env.VERON_URL || 'http://127.0.0.1:4567').replace(/\/$/, '');
const token = process.env.VERON_TOKEN || findToken();
const chromePath = resolveChromePath();
if (!token) {
  console.error('✖ No auth token.');
  process.exit(2);
}
if (!chromePath) {
  console.error('✖ No chromium binary.');
  process.exit(2);
}

mkdirSync(OUT_DIR, { recursive: true });

const browser = await chromium.launch({
  executablePath: chromePath,
  args: ['--no-sandbox', '--disable-dev-shm-usage', '--force-color-profile=srgb'],
});
const context = await browser.newContext({ viewport: { width: 1600, height: 950 } });
const page = await context.newPage();

const errors = [];
page.on('pageerror', (e) => errors.push(String(e).slice(0, 200)));
page.on('console', (m) => {
  if (m.type() === 'error') errors.push(m.text().slice(0, 200));
});

await page.goto(`${baseUrl}/?token=${encodeURIComponent(token)}`, {
  waitUntil: 'networkidle',
  timeout: 20000,
});
await page.waitForTimeout(2000);

// Create four shells so every slot can be filled. The button disappears once
// a session exists, so every step is optional.
const launch = page.locator('button', { hasText: 'Launch Shell' }).first();
if (await launch.count()) {
  await launch.click();
  await page.waitForTimeout(2500);
}
for (let i = 0; i < 3; i++) {
  const btn = page.locator('button', { hasText: 'Launch Shell' }).first();
  if (!(await btn.count())) break;
  await btn.click();
  await page.waitForTimeout(1800);
}

const geometry = {};

for (const mode of [1, 2, 3, 4, 5, 6]) {
  const btn = page.locator(`header button[aria-label*="${mode}"]`).first();
  if (await btn.count()) {
    await btn.click();
    await page.waitForTimeout(1400);
  }
  const panes = await page.evaluate(() => {
    const out = [];
    document.querySelectorAll('[data-slot-index]').forEach((el) => {
      const r = el.getBoundingClientRect();
      out.push({
        slot: el.getAttribute('data-slot-index'),
        x: Math.round(r.x),
        y: Math.round(r.y),
        w: Math.round(r.width),
        h: Math.round(r.height),
        visible: r.width > 0 && r.height > 0,
      });
    });
    return out;
  });

  geometry[`mode${mode}`] = panes;
  await page.screenshot({ path: join(OUT_DIR, `layout-${mode}.png`) });
  console.log(`  ✔ layout-${mode}.png (${panes.filter((p) => p.visible).length} visible panes)`);
}

writeFileSync(join(OUT_DIR, 'geometry.json'), JSON.stringify(geometry, null, 2));

// --- Splitter drag -------------------------------------------------------
// The splitters are positioned absolutely now, so the drag math has to be
// verified: the divider must move and the panes must follow.
await page.locator(`header button[aria-label*="2"]`).first().click();
await page.waitForTimeout(900);

const splitter = page.locator('div.cursor-col-resize').first();
if (await splitter.count()) {
  const box = await splitter.boundingBox();
  const before = await page.evaluate(() => {
    const el = document.querySelector('[data-slot-index="0"]');
    return el ? Math.round(el.getBoundingClientRect().width) : 0;
  });

  if (box) {
    const y = box.y + box.height / 2;
    await page.mouse.move(box.x + box.width / 2, y);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width / 2 - 120, y, { steps: 12 });
    await page.mouse.up();
    await page.waitForTimeout(700);
  }

  const after = await page.evaluate(() => {
    const el = document.querySelector('[data-slot-index="0"]');
    return el ? Math.round(el.getBoundingClientRect().width) : 0;
  });

  console.log(`  splitter drag: pane 0 width ${before} -> ${after}`);
  if (!(after < before - 40)) {
    console.error('✖ The splitter drag did not resize the panes.');
    await browser.close();
    process.exit(1);
  }
  console.log('  ✔ the splitter resized the panes');
} else {
  console.error('✖ No splitter found.');
  await browser.close();
  process.exit(1);
}

if (errors.length) {
  console.error(`\n✖ ${errors.length} console error(s):`);
  for (const e of errors.slice(0, 10)) console.error(`   ${e}`);
}

await browser.close();
console.log(`\n→ ${OUT_DIR}/geometry.json`);
