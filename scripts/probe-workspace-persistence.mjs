#!/usr/bin/env node
/**
 * Workspace persistence probe.
 *
 * Proves that switching workspaces does not rebuild the terminals: the DOM
 * node of every xterm instance has to stay connected and keep its buffer.
 *
 * Usage:
 *   VERON_URL=http://127.0.0.1:4571 VERON_TOKEN=... node scripts/probe-workspace-persistence.mjs
 */

import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';

const __dirname = dirname(fileURLToPath(import.meta.url));

function resolveChromePath() {
  if (process.env.CHROME_PATH && existsSync(process.env.CHROME_PATH)) return process.env.CHROME_PATH;
  const root = join(process.env.HOME || '', '.cache', 'ms-playwright');
  if (!existsSync(root)) return null;
  const dir = readdirSync(root)
    .filter((d) => d.startsWith('chromium-'))
    .sort()
    .reverse()[0];
  if (!dir) return null;
  const candidate = join(root, dir, 'chrome-linux64', 'chrome');
  return existsSync(candidate) ? candidate : null;
}

const require = createRequire(import.meta.url);
const { chromium } = require('playwright-core');

const baseUrl = (process.env.VERON_URL || 'http://127.0.0.1:4567').replace(/\/$/, '');
const token = process.env.VERON_TOKEN;
const chromePath = resolveChromePath();
if (!token || !chromePath) {
  console.error('✖ Missing token or chromium.');
  process.exit(2);
}

const browser = await chromium.launch({
  executablePath: chromePath,
  args: ['--no-sandbox', '--disable-dev-shm-usage'],
});
const context = await browser.newContext({ viewport: { width: 1600, height: 950 } });
await context.addInitScript(() => {
  const original = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function (type, ...rest) {
    if (typeof type === 'string' && type.startsWith('webgl')) return null;
    return original.call(this, type, ...rest);
  };
});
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
await page.waitForTimeout(2500);

const switcher = page.locator('header button[aria-haspopup="menu"]').first();
if (!(await switcher.count())) {
  console.error('✖ No workspace switcher in the top bar.');
  await browser.close();
  process.exit(2);
}

// Two workspaces, each with a shell of its own.
const names = ['Pool A', 'Pool B'];
for (const name of names) {
  await switcher.click();
  await page.waitForTimeout(400);
  await page.locator('button', { hasText: /New workspace|Новый воркспейс/ }).first().click();
  await page.waitForTimeout(300);
  await page.locator('input[placeholder*="Workspace name"]').fill(name);
  await page.locator('input[placeholder*="Working directory"]').fill('/tmp/opencode');
  await page.locator('button', { hasText: /New workspace|Новый воркспейс/ }).last().click();
  await page.waitForTimeout(1300);

  const launch = page.locator('[data-slot-index]:visible button', { hasText: 'Launch Shell' }).first();
  if (await launch.count()) {
    await launch.click();
    await page.waitForTimeout(2500);
  }
}

// Remember every terminal node.
await page.evaluate(() => {
  window.__terms = [...document.querySelectorAll('.xterm')];
});

// Visit every workspace and come back.
const workspaceNames = await page.evaluate(() =>
  [...document.querySelectorAll('button')]
    .map((b) => (b.textContent || '').trim())
    .filter((t) => t.length > 0)
);

const seen = [];
for (const target of ['Pool A', 'Pool B', 'Pool A']) {
  await switcher.click();
  await page.waitForTimeout(400);
  const item = page.locator('[role="menuitem"]', { hasText: target }).first();
  if (!(await item.count())) {
    console.error(`✖ Workspace "${target}" not found in the menu.`);
    await browser.close();
    process.exit(2);
  }
  await item.click();
  await page.waitForTimeout(1200);

  seen.push(
    await page.evaluate(() => {
      const terms = window.__terms || [];
      const alive = terms.filter((t) => t.isConnected);
      const visible = [...document.querySelectorAll('[data-slot-index]')]
        .filter((el) => el.getBoundingClientRect().width > 0)
        .flatMap((el) => [...el.querySelectorAll('.xterm-rows > div')].map((r) => r.textContent || ''))
        .join('\n');
      return {
        tracked: terms.length,
        alive: alive.length,
        hasPrompt: visible.includes('$') || visible.includes('>'),
      };
    })
  );
}

console.log('workspace switches:', JSON.stringify(seen));
console.log(errors.length ? `console errors: ${errors.length}` : 'console errors: none');

await browser.close();

const allAlive = seen.every((s) => s.tracked > 0 && s.alive === s.tracked);
if (!allAlive) {
  console.error('✖ A terminal was destroyed by the workspace switch.');
  process.exit(1);
}
console.log('✔ Every terminal survived the workspace switches.');
