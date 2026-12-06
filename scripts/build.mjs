#!/usr/bin/env node
import { spawn, execSync, spawnSync } from 'node:child_process';
import readline from 'node:readline';
import fs from 'node:fs';
import os from 'node:os';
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
const bridgeCargo = 'veron-bridge/Cargo.toml';
const linuxTarget = 'x86_64-unknown-linux-musl';
const bridgeOutName = 'veron-bridge-linux-x86_64';

function shellQuote(part) {
  if (!/[\s"&|<>^()%!]/.test(part)) return part;
  return `"${part.replace(/"/g, '""')}"`;
}

function hasCommand(cmd) {
  const probe = isWin
    ? spawnSync('where', [cmd], { stdio: 'ignore' })
    : spawnSync('which', [cmd], { stdio: 'ignore' });
  return probe.status === 0;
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

function runCapture(command, args = []) {
  const res = isWin
    ? spawnSync([command, ...args].map(shellQuote).join(' '), {
        cwd: rootDir,
        encoding: 'utf8',
        shell: true,
      })
    : spawnSync(command, args, { cwd: rootDir, encoding: 'utf8' });
  return {
    ok: res.status === 0,
    stdout: (res.stdout || '').trim(),
    stderr: (res.stderr || '').trim(),
  };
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

function readCargoVersion(relPath) {
  const raw = fs.readFileSync(path.join(rootDir, relPath), 'utf8');
  const m = raw.match(/^version\s*=\s*"([^"]+)"/m);
  return m ? m[1] : '0.0.0';
}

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

function isLinuxElf(filePath) {
  try {
    const fd = fs.openSync(filePath, 'r');
    const buf = Buffer.alloc(4);
    const n = fs.readSync(fd, buf, 0, 4, 0);
    fs.closeSync(fd);
    return n === 4 && buf[0] === 0x7f && buf[1] === 0x45 && buf[2] === 0x4c && buf[3] === 0x46;
  } catch {
    return false;
  }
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
  await run(cargoCmd, ['fmt', '--manifest-path', bridgeCargo, '--check']);
  await run(cargoCmd, ['clippy', '--manifest-path', bridgeCargo, '--all-targets', '--', '-D', 'warnings']);
  await run(cargoCmd, ['test', '--manifest-path', bridgeCargo]);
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

// ---------------------------------------------------------------------------
// veron-bridge cross-compile & server deploy
// ---------------------------------------------------------------------------

async function ensureWindowsCrossToolchain(ask) {
  const targets = runCapture('rustup', ['target', 'list', '--installed']);
  const hasMusl = targets.ok && targets.stdout.includes(linuxTarget);
  const hasZig = hasCommand('zig');
  const hasZigbuild = hasCommand('cargo-zigbuild');

  if (hasMusl && hasZig && hasZigbuild) return true;

  console.log(`\n${c.yellow}{ bridge // toolchain }${c.reset} Windows -> Linux static cross-build needs:`);
  if (!hasZig) console.log(`  · zig                (winget install -e --id zig.zig)`);
  if (!hasZigbuild) console.log(`  · cargo-zigbuild     (cargo install cargo-zigbuild)`);
  if (!hasMusl) console.log(`  · rustup target      (rustup target add ${linuxTarget})`);

  if (!ask) {
    throw new Error('Missing cross-build toolchain. Run interactive menu to auto-install.');
  }
  const ans = (await ask(`\nInstall missing tools automatically? [Y/n]: `)).toLowerCase();
  if (ans && ans !== 'y' && ans !== 'yes' && ans !== 'д' && ans !== 'да') {
    return false;
  }

  if (!hasZig) {
    console.log(`\n${c.cyan}▸ installing zig via winget...${c.reset}`);
    await run('winget', ['install', '-e', '--id', 'zig.zig', '--accept-source-agreements', '--accept-package-agreements']);
    console.log(`${c.yellow}note: if zig is not yet in PATH for this terminal, reopen terminal after install.${c.reset}`);
  }
  if (!hasMusl) {
    console.log(`\n${c.cyan}▸ adding rustup target ${linuxTarget}...${c.reset}`);
    await run('rustup', ['target', 'add', linuxTarget]);
  }
  if (!hasZigbuild) {
    console.log(`\n${c.cyan}▸ installing cargo-zigbuild...${c.reset}`);
    await run(cargoCmd, ['install', 'cargo-zigbuild']);
  }
  return true;
}

async function buildBridgeLinux(ask) {
  const version = readCargoVersion(bridgeCargo);
  console.log(`\n${c.cyan}${c.bold}{ bridge // build }${c.reset} veron-bridge v${version}`);

  console.log(`${c.dim}▸ checking fmt + clippy + tests...${c.reset}`);
  await run(cargoCmd, ['fmt', '--manifest-path', bridgeCargo]);
  await run(cargoCmd, ['clippy', '--manifest-path', bridgeCargo, '--all-targets', '--', '-D', 'warnings']);
  await run(cargoCmd, ['test', '--manifest-path', bridgeCargo]);

  let builtPath;
  if (isWin) {
    const ready = await ensureWindowsCrossToolchain(ask);
    if (!ready) throw new Error('Cross-build toolchain setup cancelled.');
    console.log(`\n${c.cyan}▸ cross-compiling static Linux ELF (${linuxTarget})...${c.reset}`);
    await run(cargoCmd, [
      'zigbuild',
      '--manifest-path',
      bridgeCargo,
      '--release',
      '--target',
      linuxTarget,
    ]);
    builtPath = path.join(rootDir, 'veron-bridge', 'target', linuxTarget, 'release', 'veron-bridge');
  } else {
    console.log(`\n${c.cyan}▸ building native Linux release...${c.reset}`);
    await run(cargoCmd, ['build', '--manifest-path', bridgeCargo, '--release']);
    builtPath = path.join(rootDir, 'veron-bridge', 'target', 'release', 'veron-bridge');
  }

  if (!fs.existsSync(builtPath) || !isLinuxElf(builtPath)) {
    throw new Error(`Expected Linux ELF binary at ${builtPath}, but file is missing or invalid.`);
  }

  const outPath = path.join(rootDir, bridgeOutName);
  fs.copyFileSync(builtPath, outPath);
  const sizeMb = (fs.statSync(outPath).size / (1024 * 1024)).toFixed(2);
  console.log(`${c.green}▸ ready: ${bridgeOutName} (${sizeMb} MB, v${version})${c.reset}`);
  return outPath;
}

function discoverServers() {
  const servers = [];
  const seen = new Set();

  // 1. Read Veron settings.json (repo .veron or ~/.veron)
  const settingsCandidates = [
    path.join(rootDir, '.veron', 'settings.json'),
    path.join(os.homedir(), '.veron', 'settings.json'),
  ];
  for (const file of settingsCandidates) {
    if (!fs.existsSync(file)) continue;
    try {
      const data = JSON.parse(fs.readFileSync(file, 'utf8'));
      const list = data.remote_servers || data.servers || [];
      for (const s of list) {
        if (!s || !s.host) continue;
        const user = s.user || 'root';
        const port = s.port || 22;
        const key = `${user}@${s.host}:${port}`;
        if (seen.has(key)) continue;
        seen.add(key);
        servers.push({
          label: `${s.name || s.host} (${user}@${s.host}:${port})`,
          kind: 'ssh',
          host: s.host,
          user,
          port,
          keyPath: s.key_path || null,
        });
      }
    } catch {}
  }

  // 2. Read ~/.ssh/config Host aliases
  const sshCfg = path.join(os.homedir(), '.ssh', 'config');
  if (fs.existsSync(sshCfg)) {
    try {
      const lines = fs.readFileSync(sshCfg, 'utf8').split(/\r?\n/);
      for (const line of lines) {
        const m = line.match(/^\s*Host\s+(.+)$/i);
        if (!m) continue;
        for (const alias of m[1].trim().split(/\s+/)) {
          if (!alias || alias.includes('*') || alias.includes('?')) continue;
          const key = `alias:${alias}`;
          if (seen.has(key)) continue;
          seen.add(key);
          servers.push({
            label: `ssh alias: ${alias}`,
            kind: 'ssh-alias',
            alias,
          });
        }
      }
    } catch {}
  }

  // 3. Local Linux systemd install option
  if (!isWin) {
    servers.unshift({
      label: 'local machine (~/.local/bin/veron-bridge + systemd)',
      kind: 'local',
    });
  }

  return servers;
}

async function deployBridgeToServer(binPath, ask) {
  if (!fs.existsSync(binPath) || !isLinuxElf(binPath)) {
    throw new Error(`Linux binary not found: ${binPath}. Build bridge first (option 2 or 3).`);
  }

  const servers = discoverServers();
  console.log(`\n${c.cyan}${c.bold}{ bridge // deploy }${c.reset} select target server:\n`);
  servers.forEach((srv, idx) => {
    console.log(`  ${idx + 1}) ${srv.label}`);
  });
  console.log(`  m) manual ssh target (e.g. user@1.2.3.4)`);
  console.log(`  0) cancel\n`);

  const defChoice = servers.length === 1 ? '1' : '';
  const promptText = defChoice
    ? `${c.bold}target [${defChoice}]: ${c.reset}`
    : `${c.bold}target: ${c.reset}`;
  const raw = (await ask(promptText)) || defChoice;
  if (!raw || raw === '0') {
    console.log(`${c.dim}deploy skipped.${c.reset}`);
    return;
  }

  let target;
  if (raw.toLowerCase() === 'm') {
    const manual = await ask(`ssh destination (user@host): `);
    if (!manual) return;
    const portStr = (await ask(`port [22]: `)) || '22';
    target = { kind: 'ssh-manual', dest: manual, port: parseInt(portStr, 10) || 22 };
  } else {
    const idx = parseInt(raw, 10) - 1;
    if (Number.isNaN(idx) || idx < 0 || idx >= servers.length) {
      throw new Error(`Invalid selection: ${raw}`);
    }
    target = servers[idx];
  }

  if (target.kind === 'local') {
    const destDir = path.join(os.homedir(), '.local', 'bin');
    fs.mkdirSync(destDir, { recursive: true });
    const tmp = path.join(destDir, 'veron-bridge.tmp');
    const finalBin = path.join(destDir, 'veron-bridge');
    fs.copyFileSync(binPath, tmp);
    fs.chmodSync(tmp, 0o755);
    fs.renameSync(tmp, finalBin);
    await run('systemctl', ['--user', 'restart', 'veron-bridge.service']);
    const ver = runCapture(finalBin, ['version']);
    const st = runCapture('systemctl', ['--user', 'is-active', 'veron-bridge.service']);
    console.log(`\n${c.green}${c.bold}▸ deployed locally${c.reset} · ${ver.stdout} · service: ${st.stdout}`);
    return;
  }

  const sshArgs = [];
  const scpArgs = [];
  let dest;

  if (target.kind === 'ssh-alias') {
    dest = target.alias;
  } else if (target.kind === 'ssh-manual') {
    dest = target.dest;
    if (target.port !== 22) {
      sshArgs.push('-p', String(target.port));
      scpArgs.push('-P', String(target.port));
    }
  } else {
    dest = `${target.user}@${target.host}`;
    if (target.port && target.port !== 22) {
      sshArgs.push('-p', String(target.port));
      scpArgs.push('-P', String(target.port));
    }
    if (target.keyPath) {
      sshArgs.push('-i', target.keyPath);
      scpArgs.push('-i', target.keyPath);
    }
  }

  console.log(`\n${c.cyan}▸ uploading ${bridgeOutName} -> ${dest}...${c.reset}`);
  await run('ssh', [...sshArgs, dest, 'mkdir -p ~/.local/bin']);
  await run('scp', [...scpArgs, binPath, `${dest}:~/.local/bin/veron-bridge.tmp`]);

  console.log(`${c.cyan}▸ swapping binary & restarting veron-bridge.service...${c.reset}`);
  const remoteCmd = [
    'chmod 755 ~/.local/bin/veron-bridge.tmp',
    'mv -f ~/.local/bin/veron-bridge.tmp ~/.local/bin/veron-bridge',
    'systemctl --user restart veron-bridge.service',
    'sleep 1',
    '~/.local/bin/veron-bridge version',
    'systemctl --user is-active veron-bridge.service',
  ].join(' && ');
  await run('ssh', [...sshArgs, dest, remoteCmd]);
  console.log(`\n${c.green}${c.bold}▸ deployed to ${dest} (env untouched)${c.reset}`);
}

async function promptVersionBump(component, currentVersion, ask) {
  const nextPatch = bumpSemver(currentVersion, 'patch');
  const nextMinor = bumpSemver(currentVersion, 'minor');
  console.log(`\n${c.cyan}{ version // ${component} }${c.reset} current: ${c.bold}v${currentVersion}${c.reset}`);
  console.log(`  1) patch  -> v${nextPatch}  ${c.dim}(default)${c.reset}`);
  console.log(`  2) minor  -> v${nextMinor}`);
  console.log(`  3) keep   -> v${currentVersion}`);
  const ans = (await ask(`${c.bold}bump [1]: ${c.reset}`)) || '1';
  if (ans === '1' || ans === 'patch') return nextPatch;
  if (ans === '2' || ans === 'minor') return nextMinor;
  return null;
}

async function maybeCommitAndTag(tagPrefix, version, filesToAdd, ask) {
  const ans = (await ask(`\nCommit & tag ${tagPrefix}-v${version}? [Y/n]: `)).toLowerCase();
  if (ans && ans !== 'y' && ans !== 'yes' && ans !== 'д' && ans !== 'да') return;

  await run('git', ['add', ...filesToAdd]);
  await run('git', ['commit', '-m', `chore(${tagPrefix}): release v${version}`]);
  await run('git', ['tag', `${tagPrefix}-v${version}`]);
  console.log(`${c.green}▸ tagged ${tagPrefix}-v${version}${c.reset}`);

  const pushAns = (await ask(`Push commit + tag to origin? [y/N]: `)).toLowerCase();
  if (pushAns === 'y' || pushAns === 'yes' || pushAns === 'д' || pushAns === 'да') {
    await run('git', ['push', '--follow-tags']);
    console.log(`${c.green}▸ pushed to origin${c.reset}`);
  }
}

async function bridgeBuildAndPush(ask) {
  const cur = readCargoVersion(bridgeCargo);
  const next = await promptVersionBump('bridge', cur, ask);
  if (next) {
    writeCargoVersion(bridgeCargo, next);
    console.log(`${c.green}▸ veron-bridge/Cargo.toml -> v${next}${c.reset}`);
  }
  const binPath = await buildBridgeLinux(ask);
  await deployBridgeToServer(binPath, ask);
  if (next) {
    await maybeCommitAndTag('bridge', next, [bridgeCargo, 'veron-bridge/Cargo.lock'], ask);
  }
}

async function versionMenu(ask) {
  const vVeron = readPackageVersion();
  const vBridge = readCargoVersion(bridgeCargo);
  console.log(`\n${c.cyan}${c.bold}{ veron // version }${c.reset}\n`);
  console.log(`  1) veron desktop   (v${vVeron})`);
  console.log(`  2) veron-bridge    (v${vBridge})`);
  console.log(`  0) back\n`);
  const pick = await ask(`${c.bold}component [0-2]: ${c.reset}`);
  if (pick === '1') {
    const next = await promptVersionBump('veron', vVeron, ask);
    if (!next) return;
    writeVeronVersion(next);
    console.log(`${c.green}▸ package.json + src-tauri/Cargo.toml -> v${next}${c.reset}`);
    await maybeCommitAndTag('veron', next, ['package.json', tauriCargo], ask);
  } else if (pick === '2') {
    const next = await promptVersionBump('bridge', vBridge, ask);
    if (!next) return;
    writeCargoVersion(bridgeCargo, next);
    console.log(`${c.green}▸ veron-bridge/Cargo.toml -> v${next}${c.reset}`);
    await maybeCommitAndTag('bridge', next, [bridgeCargo], ask);
  }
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
  --bridge       Build static Linux veron-bridge-linux-x86_64
  -h, --help     Show this help
`);
}

async function runInteractiveMenu() {
  const { ask, close } = createPrompt();
  try {
    const vVeron = readPackageVersion();
    const vBridge = readCargoVersion(bridgeCargo);
    const hasElf = isLinuxElf(path.join(rootDir, bridgeOutName));

    console.log(`
${c.cyan}${c.bold}{ veron // build console }${c.reset}

  ${c.dim}veron${c.reset}   v${vVeron}   ·   ${c.dim}bridge${c.reset}  v${vBridge}   ·   ${c.dim}elf${c.reset} ${hasElf ? `${c.green}● ready${c.reset}` : `${c.dim}○ none${c.reset}`}

  1) ${c.bold}{ veron }${c.reset}   Full Release (Frontend + Rust + Live Swap)
  2) ${c.bold}{ bridge }${c.reset}  Build + Push to Server (bump + Linux ELF + deploy)
  3) ${c.bold}{ bridge }${c.reset}  Build Linux ELF only (${bridgeOutName})
  4) ${c.bold}{ bridge }${c.reset}  Deploy existing binary to Server
  5) ${c.bold}{ version }${c.reset} Bump version & git tag
  6) ${c.bold}{ check }${c.reset}   Full quality gate (verify + clippy + tests)
  7) ${c.bold}{ dev }${c.reset}     Frontend / Backend / Live Swap
  0) Exit
`);

    const choice = await ask(`${c.bold}select [0-7]: ${c.reset}`);
    switch (choice) {
      case '1':
        await fullRelease();
        break;
      case '2':
        await bridgeBuildAndPush(ask);
        break;
      case '3':
        await buildBridgeLinux(ask);
        break;
      case '4':
        await deployBridgeToServer(path.join(rootDir, bridgeOutName), ask);
        break;
      case '5':
        await versionMenu(ask);
        break;
      case '6':
        await runQualityGate();
        break;
      case '7':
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
      case '--bridge':
        await buildBridgeLinux(null);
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
