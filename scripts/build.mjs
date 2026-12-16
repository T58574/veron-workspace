#!/usr/bin/env node
import { spawn, execSync } from 'node:child_process';
import readline from 'node:readline';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(__dirname, '..');
const isWin = process.platform === 'win32';

if (isWin) {
  try {
    execSync('chcp 65001', { stdio: 'ignore' });
  } catch {}
}

const c = {
  reset: '\x1b[0m',
  bold: '\x1b[1m',
  dim: '\x1b[2m',
  green: '\x1b[32m',
  cyan: '\x1b[36m',
  yellow: '\x1b[33m',
  red: '\x1b[31m',
};

const npmCmd = isWin ? 'npm.cmd' : 'npm';
const cargoCmd = 'cargo';
const tauriCargo = 'src-tauri/Cargo.toml';

function shellQuote(part) {
  if (!/[\s"&|<>^()%!]/.test(part)) return part;
  return `"${part.replace(/"/g, '""')}"`;
}

function run(command, args = [], opts = {}) {
  return new Promise((resolve, reject) => {
    const options = {
      cwd: opts.cwd || rootDir,
      stdio: 'inherit',
      env: {
        ...process.env,
        FORCE_COLOR: '1',
      },
    };

    // DEP0190: cmd.exe needs one pre-quoted command string, not an args array.
    const child = isWin
      ? spawn([command, ...args].map(shellQuote).join(' '), { ...options, shell: true })
      : spawn(command, args, options);

    child.on('close', (code) => {
      if (code === 0) resolve();
      else reject(new Error(`${command} exited with code ${code}`));
    });
    child.on('error', reject);
  });
}

function createPrompt() {
  const rl = readline.createInterface({
    input: process.stdin,
    output: process.stdout,
  });
  const ask = (q) => new Promise((resolve) => rl.question(q, (ans) => resolve(ans.trim())));
  return { ask, close: () => rl.close() };
}

// ---------------------------------------------------------------------------
// Version helpers
// ---------------------------------------------------------------------------

function readPackageVersion() {
  const pkg = JSON.parse(fs.readFileSync(path.join(rootDir, 'package.json'), 'utf8'));
  return pkg.version || '0.0.0';
}

function bumpSemver(version, kind) {
  const parts = version.split('.').map((n) => parseInt(n, 10) || 0);
  while (parts.length < 3) parts.push(0);
  if (kind === 'major') return `${parts[0] + 1}.0.0`;
  if (kind === 'minor') return `${parts[0]}.${parts[1] + 1}.0`;
  return `${parts[0]}.${parts[1]}.${parts[2] + 1}`;
}

function writeCargoVersion(relPath, nextVersion) {
  const full = path.join(rootDir, relPath);
  const raw = fs.readFileSync(full, 'utf8');
  const updated = raw.replace(/^version\s*=\s*"[^"]+"/m, `version = "${nextVersion}"`);
  fs.writeFileSync(full, updated, 'utf8');
}

function writeVeronVersion(nextVersion) {
  const pkgPath = path.join(rootDir, 'package.json');
  const pkgRaw = fs.readFileSync(pkgPath, 'utf8');
  fs.writeFileSync(
    pkgPath,
    pkgRaw.replace(/"version"\s*:\s*"[^"]+"/, `"version": "${nextVersion}"`),
    'utf8',
  );
  writeCargoVersion(tauriCargo, nextVersion);
}

// ---------------------------------------------------------------------------
// Veron Desktop build helpers
// ---------------------------------------------------------------------------

function cleanupOldBinaries(dir) {
  try {
    for (const file of fs.readdirSync(dir)) {
      if (file.startsWith('veron.old') && (file.endsWith('.exe') || !file.includes('.'))) {
        try {
          fs.rmSync(path.join(dir, file), { force: true });
        } catch {}
      }
    }
  } catch {}
}

function prepareTargetBinary(profile = 'release') {
  if (!isWin) return;
  const targetBin = path.join(rootDir, 'src-tauri', 'target', profile, 'veron.exe');
  if (fs.existsSync(targetBin)) {
    try {
      const backup = path.join(rootDir, 'src-tauri', 'target', profile, `veron.old.${Date.now()}.exe`);
      fs.renameSync(targetBin, backup);
      cleanupOldBinaries(path.join(rootDir, 'src-tauri', 'target', profile));
    } catch {}
  }
}

async function buildFrontend() {
  console.log(`\n${c.cyan}${c.bold}{ veron // frontend }${c.reset} building tsc + vite...`);
  await run(npmCmd, ['run', 'build']);
  console.log(`${c.green}▸ frontend complete${c.reset}`);
}

async function buildBackendRelease() {
  prepareTargetBinary('release');
  console.log(`\n${c.cyan}${c.bold}{ veron // backend }${c.reset} building release...`);
  await run(cargoCmd, ['build', '--manifest-path', tauriCargo, '--release']);
  console.log(`${c.green}▸ backend release complete${c.reset}`);
}

async function buildBackendDebug() {
  prepareTargetBinary('debug');
  console.log(`\n${c.cyan}${c.bold}{ veron // backend }${c.reset} building debug...`);
  await run(cargoCmd, ['build', '--manifest-path', tauriCargo]);
  console.log(`${c.green}▸ backend debug complete${c.reset}`);
}

async function runQualityGate() {
  console.log(`\n${c.cyan}${c.bold}{ veron // verify }${c.reset} running full quality gate...`);
  await run(npmCmd, ['run', 'verify']);
  await run(cargoCmd, ['fmt', '--manifest-path', tauriCargo, '--check']);
  await run(cargoCmd, ['clippy', '--manifest-path', tauriCargo, '--all-targets', '--', '-D', 'warnings']);
  await run(cargoCmd, ['test', '--manifest-path', tauriCargo]);
  console.log(`\n${c.green}${c.bold}▸ all checks passed${c.reset}`);
}

function swapBinary() {
  const binName = isWin ? 'veron.exe' : 'veron';
  const source = path.join(rootDir, 'src-tauri', 'target', 'release', binName);
  const target = path.join(rootDir, binName);

  console.log(`\n${c.cyan}${c.bold}{ veron // swap }${c.reset} updating ${binName}...`);

  if (!fs.existsSync(source)) {
    console.error(`${c.red}source binary not found: ${source}${c.reset}`);
    return false;
  }

  cleanupOldBinaries(rootDir);

  if (fs.existsSync(target)) {
    const standardOld = path.join(rootDir, isWin ? 'veron.old.exe' : 'veron.old');
    try {
      if (fs.existsSync(standardOld)) fs.rmSync(standardOld, { force: true });
      fs.renameSync(target, standardOld);
    } catch {
      try {
        const tsOld = path.join(rootDir, isWin ? `veron.old.${Date.now()}.exe` : `veron.old.${Date.now()}`);
        fs.renameSync(target, tsOld);
      } catch (err) {
        console.warn(`${c.yellow}warn: could not rotate active ${binName}: ${err.message}${c.reset}`);
      }
    }
  }

  fs.copyFileSync(source, target);
  console.log(`${c.green}▸ live swap complete: ${binName}${c.reset}`);
  return true;
}

async function fullRelease() {
  await buildFrontend();
  await buildBackendRelease();
  swapBinary();
  console.log(`\n${c.green}${c.bold}▸ veron release ready${c.reset}\n`);
}

async function promptVersionBump(currentVersion, ask) {
  const nextPatch = bumpSemver(currentVersion, 'patch');
  const nextMinor = bumpSemver(currentVersion, 'minor');
  console.log(`\n${c.cyan}{ version // veron }${c.reset} current: ${c.bold}v${currentVersion}${c.reset}`);
  console.log(`  1) patch  -> v${nextPatch}  ${c.dim}(default)${c.reset}`);
  console.log(`  2) minor  -> v${nextMinor}`);
  console.log(`  3) keep   -> v${currentVersion}`);
  const ans = (await ask(`${c.bold}bump [1]: ${c.reset}`)) || '1';
  if (ans === '1' || ans === 'patch') return nextPatch;
  if (ans === '2' || ans === 'minor') return nextMinor;
  return null;
}

async function maybeCommitAndTag(version, filesToAdd, ask) {
  const ans = (await ask(`\nCommit & tag v${version}? [Y/n]: `)).toLowerCase();
  if (ans && ans !== 'y' && ans !== 'yes' && ans !== 'д' && ans !== 'да') return;

  await run('git', ['add', ...filesToAdd]);
  await run('git', ['commit', '-m', `chore(release): bump version to ${version}`]);
  await run('git', ['tag', `v${version}`]);
  console.log(`${c.green}▸ tagged v${version}${c.reset}`);

  const pushAns = (await ask(`Push commit + tag to origin? [y/N]: `)).toLowerCase();
  if (pushAns === 'y' || pushAns === 'yes' || pushAns === 'д' || pushAns === 'да') {
    await run('git', ['push', '--follow-tags']);
    console.log(`${c.green}▸ pushed to origin${c.reset}`);
  }
}

async function versionMenu(ask) {
  const vVeron = readPackageVersion();
  const next = await promptVersionBump(vVeron, ask);
  if (!next) return;
  writeVeronVersion(next);
  console.log(`${c.green}▸ package.json + src-tauri/Cargo.toml -> v${next}${c.reset}`);
  await maybeCommitAndTag(next, ['package.json', tauriCargo], ask);
}

async function devSubmenu(ask) {
  console.log(`\n${c.cyan}${c.bold}{ veron // dev }${c.reset}\n`);
  console.log(`  1) Frontend only (tsc + vite)`);
  console.log(`  2) Backend release (cargo release)`);
  console.log(`  3) Backend debug (cargo dev)`);
  console.log(`  4) Live Swap (${isWin ? 'veron.exe' : 'veron'})`);
  console.log(`  0) back\n`);
  const pick = await ask(`${c.bold}action [0-4]: ${c.reset}`);
  if (pick === '1') await buildFrontend();
  else if (pick === '2') await buildBackendRelease();
  else if (pick === '3') await buildBackendDebug();
  else if (pick === '4') swapBinary();
}

// ---------------------------------------------------------------------------
// Interactive CUI & CLI entry point
// ---------------------------------------------------------------------------

function printHelp() {
  console.log(`
${c.cyan}${c.bold}{ veron // build console }${c.reset}

Usage:
  node scripts/build.mjs [option]   (or run .\\veron on Windows)

Options:
  (no args)      Open unified interactive CUI
  -a, --all      Full Veron desktop release (frontend + backend + live swap)
  -f, --fe       Build frontend only
  -b, --be       Build Veron backend release only
  -d, --debug    Build Veron backend debug
  -c, --check    Run full quality gate (verify + clippy + tests)
  -s, --swap     Live swap Veron binary
  -h, --help     Show this help
`);
}

async function runInteractiveMenu() {
  const { ask, close } = createPrompt();
  try {
    const vVeron = readPackageVersion();

    console.log(`
${c.cyan}${c.bold}{ veron // build console }${c.reset}

  ${c.dim}veron${c.reset}   v${vVeron}

  1) ${c.bold}{ veron }${c.reset}   Full Release (Frontend + Rust + Live Swap)
  2) ${c.bold}{ version }${c.reset} Bump version & git tag
  3) ${c.bold}{ check }${c.reset}   Full quality gate (verify + clippy + tests)
  4) ${c.bold}{ dev }${c.reset}     Frontend / Backend / Live Swap
  0) Exit
`);

    const choice = await ask(`${c.bold}select [0-4]: ${c.reset}`);
    switch (choice) {
      case '1':
        await fullRelease();
        break;
      case '2':
        await versionMenu(ask);
        break;
      case '3':
        await runQualityGate();
        break;
      case '4':
        await devSubmenu(ask);
        break;
      case '0':
      case '':
        console.log(`${c.dim}bye.${c.reset}`);
        break;
      default:
        console.log(`${c.red}unknown option: ${choice}${c.reset}`);
        break;
    }
  } finally {
    close();
  }
}

async function main() {
  const arg = process.argv[2];
  try {
    if (!arg) {
      await runInteractiveMenu();
      return;
    }
    switch (arg) {
      case '-a':
      case '--all':
        await fullRelease();
        break;
      case '-f':
      case '--fe':
        await buildFrontend();
        break;
      case '-b':
      case '--be':
        await buildBackendRelease();
        break;
      case '-d':
      case '--debug':
        await buildBackendDebug();
        break;
      case '-c':
      case '--check':
        await runQualityGate();
        break;
      case '-s':
      case '--swap':
        swapBinary();
        break;
      case '-h':
      case '--help':
        printHelp();
        break;
      default:
        console.error(`${c.red}unknown argument: ${arg}${c.reset}`);
        printHelp();
        process.exitCode = 1;
        break;
    }
  } catch (err) {
    console.error(`\n${c.red}${c.bold}failed:${c.reset} ${err.message}`);
    process.exitCode = 1;
  }
}

main();
