#!/usr/bin/env node
/**
 * Generate structured GitHub Release notes combining:
 *   1. Curated CHANGELOG.md section (if present for the target version)
 *   2. Categorized commit notes with full bodies (never raw commit links only)
 *   3. Downloads table with sizes, SHA-256 prefixes, and VirusTotal report links
 *   4. Collapsible full SHA-256 checksums + verification commands
 *   5. Compare link footer
 *
 * Usage:
 *   node scripts/release-notes.mjs --version 0.2.6 --tag v0.2.6 --repo owner/repo
 *     --out release-notes.md [--notes-out release-summary.txt]
 *     [--changelog CHANGELOG.md] [--checksums artifacts/SHA256SUMS.txt]
 *     [--vt-report vt-report.json] [--prev-tag auto] [--cwd .] [--extra-note "..."]
 */

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const SEMVER_TAG_RE = /^v(\d+)\.(\d+)\.(\d+)$/;
const CONVENTIONAL_RE = /^([a-z]+)(?:\(([^)]+)\))?(!)?:\s*(.+)$/i;
const TRAILER_RE = /^(Signed-off-by|Co-authored-by|Change-Id|Reviewed-by|Acked-by|Tested-by|Closes|Fixes|Refs):/i;
const MARKER_RE = /\[(?:minor|major|skip release|no release|skip ci)\]/gi;
const SUMMARY_MAX_CHARS = 1800;

function git(args, cwd) {
  return execFileSync('git', args, {
    cwd,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
  }).trim();
}

function compareSemverDesc(a, b) {
  const ma = a.match(SEMVER_TAG_RE);
  const mb = b.match(SEMVER_TAG_RE);
  if (!ma || !mb) return 0;
  for (let i = 1; i <= 3; i++) {
    const diff = Number(mb[i]) - Number(ma[i]);
    if (diff !== 0) return diff;
  }
  return 0;
}

export function resolvePreviousTag(currentTag, cwd = process.cwd()) {
  let raw = '';
  try {
    raw = git(['tag', '--list', 'v*', '--merged', 'HEAD'], cwd);
  } catch {
    return null;
  }
  const tags = raw
    .split(/\r?\n/)
    .map((t) => t.trim())
    .filter((t) => SEMVER_TAG_RE.test(t) && t !== currentTag)
    .sort(compareSemverDesc);
  if (tags.length === 0) return null;

  if (SEMVER_TAG_RE.test(currentTag)) {
    const older = tags.filter((t) => compareSemverDesc(currentTag, t) < 0);
    return older[0] ?? null;
  }
  return tags[0];
}

export function getCommitsSince(prevTag, cwd = process.cwd()) {
  const range = prevTag ? `${prevTag}..HEAD` : 'HEAD';
  let raw = '';
  try {
    raw = git(['log', range, '--no-merges', '--format=%H%x1f%s%x1f%b%x1e'], cwd);
  } catch {
    return [];
  }
  return raw
    .split('\x1e')
    .map((record) => record.trim())
    .filter(Boolean)
    .map((record) => {
      const [hash = '', subject = '', body = ''] = record.split('\x1f');
      return {
        hash: hash.trim(),
        subject: subject.trim(),
        body: body.trim(),
      };
    })
    .filter((c) => c.subject && !/^chore\(release\):/i.test(c.subject) && !/\[skip ci\]/i.test(c.subject));
}

function capitalizeText(text) {
  const trimmed = text.trim();
  if (!trimmed) return trimmed;
  if (/^[a-z][a-z0-9]*[A-Z]/.test(trimmed)) return trimmed;
  if (/^[a-z]/.test(trimmed)) {
    return trimmed[0].toUpperCase() + trimmed.slice(1);
  }
  return trimmed;
}

function cleanBodyLines(body) {
  if (!body) return [];
  const rawLines = body
    .replace(/\r\n/g, '\n')
    .replace(MARKER_RE, '')
    .split('\n');

  const lines = [];
  for (const line of rawLines) {
    const trimmed = line.trim();
    if (!trimmed) {
      if (lines.length > 0 && lines[lines.length - 1] !== '') {
        lines.push('');
      }
      continue;
    }
    if (TRAILER_RE.test(trimmed)) continue;
    if (/^BREAKING[ -]CHANGE:/i.test(trimmed)) continue;
    lines.push(line.replace(/\s+$/, ''));
  }
  while (lines.length > 0 && lines[lines.length - 1] === '') lines.pop();
  return lines;
}

