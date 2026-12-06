#!/usr/bin/env node
/**
 * Terminal persistence probe.
 *
 * Proves that changing the grid layout does not destroy the terminals. The
 * check is the DOM node identity of the xterm element: React removes a
 * component's DOM from the document when it unmounts it, so a node that stays
 * connected across a layout switch was never torn down.
 *
 * Usage:
 *   VERON_URL=http://127.0.0.1:4571 VERON_TOKEN=... node scripts/probe-persistence.mjs
 */

import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';

const __dirname = dirname(fileURLToPath(import.meta.url));
const ROOT = join(__dirname, '..');

function findToken() {
  if (process.env.VERON_TOKEN) return process.env.VERON_TOKEN;
  const candidate = join(process.env.HOME || '', '.cache', 'veron-layout-probe', 'session.token');
  return existsSync(candidate) ? readFileSync(candidate, 'utf8').trim() : null;
}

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
const token = process.env.VERON_TOKEN || findToken();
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

// The terminal renders through WebGL, which paints to a canvas: the text is
// not in the DOM. Denying the WebGL context makes xterm fall back to its
// DOM renderer, so the buffer can be read from the document.
await context.addInitScript(() => {
  const original = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function (type, ...rest) {
    if (typeof type === 'string' && type.startsWith('webgl')) {
      return null;
    }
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

// Make sure there is exactly one shell running.
const launch = page.locator('button', { hasText: 'Launch Shell' }).first();
if (await launch.count()) {
  await launch.click();
  await page.waitForTimeout(2500);
}

const MARKER = 'VERON_KEEPALIVE_PROBE_42';

// Type the marker into the terminal so we can prove the buffer survived.
await page.locator('[data-slot-index]:visible .xterm-helper-textarea').first().focus();
await page.keyboard.type(`echo ${MARKER}`);
await page.keyboard.press('Enter');
await page.waitForTimeout(1200);

// Remember the DOM node of the terminal.
await page.evaluate(() => {
  window.__probeTerm = document.querySelector('.xterm');
});

const seen = [];
for (const mode of [6, 1, 3, 2, 5, 1]) {
  const btn = page.locator(`header button[aria-label*="${mode}"]`).first();
  if (await btn.count()) {
    await btn.click();
    await page.waitForTimeout(900);
  }
  seen.push(
    await page.evaluate((m) => {
      const term = window.__probeTerm;
      const rows = [...document.querySelectorAll('.xterm-rows > div')].map((r) => r.textContent || '');
      const text = rows.join('\n');
      return {
        connected: !!term && term.isConnected,
        markerVisible: text.includes(m),
      };
    }, MARKER)
  );
}

// Maximizing a pane must not tear down the other panes either.
const maximize = page
  .locator('[data-slot-index]:visible button[title*="Maximize"], [data-slot-index]:visible button[title*="Развернуть"]')
  .first();
if (await maximize.count()) {
  await maximize.click();
  await page.waitForTimeout(900);
  seen.push(
    await page.evaluate((m) => {
      const term = window.__probeTerm;
      const rows = [...document.querySelectorAll('.xterm-rows > div')].map((r) => r.textContent || '');
      return {
        connected: !!term && term.isConnected,
        markerVisible: rows.join('\n').includes(m),
      };
    }, MARKER)
  );
  const restore = page
    .locator('[data-slot-index]:visible button[title*="Restore"], [data-slot-index]:visible button[title*="Восстановить"]')
    .first();
  if (await restore.count()) {
    await restore.click();
    await page.waitForTimeout(900);
  }
}

const allConnected = seen.every((s) => s.connected);
const allHaveMarker = seen.every((s) => s.markerVisible);

console.log('layout switches:', JSON.stringify(seen));
console.log(errors.length ? `console errors: ${errors.length}` : 'console errors: none');

await browser.close();

if (!allConnected) {
  console.error('✖ The terminal DOM was destroyed by a layout change.');
  process.exit(1);
}
if (!allHaveMarker) {
  console.error('✖ The terminal buffer was lost across a layout change.');
  process.exit(1);
}
console.log('✔ The terminal survived every layout change with its buffer intact.');
