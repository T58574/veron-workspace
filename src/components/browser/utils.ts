import { NativeBrowserBounds } from '../../services/api';

export function calculateBounds(el: HTMLElement): NativeBrowserBounds {
  const rect = el.getBoundingClientRect();
  const dpr = window.devicePixelRatio || 1;
  const x = Math.round(rect.left);
  const y = Math.round(rect.top);
  const width = Math.round(rect.width);
  const height = Math.round(rect.height);

  return {
    x,
    y,
    width,
    height,
    scale_factor: dpr,
    physical_x: Math.round(rect.left * dpr),
    physical_y: Math.round(rect.top * dpr),
    physical_width: Math.round(rect.width * dpr),
    physical_height: Math.round(rect.height * dpr),
  };
}

export function getDomainFromUrl(raw: string): string {
  if (!raw) return '';
  try {
    const parsed = new URL(raw.startsWith('http://') || raw.startsWith('https://') ? raw : `https://${raw}`);
    return parsed.hostname.replace(/^www\./, '');
  } catch {
    const clean = raw.replace(/^https?:\/\//, '').split('/')[0];
    return clean.replace(/^www\./, '');
  }
}

export function getFaviconUrl(_rawUrl: string): string {
  // Never send browsed domains (including localhost and tunneled hosts) to
  // external favicon services such as Google.
  return '';
}

export function normalizeUrl(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return '';
  if (/^https?:\/\//i.test(trimmed)) return trimmed;
  // Block non-HTTP(S) schemes (file://, javascript:, data:, smb://, etc.)
  if (/^[a-zA-Z][a-zA-Z\d+\-.]*:/.test(trimmed) && !/^(localhost|127\.0\.0\.1|\d{1,3}(?:\.\d{1,3}){3}):\d+/i.test(trimmed)) {
    return '';
  }
  if (/^(localhost|127\.0\.0\.1|\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3})(:[0-9]+)?(\/.*)?$/i.test(trimmed)) {
    return `http://${trimmed}`;
  }
  if (!trimmed.includes('.') || trimmed.includes(' ')) {
    return `https://duckduckgo.com/?q=${encodeURIComponent(trimmed)}`;
  }
  return `https://${trimmed}`;
}