function classifyCommit(subject, body) {
  const cleanedSubject = subject.replace(MARKER_RE, '').trim();
  const match = cleanedSubject.match(CONVENTIONAL_RE);
  const breakingMatch = body.match(/^BREAKING[ -]CHANGE:\s*(.+)$/im);

  if (!match) {
    return {
      category: 'Changed',
      scope: null,
      description: capitalizeText(cleanedSubject),
      breaking: breakingMatch ? breakingMatch[1].trim() : null,
      bodyLines: cleanBodyLines(body),
    };
  }

  const type = match[1].toLowerCase();
  const scope = match[2] ? match[2].trim() : null;
  const bang = Boolean(match[3]);
  const description = capitalizeText(match[4]);

  let category = 'Changed';
  if (type === 'feat') category = 'Added';
  else if (type === 'fix' && scope && /^(security|sec)$/i.test(scope)) category = 'Security';
  else if (type === 'security' || type === 'sec') category = 'Security';
  else if (type === 'fix') category = 'Fixed';
  else if (type === 'perf') category = 'Performance';
  else if (type === 'docs') category = 'Documentation';
  else if (type === 'test') category = 'Tests';
  else category = 'Changed';

  const breaking = breakingMatch
    ? breakingMatch[1].trim()
    : bang
      ? description
      : null;

  return {
    category,
    scope,
    description,
    breaking,
    bodyLines: cleanBodyLines(body),
  };
}

export function formatCommitMarkdown(commits) {
  const sections = {
    'Breaking Changes': [],
    Added: [],
    Fixed: [],
    Security: [],
    Performance: [],
    Changed: [],
    Documentation: [],
    Tests: [],
  };

  for (const commit of commits) {
    const info = classifyCommit(commit.subject, commit.body);
    if (!info.description) continue;

    if (info.breaking) {
      const prefix = info.scope ? `**${info.scope}:** ` : '';
      sections['Breaking Changes'].push(`- ${prefix}${capitalizeText(info.breaking)}`);
    }

    const scopePrefix = info.scope ? `**${info.scope}:** ` : '';
    let entry = `- ${scopePrefix}${info.description}`;
    if (info.bodyLines.length > 0) {
      const formattedBody = info.bodyLines
        .map((line) => (line === '' ? '' : `  ${line}`))
        .join('\n');
      entry += `\n\n${formattedBody}`;
    }
    sections[info.category].push(entry);
  }

  const blocks = [];
  for (const [heading, items] of Object.entries(sections)) {
    if (items.length === 0) continue;
    blocks.push(`### ${heading}\n\n${items.join('\n\n')}`);
  }

  if (blocks.length === 0) {
    return '### Changed\n\n- Maintenance release.';
  }
  return blocks.join('\n\n');
}

export function extractChangelogSection(changelogText, version) {
  if (!changelogText) return null;
  const normalized = changelogText.replace(/\r\n/g, '\n');
  const escaped = version.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const headerRe = new RegExp(`^## \\[${escaped}\\][^\\n]*\\n`, 'm');
  const match = headerRe.exec(normalized);
  if (!match) return null;

  const rest = normalized.slice(match.index + match[0].length);
  const nextRe = /^## \[/m;
  const nextMatch = nextRe.exec(rest);
  const body = (nextMatch ? rest.slice(0, nextMatch.index) : rest).trim();
  return body || null;
}

function parseChecksums(checksumText) {
  const entries = [];
  for (const line of checksumText.split(/\r?\n/)) {
    const trimmed = line.trim();
    const m = trimmed.match(/^([0-9a-fA-F]{64})\s+\*?(.+)$/);
    if (!m) continue;
    const file = m[2].trim();
    if (file === 'SHA256SUMS.txt' || file === 'latest.json') continue;
    entries.push({ file, sha256: m[1].toLowerCase() });
  }
  return entries.sort((a, b) => a.file.localeCompare(b.file));
}

function formatBytes(bytes) {
  if (!Number.isFinite(bytes)) return '-';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
}

function formatVtCell(vtEntry) {
  if (!vtEntry) return 'Not scanned';
  if (vtEntry.status === 'completed' && vtEntry.stats && vtEntry.stats.total > 0) {
    const { malicious, suspicious, total } = vtEntry.stats;
    if (malicious === 0 && suspicious === 0) {
      return `[0/${total} detections](${vtEntry.vtUrl})`;
    }
    const extra = suspicious > 0 ? `, ${suspicious} suspicious` : '';
    return `[${malicious}/${total} detections${extra}](${vtEntry.vtUrl})`;
  }
  if (vtEntry.status === 'pending' && vtEntry.vtUrl) {
    return `[Pending scan (view report)](${vtEntry.vtUrl})`;
  }
  if (vtEntry.status === 'skipped') return 'Skipped (no API key)';
  return 'Scan unavailable';
}

