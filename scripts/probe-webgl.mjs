#!/usr/bin/env node
/**
 * WebGL context probe.
 *
 * The terminal pool keeps every session mounted, and every xterm instance
 * wants a WebGL context. The browser only grants a limited number of them,
 * so the renderer is attached lazily: a pane that is off screen gives its
 * context back and falls back to the DOM renderer, which keeps it readable.
 *
 * The probe checks that the visible panes hold a context and that the
 * hidden ones do not.
 *
 * Usage:
 *   VERON_URL=http://127.0.0.1:4571 VERON_TOKEN=... node scripts/probe-webgl.mjs
 */

import { existsSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const { chromium } = require('playwright-core');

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
await page.waitForTimeout(3000);

const survey = () =>
  page.evaluate(() =>
    [...document.querySelectorAll('.xterm')].map((term) => {
      const pane = term.closest('[data-slot-index]') || term.parentElement?.parentElement;
      const rect = pane ? pane.getBoundingClientRect() : { width: 0, height: 0 };
      return {
        visible: rect.width > 0 && rect.height > 0,
        hasCanvas: !!term.querySelector('canvas'),
      };
    })
  );

const failures = [];

for (const mode of [1, 6, 3]) {
  const btn = page.locator(`header button[aria-label*="${mode}"]`).first();
  if (await btn.count()) {
    await btn.click();
    await page.waitForTimeout(1800);
  }

  const panes = await survey();
  const visible = panes.filter((p) => p.visible);
  const hidden = panes.filter((p) => !p.visible);
  const visibleWithCanvas = visible.filter((p) => p.hasCanvas).length;
  const hiddenWithCanvas = hidden.filter((p) => p.hasCanvas).length;

  console.log(
    `layout ${mode}: ${visible.length} visible (${visibleWithCanvas} with a WebGL context), ` +
      `${hidden.length} hidden (${hiddenWithCanvas} with a WebGL context)`
  );

  if (visible.length > 0 && visibleWithCanvas !== visible.length) {
    failures.push(`layout ${mode}: a visible pane has no WebGL context`);
  }
  if (hiddenWithCanvas > 0) {
    failures.push(`layout ${mode}: a hidden pane still holds a WebGL context`);
  }
}

console.log(errors.length ? `console errors: ${errors.length}` : 'console errors: none');
await browser.close();

if (failures.length > 0) {
  for (const f of failures) console.error(`✖ ${f}`);
  process.exit(1);
}
console.log('✔ The WebGL contexts follow the visible panes.');
