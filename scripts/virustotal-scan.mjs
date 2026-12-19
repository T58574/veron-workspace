#!/usr/bin/env node
/**
 * Upload and query release artifacts on VirusTotal API v3.
 *
 * Designed for the free VirusTotal tier (4 req/min, 500 req/day, 32 MiB direct
 * upload with automatic /files/upload_url fallback up to 650 MiB).
 *
 * Environment:
 *   VIRUSTOTAL_API_KEY   Required to call VirusTotal (soft-skips if unset)
 *   VIRUSTOTAL_API_BASE  Optional override (default: https://www.virustotal.com/api/v3)
 *
 * Usage:
 *   node scripts/virustotal-scan.mjs --out vt-report.json [--markdown vt.md]
 *     [--max-wait-secs 240] [--min-interval-ms 15500] <file1> [file2 ...]
 *
 * Never exits non-zero on missing API key, quota errors, network errors, or
 * queued analyses so VirusTotal outages cannot block publishing a release.
 */

import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const DEFAULT_API_BASE = 'https://www.virustotal.com/api/v3';
const DIRECT_UPLOAD_LIMIT_BYTES = 32 * 1024 * 1024;
const DEFAULT_MAX_WAIT_SECS = 240;
const DEFAULT_MIN_INTERVAL_MS = 15_500;
const MAX_RATE_LIMIT_RETRIES = 2;

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function logWarning(message) {
  if (process.env.GITHUB_ACTIONS === 'true') {
    console.log(`::warning::${message}`);
  } else {
    console.warn(`warning: ${message}`);
  }
}

function sanitizeErrorMessage(message, apiKey) {
  let text = String(message ?? 'unknown error');
  if (apiKey) {
    text = text.split(apiKey).join('[REDACTED]');
  }
  return text.replace(/[\r\n]+/g, ' ').slice(0, 300);
}

async function computeSha256(filePath) {
  const hash = crypto.createHash('sha256');
  const stream = fs.createReadStream(filePath);
  for await (const chunk of stream) {
    hash.update(chunk);
  }
  return hash.digest('hex').toLowerCase();
}

function extractStats(rawStats) {
  if (!rawStats || typeof rawStats !== 'object') return null;
  const malicious = Number(rawStats.malicious ?? 0);
  const suspicious = Number(rawStats.suspicious ?? 0);
  const undetected = Number(rawStats.undetected ?? 0);
  const harmless = Number(rawStats.harmless ?? 0);
  const timeout = Number(rawStats.timeout ?? 0) + Number(rawStats['confirmed-timeout'] ?? 0);
  const unsupported = Number(rawStats['type-unsupported'] ?? 0);
  const failure = Number(rawStats.failure ?? 0);
  const total = malicious + suspicious + undetected + harmless;
  return { malicious, suspicious, undetected, harmless, timeout, unsupported, failure, total };
}

function isAllowedUploadUrl(uploadUrl, apiBase) {
  try {
    const target = new URL(uploadUrl);
    if (target.protocol === 'https:') return true;
    const base = new URL(apiBase);
    return (
      target.protocol === 'http:' &&
      target.origin === base.origin &&
      (target.hostname === '127.0.0.1' || target.hostname === 'localhost')
    );
  } catch {
    return false;
  }
}

function createPacer(minIntervalMs) {
  let lastRequestAt = 0;
  return async function waitTurn() {
    if (minIntervalMs <= 0) return;
    const elapsed = Date.now() - lastRequestAt;
    if (lastRequestAt > 0 && elapsed < minIntervalMs) {
      await sleep(minIntervalMs - elapsed);
    }
    lastRequestAt = Date.now();
  };
}

function parseRetryAfterMs(headerValue) {
  if (!headerValue) return 60_000;
  const secs = Number(headerValue);
  if (Number.isFinite(secs) && secs >= 0) {
    return Math.min(Math.max(secs * 1000, 1000), 120_000);
  }
  const ts = Date.parse(headerValue);
  if (!Number.isNaN(ts)) {
    return Math.min(Math.max(ts - Date.now(), 1000), 120_000);
  }
  return 60_000;
}

