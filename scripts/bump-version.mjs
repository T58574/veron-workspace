#!/usr/bin/env node
/**
 * Bump Veron's version consistently across all tracked release files:
 *   - package.json
 *   - package-lock.json
 *   - src-tauri/Cargo.toml
 *   - src-tauri/Cargo.lock
 *   - packaging/windows/veron.nsi
 *   - CHANGELOG.md
 *
 * Usage:
 *   node scripts/bump-version.mjs [patch|minor|major|<X.Y.Z>|--auto] [--dry-run] [--print-version] [--no-changelog]
 *
 * Auto-bump rules (--auto):
 *   - Commit message contains `[major]`                             -> major
 *   - Commit message contains `[minor]`                             -> minor
 *   - Commit has `BREAKING CHANGE` or Conventional `type!:`         -> minor (while 0.x) / major (>=1.0)
 *   - Otherwise                                                     -> patch
 */

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(__dirname, '..');

const SEMVER_RE = /^(\d+)\.(\d+)\.(\d+)$/;

function git(args) {
  return execFileSync('git', args, {
    cwd: rootDir,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
  }).trim();
}

function getLastReleaseTag() {
  try {
    return git(['describe', '--tags', '--abbrev=0', '--match', 'v*']);
  } catch {
    return null;
  }
}

function getCommitsSince(tag) {
  const range = tag ? `${tag}..HEAD` : 'HEAD';
  let raw = '';
  try {
    raw = git(['log', range, '--no-merges', '--format=%s%x1f%b%x1e']);
  } catch {
    return [];
  }
  return raw
    .split('\x1e')
    .map((entry) => entry.trim())
    .filter(Boolean)
    .map((entry) => {
      const [subject = '', body = ''] = entry.split('\x1f');
      return { subject: subject.trim(), body: body.trim() };
    })
    .filter((c) => c.subject && !/^chore\(release\):/i.test(c.subject));
}

function readCurrentVersion() {
  const pkg = JSON.parse(fs.readFileSync(path.join(rootDir, 'package.json'), 'utf8'));
  if (!pkg.version || !SEMVER_RE.test(pkg.version)) {
    throw new Error(`Invalid version in package.json: ${pkg.version}`);
  }
  return pkg.version;
}

function bumpSemver(current, kind) {
  const m = current.match(SEMVER_RE);
  if (!m) throw new Error(`Invalid current semver: ${current}`);
  const major = Number(m[1]);
  const minor = Number(m[2]);
  const patch = Number(m[3]);
  if (kind === 'major') return `${major + 1}.0.0`;
  if (kind === 'minor') return `${major}.${minor + 1}.0`;
  if (kind === 'patch') return `${major}.${minor}.${patch + 1}`;
  throw new Error(`Unsupported bump kind: ${kind}`);
}

function detectAutoBumpKind(currentVersion, commits) {
  const major = Number(currentVersion.split('.')[0]);
  let level = 'patch';

  for (const { subject, body } of commits) {
    const full = `${subject}\n${body}`;
    if (/\[major\]/i.test(full)) return 'major';
    if (/\[minor\]/i.test(full)) {
      level = 'minor';
      continue;
    }
    const isBreaking =
      /BREAKING[ -]CHANGE/i.test(full) || /^[a-z]+(\([^)]+\))?!:/i.test(subject);
    if (isBreaking) {
      if (major >= 1) return 'major';
      level = 'minor';
    }
  }

  return level;
}

function replaceOnce(content, pattern, replacement, label) {
  if (!pattern.test(content)) {
    throw new Error(`Pattern not found while updating ${label}`);
  }
  return content.replace(pattern, replacement);
}

function updatePackageJson(nextVersion) {
  const filePath = path.join(rootDir, 'package.json');
  const raw = fs.readFileSync(filePath, 'utf8');
  const updated = replaceOnce(
    raw,
    /("version"\s*:\s*)"[^"]+"/,
    `$1"${nextVersion}"`,
    'package.json',
  );
  fs.writeFileSync(filePath, updated, 'utf8');
}

