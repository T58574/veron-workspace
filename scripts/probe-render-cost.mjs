#!/usr/bin/env node
/**
 * Render cost probe.
 *
 * The app polls the server every three seconds. Every tick replaces the
 * session array, which re-renders the whole React tree — and the tree holds
 * six live terminals. This probe measures what that costs: the long tasks
 * the browser has to run while the app is idle.
 *
 * Usage:
 *   VERON_URL=http://127.0.0.1:4571 VERON_TOKEN=... node scripts/probe-render-cost.mjs
 */

import { existsSync, readdirSync } from 'node:fs';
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
const page = await context.newPage();

await page.goto(`${baseUrl}/?token=${encodeURIComponent(token)}`, {
  waitUntil: 'networkidle',
  timeout: 20000,
});
await page.waitForTimeout(2500);

// Put every pane on screen first, so the empty slots offer a shell.
const six = page.locator('header button[aria-label*="6"]').first();
if (await six.count()) {
  await six.click();
  await page.waitForTimeout(1200);
}

// Fill the grid so the measurement covers a realistic number of terminals.
for (let i = 0; i < 5; i++) {
  const btn = page
    .locator('[data-slot-index]:visible button', { hasText: 'Launch Shell' })
    .first();
  if (!(await btn.count())) break;
  await btn.click();
  await page.waitForTimeout(1800);
}

const sixAgain = page.locator('header button[aria-label*="6"]').first();
if (await sixAgain.count()) {
  await sixAgain.click();
  await page.waitForTimeout(1200);
}

const terminals = await page.evaluate(() => document.querySelectorAll('.xterm').length);

// The main thread cost of the poll, measured through the protocol: the
// metrics count the time the renderer spends in script and layout.
const cdp = await context.newCDPSession(page);
await cdp.send('Performance.enable');

const metricsBefore = await cdp.send('Performance.getMetrics');
const read = (metrics, name) =>
  metrics.metrics.find((m) => m.name === name)?.value ?? 0;

await page.evaluate(() => {
  window.__longTasks = [];
  window.__observer = new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) {
      window.__longTasks.push(Math.round(entry.duration));
    }
  });
  window.__observer.observe({ entryTypes: ['longtask'] });
});

// Watch the app while it is idle and the poll is running.
await page.waitForTimeout(12000);

const metricsAfter = await cdp.send('Performance.getMetrics');
const tasks = await page.evaluate(() => {
  window.__observer.disconnect();
  return window.__longTasks;
});

const script = read(metricsAfter, 'ScriptDuration') - read(metricsBefore, 'ScriptDuration');
const layout = read(metricsAfter, 'LayoutDuration') - read(metricsBefore, 'LayoutDuration');
const total = tasks.reduce((a, b) => a + b, 0);
const worst = tasks.length ? Math.max(...tasks) : 0;

console.log(`terminals mounted: ${terminals}`);
console.log(`main thread in 12 s of idle polling:`);
console.log(`  script ${(script * 1000).toFixed(0)} ms, layout ${(layout * 1000).toFixed(0)} ms`);
console.log(`  long tasks: ${tasks.length}${tasks.length ? ` (worst ${worst} ms)` : ''}`);

await browser.close();