async function vtFetch(url, options, { apiKey, waitTurn, timeoutMs = 30_000, apiBase }) {
  for (let attempt = 0; attempt <= MAX_RATE_LIMIT_RETRIES; attempt++) {
    await waitTurn();
    const res = await fetch(url, {
      ...options,
      headers: {
        ...(options.headers ?? {}),
        'x-apikey': apiKey,
      },
      signal: AbortSignal.timeout(timeoutMs),
    });

    if (res.status === 429 && attempt < MAX_RATE_LIMIT_RETRIES) {
      const retryMs = parseRetryAfterMs(res.headers.get('retry-after'));
      logWarning(`VirusTotal rate limit (429); retrying in ${Math.round(retryMs / 1000)}s`);
      await sleep(retryMs);
      continue;
    }

    // Re-check origin safety if caller followed upload_url
    void apiBase;
    return res;
  }
  throw new Error('VirusTotal rate limit retries exhausted');
}

function formatBytes(bytes) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
}

export function formatVtStatusMarkdown(entry) {
  if (entry.status === 'completed' && entry.stats && entry.stats.total > 0) {
    const { malicious, suspicious, total } = entry.stats;
    if (malicious === 0 && suspicious === 0) {
      return `[0/${total} detections](${entry.vtUrl})`;
    }
    const extra = suspicious > 0 ? `, ${suspicious} suspicious` : '';
    return `[${malicious}/${total} detections${extra}](${entry.vtUrl})`;
  }
  if (entry.status === 'pending' && entry.vtUrl) {
    return `[Pending scan (view report)](${entry.vtUrl})`;
  }
  if (entry.status === 'skipped') {
    return 'Skipped (no API key)';
  }
  return 'Scan unavailable';
}

export function renderVtMarkdown(results) {
  const lines = [
    '| File | Size | SHA-256 | VirusTotal |',
    '| :--- | ---: | :--- | :--- |',
  ];
  for (const entry of results) {
    const shortSha = `${entry.sha256.slice(0, 12)}…`;
    lines.push(
      `| \`${entry.file}\` | ${formatBytes(entry.sizeBytes)} | \`${shortSha}\` | ${formatVtStatusMarkdown(entry)} |`,
    );
  }
  return lines.join('\n');
}