function updatePackageLock(nextVersion) {
  const filePath = path.join(rootDir, 'package-lock.json');
  if (!fs.existsSync(filePath)) return;
  const raw = fs.readFileSync(filePath, 'utf8');
  let updated = replaceOnce(
    raw,
    /("name"\s*:\s*"veron",\r?\n\s*"version"\s*:\s*)"[^"]+"/,
    `$1"${nextVersion}"`,
    'package-lock.json (root)',
  );
  updated = replaceOnce(
    updated,
    /(""\s*:\s*\{\r?\n\s*"name"\s*:\s*"veron",\r?\n\s*"version"\s*:\s*)"[^"]+"/,
    `$1"${nextVersion}"`,
    'package-lock.json (packages[""])',
  );
  fs.writeFileSync(filePath, updated, 'utf8');
}

function updateCargoToml(nextVersion) {
  const filePath = path.join(rootDir, 'src-tauri/Cargo.toml');
  const raw = fs.readFileSync(filePath, 'utf8');
  const updated = replaceOnce(
    raw,
    /^(version\s*=\s*)"[^"]+"/m,
    `$1"${nextVersion}"`,
    'src-tauri/Cargo.toml',
  );
  fs.writeFileSync(filePath, updated, 'utf8');
}

function updateCargoLock(nextVersion) {
  const filePath = path.join(rootDir, 'src-tauri/Cargo.lock');
  if (!fs.existsSync(filePath)) return;
  const raw = fs.readFileSync(filePath, 'utf8');
  const updated = replaceOnce(
    raw,
    /(name\s*=\s*"veron-server"\r?\nversion\s*=\s*)"[^"]+"/,
    `$1"${nextVersion}"`,
    'src-tauri/Cargo.lock',
  );
  fs.writeFileSync(filePath, updated, 'utf8');
}

function updateNsisInstaller(nextVersion) {
  const filePath = path.join(rootDir, 'packaging/windows/veron.nsi');
  if (!fs.existsSync(filePath)) return;
  const raw = fs.readFileSync(filePath, 'utf8');
  let updated = raw.replace(
    /(; Build with: makensis \/DVERSION=)[0-9]+\.[0-9]+\.[0-9]+/,
    `$1${nextVersion}`,
  );
  updated = replaceOnce(
    updated,
    /(!define VERSION\s+)"[^"]+"/,
    `$1"${nextVersion}"`,
    'packaging/windows/veron.nsi',
  );
  fs.writeFileSync(filePath, updated, 'utf8');
}

function formatCommitChangelog(commits) {
  const groups = {
    Added: [],
    Fixed: [],
    Changed: [],
  };

  for (const { subject } of commits) {
    const clean = subject.replace(/\[(?:minor|major|skip release|no release)\]/gi, '').trim();
    if (!clean) continue;
    if (/^feat(\([^)]+\))?!?:/i.test(clean)) {
      groups.Added.push(`- ${clean}`);
    } else if (/^fix(\([^)]+\))?!?:/i.test(clean)) {
      groups.Fixed.push(`- ${clean}`);
    } else {
      groups.Changed.push(`- ${clean}`);
    }
  }

  const sections = [];
  for (const [heading, items] of Object.entries(groups)) {
    if (items.length > 0) {
      sections.push(`### ${heading}\n${items.join('\n')}`);
    }
  }

  if (sections.length === 0) {
    return '### Changed\n- Maintenance release.';
  }
  return sections.join('\n\n');
}

