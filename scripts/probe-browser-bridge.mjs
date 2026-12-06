#!/usr/bin/env node
/**
 * Browser bridge probe.
 *
 * The native browser is a child webview, so the page lives outside the React
 * DOM and every command has to run inside the page. This probe loads the
 * bridge into a real browser engine and checks that the commands do what
 * they claim:
 *
 *   - the zoom reaches the document,
 *   - the find bar highlights the matches and counts them,
 *   - clearing the browsing data empties the storage and the cookies.
 *
 * The native browser itself needs a desktop window, so this is the only way
 * to cover the bridge in a headless environment.
 *
 * Usage:
 *   node scripts/probe-browser-bridge.mjs
 */

import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';
import { createServer } from 'node:http';

const __dirname = dirname(fileURLToPath(import.meta.url));
const ROOT = join(__dirname, '..');
const BRIDGE_PATH = join(ROOT, 'src-tauri', 'src', 'browser_bridge.js');

function resolveChromePath() {
  if (process.env.CHROME_PATH && existsSync(process.env.CHROME_PATH)) {
    return process.env.CHROME_PATH;
  }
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

const chromePath = resolveChromePath();
if (!chromePath) {
  console.error('✖ No chromium binary.');
  process.exit(2);
}

const bridge = readFileSync(BRIDGE_PATH, 'utf8');

// The probe page needs a real origin: the storage and the cookies are
// disabled on a `data:` URL.
const PAGE = `<!doctype html>
<html><body>
  <h1>Veron bridge probe</h1>
  <p>The quick brown fox jumps over the lazy dog.</p>
  <p>Another fox appears in this paragraph.</p>
  <input id="field" value="fox in a field" />
  <script>document.cookie = 'probe_cookie=1; path=/'; localStorage.setItem('probe', '1');</script>
</body></html>`;

const server = createServer((_req, res) => {
  res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
  res.end(PAGE);
});
await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const browser = await chromium.launch({
  executablePath: chromePath,
  args: ['--no-sandbox', '--disable-dev-shm-usage'],
});
const context = await browser.newContext({ viewport: { width: 1200, height: 800 } });
const page = await context.newPage();

const errors = [];
page.on('pageerror', (e) => errors.push(String(e).slice(0, 200)));

await page.goto(origin);

await page.addScriptTag({ content: bridge });

const failures = [];
const check = (condition, message) => {
  if (!condition) failures.push(message);
};

// --- zoom ------------------------------------------------------------------
await page.evaluate(() => window.__veron.setZoom(1.5));
const zoom = await page.evaluate(() => document.documentElement.style.zoom);
check(zoom === '1.5', `the zoom was not applied (got ${zoom})`);

await page.evaluate(() => window.__veron.setZoom(0.5));
const minZoom = await page.evaluate(() => window.__veron.getZoom());
check(minZoom === 0.5, `getZoom returned ${minZoom}`);

// A bogus factor must be rejected instead of breaking the page.
await page.evaluate(() => window.__veron.setZoom(-1));
const rejected = await page.evaluate(() => window.__veron.getZoom());
check(rejected === 0.5, `a negative zoom was accepted (${rejected})`);

// --- find ------------------------------------------------------------------
await page.evaluate(() => window.__veron.openFind());
await page.waitForSelector('[data-veron-find-ui]', { timeout: 5000 });

await page.fill('[data-veron-find-ui] input', 'fox');
await page.waitForTimeout(400);

const found = await page.evaluate(() => ({
  marks: document.querySelectorAll('mark[data-veron-find]').length,
  count: document.querySelector('[data-veron-find-count]')?.textContent || '',
  active: document.querySelectorAll('mark[data-veron-find-active]').length,
  fieldUntouched: document.querySelector('#field').value,
}));
check(found.marks === 2, `expected 2 highlights, got ${found.marks}`);
check(found.count === '1/2', `the counter shows "${found.count}" instead of 1/2`);
check(found.active === 1, 'the first match is not marked as active');
check(
  found.fieldUntouched === 'fox in a field',
  `the text of the form field was rewritten: "${found.fieldUntouched}"`
);

// Enter walks to the next match.
await page.press('[data-veron-find-ui] input', 'Enter');
await page.waitForTimeout(200);
const stepped = await page.evaluate(
  () => document.querySelector('[data-veron-find-count]')?.textContent || ''
);
check(stepped === '2/2', `the counter shows "${stepped}" after the next match`);

// Escape closes the bar and removes the highlights.
await page.press('[data-veron-find-ui] input', 'Escape');
await page.waitForTimeout(200);
const closed = await page.evaluate(() => ({
  bar: document.querySelectorAll('[data-veron-find-ui]').length,
  marks: document.querySelectorAll('mark[data-veron-find]').length,
}));
check(closed.bar === 0, 'the find bar stayed open');
check(closed.marks === 0, 'the highlights stayed in the page');

// --- browsing data ---------------------------------------------------------
await page.evaluate(() => window.__veron.clearBrowsingData());
await page.waitForTimeout(300);
const cleared = await page.evaluate(() => ({
  storage: localStorage.getItem('probe'),
  cookie: document.cookie,
}));
check(cleared.storage === null, `the storage was not cleared (${cleared.storage})`);
check(
  !cleared.cookie.includes('probe_cookie'),
  `the cookie was not cleared (${cleared.cookie})`
);

await browser.close();
server.close();

console.log(
  errors.length ? `console errors: ${errors.length}` : 'console errors: none'
);
if (failures.length > 0) {
  for (const failure of failures) console.error(`✖ ${failure}`);
  process.exit(1);
}
console.log('✔ The browser bridge does what the menu promises.');