export async function scanFiles(filePaths, options = {}) {
  const apiKey = (options.apiKey ?? process.env.VIRUSTOTAL_API_KEY ?? '').trim();
  const apiBase = (options.apiBase ?? process.env.VIRUSTOTAL_API_BASE ?? DEFAULT_API_BASE)
    .replace(/\/+$/, '');
  const maxWaitSecs = options.maxWaitSecs ?? DEFAULT_MAX_WAIT_SECS;
  const minIntervalMs = options.minIntervalMs ?? DEFAULT_MIN_INTERVAL_MS;
  const waitTurn = createPacer(minIntervalMs);

  const uniquePaths = [...new Set(filePaths.map((p) => path.resolve(p)))];
  const entries = [];

  for (const fullPath of uniquePaths) {
    if (!fs.existsSync(fullPath) || !fs.statSync(fullPath).isFile()) {
      logWarning(`Skipping missing artifact: ${path.basename(fullPath)}`);
      continue;
    }
    const stat = fs.statSync(fullPath);
    const sha256 = await computeSha256(fullPath);
    const file = path.basename(fullPath);
    entries.push({
      file,
      fullPath,
      sizeBytes: stat.size,
      sha256,
      vtUrl: `https://www.virustotal.com/gui/file/${sha256}`,
      status: apiKey ? 'queued_local' : 'skipped',
      source: null,
      stats: null,
      analysisId: null,
      reason: apiKey ? null : 'no_api_key',
    });
  }

  if (!apiKey) {
    logWarning('VIRUSTOTAL_API_KEY is not set; skipping VirusTotal upload.');
    return finalizeEntries(entries);
  }

  let authFailed = false;

  // Pass 1: check existing VT reports by SHA-256 first to avoid duplicate uploads.
  for (const entry of entries) {
    if (authFailed) {
      entry.status = 'error';
      entry.reason = 'auth_error';
      continue;
    }
    try {
      const res = await vtFetch(`${apiBase}/files/${entry.sha256}`, { method: 'GET' }, {
        apiKey,
        waitTurn,
        apiBase,
      });

      if (res.status === 200) {
        const json = await res.json();
        const stats = extractStats(json?.data?.attributes?.last_analysis_stats);
        if (stats && stats.total > 0) {
          entry.status = 'completed';
          entry.source = 'cached';
          entry.stats = stats;
          reportOutcome(entry);
        } else {
          entry.status = 'pending';
          entry.source = 'cached_pending';
        }
      } else if (res.status === 404) {
        entry.status = 'needs_upload';
      } else if (res.status === 401 || res.status === 403) {
        authFailed = true;
        entry.status = 'error';
        entry.reason = 'auth_error';
        logWarning(`VirusTotal authentication failed (HTTP ${res.status}); aborting scan.`);
      } else if (res.status === 429) {
        entry.status = 'error';
        entry.reason = 'rate_limited';
        logWarning(`VirusTotal lookup rate-limited for ${entry.file} (HTTP 429).`);
      } else {
        entry.status = 'error';
        entry.reason = `lookup_http_${res.status}`;
        logWarning(`VirusTotal lookup failed for ${entry.file} (HTTP ${res.status}).`);
      }
    } catch (err) {
      entry.status = 'error';
      entry.reason = 'lookup_error';
      logWarning(`VirusTotal lookup error for ${entry.file}: ${sanitizeErrorMessage(err.message, apiKey)}`);
    }
  }

  // Pass 2: upload unknown artifacts (using upload_url for files > 32 MiB).
  for (const entry of entries) {
    if (entry.status !== 'needs_upload') continue;
    if (authFailed) {
      entry.status = 'error';
      entry.reason = 'auth_error';
      continue;
    }
    try {
      let uploadUrl = `${apiBase}/files`;
      if (entry.sizeBytes > DIRECT_UPLOAD_LIMIT_BYTES) {
        const urlRes = await vtFetch(`${apiBase}/files/upload_url`, { method: 'GET' }, {
          apiKey,
          waitTurn,
          apiBase,
        });
        if (urlRes.status === 401 || urlRes.status === 403) {
          authFailed = true;
          entry.status = 'error';
          entry.reason = 'auth_error';
          logWarning(`VirusTotal authentication failed on upload_url (HTTP ${urlRes.status}).`);
          continue;
        }
        if (!urlRes.ok) {
          entry.status = 'error';
          entry.reason = `upload_url_http_${urlRes.status}`;
          logWarning(`VirusTotal upload_url failed for ${entry.file} (HTTP ${urlRes.status}).`);
          continue;
        }
        const urlJson = await urlRes.json();
        if (typeof urlJson?.data !== 'string' || !isAllowedUploadUrl(urlJson.data, apiBase)) {
          entry.status = 'error';
          entry.reason = 'invalid_upload_url';
          logWarning(`VirusTotal returned an invalid upload_url for ${entry.file}.`);
          continue;
        }
        uploadUrl = urlJson.data;
      }

      const blob = await fs.openAsBlob(entry.fullPath, { type: 'application/octet-stream' });
      const form = new FormData();
      form.append('file', blob, entry.file);

      const uploadRes = await vtFetch(uploadUrl, { method: 'POST', body: form }, {
        apiKey,
        waitTurn,
        timeoutMs: 120_000,
        apiBase,
      });

      if (uploadRes.status === 401 || uploadRes.status === 403) {
        authFailed = true;
        entry.status = 'error';
        entry.reason = 'auth_error';
        logWarning(`VirusTotal authentication failed on upload (HTTP ${uploadRes.status}).`);
      } else if (uploadRes.status === 429) {
        entry.status = 'error';
        entry.reason = 'rate_limited';
        logWarning(`VirusTotal upload rate-limited for ${entry.file} (HTTP 429).`);
      } else if (!uploadRes.ok) {
        entry.status = 'error';
        entry.reason = `upload_http_${uploadRes.status}`;
        logWarning(`VirusTotal upload failed for ${entry.file} (HTTP ${uploadRes.status}).`);
      } else {
        const uploadJson = await uploadRes.json();
        entry.analysisId = typeof uploadJson?.data?.id === 'string' ? uploadJson.data.id : null;
        entry.status = 'pending';
        entry.source = 'uploaded';
        console.log(`Uploaded ${entry.file} to VirusTotal (${entry.vtUrl})`);
      }
    } catch (err) {
      entry.status = 'error';
      entry.reason = 'upload_error';
      logWarning(`VirusTotal upload error for ${entry.file}: ${sanitizeErrorMessage(err.message, apiKey)}`);
    }
  }

  // Pass 3: poll analysis jobs until completed or wait budget expires.
  const deadline = Date.now() + maxWaitSecs * 1000;
  while (Date.now() < deadline && !authFailed) {
    const pending = entries.filter((e) => e.status === 'pending' && e.analysisId);
    if (pending.length === 0) break;

    for (const entry of pending) {
      if (Date.now() >= deadline) break;
      try {
        const res = await vtFetch(
          `${apiBase}/analyses/${encodeURIComponent(entry.analysisId)}`,
          { method: 'GET' },
          { apiKey, waitTurn, apiBase },
        );
        if (res.status === 401 || res.status === 403) {
          authFailed = true;
          logWarning(`VirusTotal authentication failed while polling (HTTP ${res.status}).`);
          break;
        }
        if (res.status === 429) {
          logWarning(`VirusTotal polling rate-limited for ${entry.file}; leaving as pending.`);
          entry.analysisId = null;
          continue;
        }
        if (!res.ok) {
          logWarning(`VirusTotal analysis poll failed for ${entry.file} (HTTP ${res.status}).`);
          continue;
        }
        const json = await res.json();
        const attrs = json?.data?.attributes;
        if (attrs?.status === 'completed') {
          const stats = extractStats(attrs.stats);
          if (stats && stats.total > 0) {
            entry.status = 'completed';
            entry.stats = stats;
            reportOutcome(entry);
          } else {
            entry.analysisId = null;
          }
        }
      } catch (err) {
        logWarning(`VirusTotal poll error for ${entry.file}: ${sanitizeErrorMessage(err.message, apiKey)}`);
      }
    }
  }

  return finalizeEntries(entries);
}

