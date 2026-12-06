#!/usr/bin/env node
/**
 * Veron UI screenshot runner.
 *
 * Renders every major surface of the app in a headless browser and writes
 * PNGs to `artifacts/shots/`. This is the only automated check that catches
 * *visual* regressions — `tsc` and `check-tokens` cannot see a broken layout,
 * an invisible token or a mis-sized card.
 *
 * Usage:
 *   npm run shots                       # auto-detect a running server
 *   VERON_URL=http://127.0.0.1:4570 VERON_TOKEN=... npm run shots
 *   CHROME_PATH=/path/to/chrome npm run shots
 *
 * The server is expected to be running (`veron --server-only` or the desktop
 * app). When no server is reachable the script exits with code 2 — a skip,
 * not a failure — so it can be wired into CI without hard-blocking.
 */

import { mkdirSync, existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';

const __dirname = dirname(fileURLToPath(import.meta.url));
const ROOT = join(__dirname, '..');
const OUT_DIR = process.env.SHOTS_OUT || join(ROOT, 'artifacts', 'shots');
const VIEWPORT = { width: 1600, height: 950 };

/* ------------------------------------------------------------------ */
/* Resolve the server URL + auth token                                */
/* ------------------------------------------------------------------ */

function findToken() {
  if (process.env.VERON_TOKEN) return process.env.VERON_TOKEN;
  const candidates = [
    join(ROOT, '.veron', 'session.token'),
    join(ROOT, 'src-tauri', '.veron', 'session.token'),
  ];
  for (const file of candidates) {
    if (existsSync(file)) return readFileSync(file, 'utf8').trim();
  }
  return null;
}

function resolveBaseUrl() {
  if (process.env.VERON_URL) return process.env.VERON_URL.replace(/\/$/, '');
  const port = process.env.VERON_PORT || '4567';
  return `http://127.0.0.1:${port}`;
}

/* ------------------------------------------------------------------ */
/* Resolve a chromium binary                                          */
/* ------------------------------------------------------------------ */

function resolveChromePath() {
  if (process.env.CHROME_PATH && existsSync(process.env.CHROME_PATH)) return process.env.CHROME_PATH;

  const cacheRoots = [
    join(process.env.HOME || '', '.cache', 'ms-playwright'),
    join(process.env.LOCALAPPDATA || '', 'ms-playwright'),
  ];
  for (const root of cacheRoots) {
    if (!existsSync(root)) continue;
    const dirs = readdirSync(root)
      .filter((d) => d.startsWith('chromium'))
      .sort()
      .reverse();
    for (const dir of dirs) {
      for (const rel of ['chrome-linux64/chrome', 'chrome-win/chrome.exe', 'chrome-mac/Chromium.app/Contents/MacOS/Chromium']) {
        const candidate = join(root, dir, rel);
        if (existsSync(candidate)) return candidate;
      }
    }
  }
  return null;
}

/* ------------------------------------------------------------------ */
/* Capture plan                                                        */
/* ------------------------------------------------------------------ */

const railButton = (page, title) => page.locator(`aside button[title*="${title}"]`).first();

async function capture(page, name) {
  await page.waitForTimeout(700);
  const file = join(OUT_DIR, `${name}.png`);
  await page.screenshot({ path: file });
  console.log(`  ✔ ${name}.png`);
}

/* ------------------------------------------------------------------ */
/* Main                                                               */
/* ------------------------------------------------------------------ */

let chromium;
try {
  const require = createRequire(import.meta.url);
  ({ chromium } = require('playwright-core'));
} catch {
  console.error('✖ playwright-core is not installed.');
  console.error('  Run `npm i -D playwright-core` (and `npx playwright install chromium`) first.');
  process.exit(2);
}

const baseUrl = resolveBaseUrl();
const token = findToken();
if (!token) {
  console.error('✖ No Veron auth token found.');
  console.error('  Set VERON_TOKEN or start the server so it writes .veron/session.token.');
  process.exit(2);
}

const chromePath = resolveChromePath();
if (!chromePath) {
  console.error('✖ No chromium binary found.');
  console.error('  Install one with `npx playwright install chromium` or set CHROME_PATH.');
  process.exit(2);
}

mkdirSync(OUT_DIR, { recursive: true });

const browser = await chromium.launch({
  executablePath: chromePath,
  args: ['--no-sandbox', '--disable-dev-shm-usage', '--force-color-profile=srgb'],
});
const context = await browser.newContext({ viewport: VIEWPORT, deviceScaleFactor: 2 });

// The Remote Control modal shows the machine's real LAN IP and a QR code for
// it. Documentation screenshots must never carry a routable address, so the
// IP is pinned to a private RFC1918 address before the app boots.
await context.addInitScript(() => {
  try {
    localStorage.setItem('veron_remote_ip', '192.168.1.42');
  } catch {
    /* storage unavailable — the modal falls back to the detected IP */
  }
});

const page = await context.newPage();

const consoleErrors = [];
page.on('console', (m) => { if (m.type() === 'error') consoleErrors.push(m.text().slice(0, 200)); });
page.on('pageerror', (e) => consoleErrors.push('PAGEERROR ' + String(e).slice(0, 200)));

const url = `${baseUrl}/?token=${encodeURIComponent(token)}`;
// The auth token grants full terminal + filesystem access. Never persist it
// or print it: artifacts get shared, and a leaked token is a leaked machine.
const redactedUrl = `${baseUrl}/?token=<redacted>`;
console.log(`→ ${redactedUrl}`);

try {
  await page.goto(url, { waitUntil: 'networkidle', timeout: 20000 });
} catch {
  console.error(`✖ Cannot reach the Veron server at ${baseUrl}.`);
  console.error('  Start it with `npm run veron -- --server-only` or set VERON_URL.');
  await browser.close();
  process.exit(2);
}

await page.waitForTimeout(2500);
console.log('capturing:');

/* --- Home ---------------------------------------------------------- */
const launch = page.locator('button', { hasText: 'Launch Shell' }).first();
if (await launch.count()) {
  await launch.click();
  await page.waitForTimeout(3000);
}
await capture(page, '01-home');

/* --- Split layout (inactive pane treatment) ------------------------- */
const layout2 = page.locator('header button[aria-label*="2"]').first();
if (await layout2.count()) {
  await layout2.click();
  await page.waitForTimeout(1500);
}
await capture(page, '02-home-split');

/* --- Images -------------------------------------------------------- */
const images = await railButton(page, 'Галерея');
if (await images.count()) { await images.click(); await capture(page, '03-captures'); }

/* --- Scheduled ----------------------------------------------------- */
const scheduled = await railButton(page, 'Запланировано');
if (await scheduled.count()) { await scheduled.click(); await capture(page, '04-scheduled'); }

/* --- Settings ------------------------------------------------------ */
const settings = await railButton(page, 'Настройки');
if (await settings.count()) { await settings.click(); await capture(page, '05-settings'); }

/* --- Settings sections --------------------------------------------- */
const sections = [
  ['Appearance', '06-settings-appearance'],
  ['Terminal', '07-settings-terminal'],
  ['Browser', '08-settings-browser'],
];
for (const [label, name] of sections) {
  const nav = page.locator('aside button');
  const total = await nav.count();
  for (let i = 0; i < total; i++) {
    const text = ((await nav.nth(i).textContent()) || '').trim();
    if (text.toLowerCase() === label.toLowerCase()) { await nav.nth(i).click(); break; }
  }
  await capture(page, name);
}

/* --- Back to terminals, then the transfer modal --------------------- */
const home = await railButton(page, 'Главная');
if (await home.count()) { await home.click(); await page.waitForTimeout(800); }

const transfer = page.locator('header button[title*="Transfer"]').first();
if (await transfer.count()) {
  await transfer.click();
  await page.waitForTimeout(1200);
  await capture(page, '09-transfer');
  await page.locator('div[role="dialog"]').first().click({ position: { x: 20, y: 20 } });
  await page.waitForTimeout(600);
}

/* --- Browser pane -------------------------------------------------- */
const browserBtn = await railButton(page, 'Встроенный');
if (await browserBtn.count()) {
  await browserBtn.click();
  await page.waitForTimeout(1500);
  await capture(page, '10-browser');
}

/* --- SSH servers dropdown ------------------------------------------ */
const ssh = page.locator('header button[title*="SSH"]').first();
if (await ssh.count()) {
  await ssh.click();
  await page.waitForTimeout(900);
  await capture(page, '11-servers');
  await page.keyboard.press('Escape');
}

/* --- Mobile remote modal ------------------------------------------- */
const remote = await railButton(page, 'Мобильный');
if (await remote.count()) {
  await remote.click();
  await capture(page, '12-remote-modal');
}

await browser.close();

/* --- Report -------------------------------------------------------- */
const manifest = {
  generatedAt: new Date().toISOString(),
  url: redactedUrl,
  viewport: VIEWPORT,
  consoleErrors,
};
writeFileSync(join(OUT_DIR, 'manifest.json'), JSON.stringify(manifest, null, 2));

console.log(`\n→ ${OUT_DIR}`);
if (consoleErrors.length) {
  console.log(`\n⚠ ${consoleErrors.length} console error(s):`);
  for (const e of [...new Set(consoleErrors)]) console.log(`   ${e}`);
}
console.log('\n✔ Done.');