function buildDownloadsSection({ checksumText, vtReport, artifactsDir }) {
  const checksums = checksumText ? parseChecksums(checksumText) : [];
  const vtMap = new Map();
  let hasVtLink = false;

  if (vtReport && Array.isArray(vtReport.files)) {
    for (const item of vtReport.files) {
      vtMap.set(item.file, item);
      if (item.vtUrl) hasVtLink = true;
    }
  }

  const allFiles = new Map();
  for (const item of checksums) {
    const sizeBytes =
      artifactsDir && fs.existsSync(path.join(artifactsDir, item.file))
        ? fs.statSync(path.join(artifactsDir, item.file)).size
        : NaN;
    allFiles.set(item.file, { file: item.file, sha256: item.sha256, sizeBytes });
  }
  for (const [file, item] of vtMap.entries()) {
    if (!allFiles.has(file)) {
      allFiles.set(file, { file, sha256: item.sha256, sizeBytes: item.sizeBytes });
    } else if (!Number.isFinite(allFiles.get(file).sizeBytes) && Number.isFinite(item.sizeBytes)) {
      allFiles.get(file).sizeBytes = item.sizeBytes;
    }
  }

  if (allFiles.size === 0) return '';

  const sorted = [...allFiles.values()].sort((a, b) => a.file.localeCompare(b.file));
  const lines = ['## Downloads & Verification', ''];

  if (vtReport) {
    lines.push('| File | Size | SHA-256 | VirusTotal |');
    lines.push('| :--- | ---: | :--- | :--- |');
    for (const row of sorted) {
      const vtCell = formatVtCell(vtMap.get(row.file));
      lines.push(
        `| \`${row.file}\` | ${formatBytes(row.sizeBytes)} | \`${row.sha256.slice(0, 12)}…\` | ${vtCell} |`,
      );
    }
  } else {
    lines.push('| File | Size | SHA-256 |');
    lines.push('| :--- | ---: | :--- |');
    for (const row of sorted) {
      lines.push(
        `| \`${row.file}\` | ${formatBytes(row.sizeBytes)} | \`${row.sha256.slice(0, 12)}…\` |`,
      );
    }
  }

  if (hasVtLink) {
    lines.push('');
    lines.push(
      'Binaries are currently unsigned; rare single-engine heuristic flags on VirusTotal can happen for unsigned Rust/NSIS builds. Compare the SHA-256 checksum below or inspect the workflow run and source code.',
    );
  }

  if (checksums.length > 0) {
    const rawSums = checksums.map((c) => `${c.sha256}  ${c.file}`).join('\n');
    lines.push('');
    lines.push('<details>');
    lines.push('<summary>Full SHA-256 checksums</summary>');
    lines.push('');
    lines.push('```text');
    lines.push(rawSums);
    lines.push('```');
    lines.push('');
    lines.push('Verify on Windows (PowerShell): `Get-FileHash <file> -Algorithm SHA256`');
    lines.push('Verify on Linux/macOS: `sha256sum -c SHA256SUMS.txt`');
    lines.push('</details>');
  }

  return lines.join('\n');
}

function truncateSummary(text, tag, repo) {
  const clean = text.trim();
  if (clean.length <= SUMMARY_MAX_CHARS) return clean;
  const sliced = clean.slice(0, SUMMARY_MAX_CHARS);
  const cutAt = sliced.lastIndexOf('\n');
  const trimmed = (cutAt > 200 ? sliced.slice(0, cutAt) : sliced).trimEnd();
  const url = repo ? `https://github.com/${repo}/releases/tag/${tag}` : '';
  return url ? `${trimmed}\n\nFull release notes: ${url}` : trimmed;
}

export function buildReleaseNotes({
  version,
  tag,
  repo,
  prevTag,
  changelogSection,
  commits,
  checksumText,
  vtReport,
  artifactsDir,
  extraNote,
}) {
  const parts = [];
  let summaryBody;

  if (changelogSection) {
    summaryBody = changelogSection;
    parts.push('## What\'s Changed', '', changelogSection);
    if (commits.length > 0) {
      const label = commits.length === 1 ? '1 commit' : `${commits.length} commits`;
      parts.push(
        '',
        '<details>',
        `<summary>Commit details (${label})</summary>`,
        '',
        formatCommitMarkdown(commits),
        '',
        '</details>',
      );
    }
  } else {
    summaryBody = formatCommitMarkdown(commits);
    parts.push('## What\'s Changed', '', summaryBody);
  }

  const downloads = buildDownloadsSection({ checksumText, vtReport, artifactsDir });
  if (downloads) {
    parts.push('', downloads);
  }

  const footerItems = [];
  if (extraNote) footerItems.push(extraNote);
  if (repo && prevTag) {
    footerItems.push(
      `**Full diff:** [\`${prevTag}...${tag}\`](https://github.com/${repo}/compare/${prevTag}...${tag})`,
    );
  } else if (repo) {
    footerItems.push(
      `**Commits:** [\`${tag}\`](https://github.com/${repo}/commits/${tag})`,
    );
  }

  if (footerItems.length > 0) {
    parts.push('', '---', footerItems.join(' | '));
  }

  const markdown = parts.join('\n').trim() + '\n';
  const summary = truncateSummary(summaryBody, tag, repo);

  return { markdown, summary, version, tag, prevTag };
}