function updateChangelog(nextVersion, commits) {
  const filePath = path.join(rootDir, 'CHANGELOG.md');
  if (!fs.existsSync(filePath)) return;

  const raw = fs.readFileSync(filePath, 'utf8');
  const eol = raw.includes('\r\n') ? '\r\n' : '\n';
  const normalized = raw.replace(/\r\n/g, '\n');

  if (normalized.includes(`## [${nextVersion}]`)) {
    return;
  }

  const today = new Date().toISOString().slice(0, 10);
  const unreleasedMatch = normalized.match(/^## \[Unreleased\]\n([\s\S]*?)(?=\n## \[|\s*$)/m);

  let updated;
  if (unreleasedMatch) {
    const bodyBetween = unreleasedMatch[1].trim();
    if (bodyBetween.length > 0) {
      // Promote existing Unreleased notes into the new version heading.
      updated = normalized.replace(
        /^## \[Unreleased\]\n/m,
        `## [Unreleased]\n\n## [${nextVersion}] - ${today}\n`,
      );
    } else {
      // Unreleased is empty; synthesize concise section from git commits.
      const generated = formatCommitChangelog(commits);
      updated = normalized.replace(
        /^## \[Unreleased\]\n/m,
        `## [Unreleased]\n\n## [${nextVersion}] - ${today}\n\n${generated}\n`,
      );
    }
  } else {
    const generated = formatCommitChangelog(commits);
    updated = `# Changelog\n\n## [Unreleased]\n\n## [${nextVersion}] - ${today}\n\n${generated}\n\n${normalized}`;
  }

  fs.writeFileSync(filePath, updated.replace(/\n/g, eol), 'utf8');
}

export function bumpAllVersionFiles(nextVersion, options = {}) {
  const { skipChangelog = false, commits = [] } = options;
  if (!SEMVER_RE.test(nextVersion)) {
    throw new Error(`Invalid target version: ${nextVersion}`);
  }
  updatePackageJson(nextVersion);
  updatePackageLock(nextVersion);
  updateCargoToml(nextVersion);
  updateCargoLock(nextVersion);
  updateNsisInstaller(nextVersion);
  if (!skipChangelog) {
    updateChangelog(nextVersion, commits);
  }
}

export const VERSION_FILES = [
  'package.json',
  'package-lock.json',
  'src-tauri/Cargo.toml',
  'src-tauri/Cargo.lock',
  'packaging/windows/veron.nsi',
  'CHANGELOG.md',
];

function main() {
  const args = process.argv.slice(2);
  let targetArg = '--auto';
  let dryRun = false;
  let printVersion = false;
  let skipChangelog = false;

  for (const arg of args) {
    if (arg === '--dry-run') dryRun = true;
    else if (arg === '--print-version') printVersion = true;
    else if (arg === '--no-changelog') skipChangelog = true;
    else if (arg === '--auto' || arg === 'patch' || arg === 'minor' || arg === 'major' || SEMVER_RE.test(arg)) {
      targetArg = arg;
    } else if (arg === '-h' || arg === '--help') {
      console.log(
        'Usage: node scripts/bump-version.mjs [patch|minor|major|<X.Y.Z>|--auto] [--dry-run] [--print-version] [--no-changelog]',
      );
      return;
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }

  const current = readCurrentVersion();
  const lastTag = getLastReleaseTag();
  const commits = getCommitsSince(lastTag);

  let nextVersion;
  if (SEMVER_RE.test(targetArg)) {
    nextVersion = targetArg;
  } else if (targetArg === '--auto') {
    const kind = detectAutoBumpKind(current, commits);
    nextVersion = bumpSemver(current, kind);
  } else {
    nextVersion = bumpSemver(current, targetArg);
  }

  if (!dryRun) {
    bumpAllVersionFiles(nextVersion, { skipChangelog, commits });
  }

  if (printVersion) {
    process.stdout.write(`${nextVersion}\n`);
  } else {
    const prefix = dryRun ? '[dry-run] ' : '';
    console.log(`${prefix}v${current} -> v${nextVersion}`);
  }
}

const isDirectRun =
  process.argv[1] && path.resolve(process.argv[1]) === path.resolve(fileURLToPath(import.meta.url));
if (isDirectRun) {
  try {
    main();
  } catch (err) {
    console.error(`bump-version failed: ${err.message}`);
    process.exit(1);
  }
}