function reportOutcome(entry) {
  const { malicious, suspicious, total } = entry.stats;
  if (malicious > 0 || suspicious > 0) {
    logWarning(
      `VirusTotal flagged ${entry.file}: ${malicious}/${total} malicious, ${suspicious} suspicious (${entry.vtUrl})`,
    );
  } else {
    console.log(`VirusTotal clean for ${entry.file}: 0/${total} detections (${entry.vtUrl})`);
  }
}

function finalizeEntries(entries) {
  return entries
    .map(({ fullPath: _fullPath, analysisId: _analysisId, ...rest }) => ({
      ...rest,
      vtUrl: rest.status === 'completed' || rest.status === 'pending' ? rest.vtUrl : null,
    }))
    .sort((a, b) => a.file.localeCompare(b.file));
}

function parseArgs(argv) {
  const opts = {
    out: null,
    markdown: null,
    maxWaitSecs: DEFAULT_MAX_WAIT_SECS,
    minIntervalMs: DEFAULT_MIN_INTERVAL_MS,
    files: [],
  };

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--out') {
      opts.out = argv[++i];
    } else if (arg === '--markdown') {
      opts.markdown = argv[++i];
    } else if (arg === '--max-wait-secs') {
      opts.maxWaitSecs = Number(argv[++i]);
    } else if (arg === '--min-interval-ms') {
      opts.minIntervalMs = Number(argv[++i]);
    } else if (arg === '-h' || arg === '--help') {
      console.log(
        'Usage: node scripts/virustotal-scan.mjs --out vt-report.json [--markdown vt.md] [--max-wait-secs 240] [--min-interval-ms 15500] <files...>',
      );
      process.exit(0);
    } else if (arg.startsWith('-')) {
      throw new Error(`Unknown option: ${arg}`);
    } else {
      opts.files.push(arg);
    }
  }

  return opts;
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.files.length === 0) {
    throw new Error('No artifact files specified.');
  }

  const results = await scanFiles(opts.files, {
    maxWaitSecs: Number.isFinite(opts.maxWaitSecs) ? opts.maxWaitSecs : DEFAULT_MAX_WAIT_SECS,
    minIntervalMs: Number.isFinite(opts.minIntervalMs) ? opts.minIntervalMs : DEFAULT_MIN_INTERVAL_MS,
  });

  const report = {
    generatedAt: new Date().toISOString(),
    files: results,
  };

  if (opts.out) {
    fs.mkdirSync(path.dirname(path.resolve(opts.out)), { recursive: true });
    fs.writeFileSync(opts.out, JSON.stringify(report, null, 2) + '\n', 'utf8');
  }
  if (opts.markdown) {
    fs.mkdirSync(path.dirname(path.resolve(opts.markdown)), { recursive: true });
    fs.writeFileSync(opts.markdown, renderVtMarkdown(results) + '\n', 'utf8');
  }
  if (!opts.out && !opts.markdown) {
    console.log(renderVtMarkdown(results));
  }
}

const isDirectRun =
  process.argv[1] && path.resolve(process.argv[1]) === path.resolve(fileURLToPath(import.meta.url));
if (isDirectRun) {
  main().catch((err) => {
    logWarning(`VirusTotal script error: ${sanitizeErrorMessage(err.message, process.env.VIRUSTOTAL_API_KEY)}`);
    process.exit(0);
  });
}