function parseArgs(argv) {
  const opts = {
    version: '',
    tag: '',
    repo: process.env.GITHUB_REPOSITORY ?? '',
    prevTag: 'auto',
    changelog: null,
    checksums: null,
    vtReport: null,
    artifactsDir: null,
    out: null,
    notesOut: null,
    cwd: process.cwd(),
    extraNote: null,
  };

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--version') opts.version = argv[++i];
    else if (arg === '--tag') opts.tag = argv[++i];
    else if (arg === '--repo') opts.repo = argv[++i];
    else if (arg === '--prev-tag') opts.prevTag = argv[++i];
    else if (arg === '--changelog') opts.changelog = argv[++i];
    else if (arg === '--checksums') opts.checksums = argv[++i];
    else if (arg === '--vt-report') opts.vtReport = argv[++i];
    else if (arg === '--artifacts-dir') opts.artifactsDir = argv[++i];
    else if (arg === '--out') opts.out = argv[++i];
    else if (arg === '--notes-out') opts.notesOut = argv[++i];
    else if (arg === '--cwd') opts.cwd = argv[++i];
    else if (arg === '--extra-note') opts.extraNote = argv[++i];
    else if (arg === '-h' || arg === '--help') {
      console.log(
        'Usage: node scripts/release-notes.mjs --version <ver> --tag <tag> --repo <owner/repo> --out <file> [--notes-out <file>] [--changelog <path>] [--checksums <path>] [--vt-report <path>] [--artifacts-dir <dir>] [--prev-tag auto|<tag>] [--extra-note <text>]',
      );
      process.exit(0);
    } else {
      throw new Error(`Unknown option: ${arg}`);
    }
  }

  return opts;
}

function main() {
  const opts = parseArgs(process.argv.slice(2));
  const version = (opts.version || opts.tag.replace(/^v/, '')).trim();
  const tag = (opts.tag || `v${version}`).trim();
  if (!version || !tag) {
    throw new Error('--version and --tag are required');
  }

  const cwd = path.resolve(opts.cwd);
  const prevTag =
    opts.prevTag === 'auto'
      ? resolvePreviousTag(tag, cwd)
      : opts.prevTag === 'none'
        ? null
        : opts.prevTag;

  const commits = getCommitsSince(prevTag, cwd);
  const changelogText =
    opts.changelog && fs.existsSync(opts.changelog)
      ? fs.readFileSync(opts.changelog, 'utf8')
      : null;
  const changelogSection = extractChangelogSection(changelogText, version);

  const checksumText =
    opts.checksums && fs.existsSync(opts.checksums)
      ? fs.readFileSync(opts.checksums, 'utf8')
      : '';
  const vtReport =
    opts.vtReport && fs.existsSync(opts.vtReport)
      ? JSON.parse(fs.readFileSync(opts.vtReport, 'utf8'))
      : null;

  const { markdown, summary } = buildReleaseNotes({
    version,
    tag,
    repo: opts.repo,
    prevTag,
    changelogSection,
    commits,
    checksumText,
    vtReport,
    artifactsDir: opts.artifactsDir ? path.resolve(opts.artifactsDir) : null,
    extraNote: opts.extraNote,
  });

  if (opts.out) {
    fs.mkdirSync(path.dirname(path.resolve(opts.out)), { recursive: true });
    fs.writeFileSync(opts.out, markdown, 'utf8');
  } else {
    process.stdout.write(markdown);
  }

  if (opts.notesOut) {
    fs.mkdirSync(path.dirname(path.resolve(opts.notesOut)), { recursive: true });
    fs.writeFileSync(opts.notesOut, summary + '\n', 'utf8');
  }
}

const isDirectRun =
  process.argv[1] && path.resolve(process.argv[1]) === path.resolve(fileURLToPath(import.meta.url));
if (isDirectRun) {
  try {
    main();
  } catch (err) {
    console.error(`release-notes failed: ${err.message}`);
    process.exit(1);
  }
}
