import { SystemInfo, VeronSettings } from '../../types';
import { API_BASE, apiJson, fetchWithTimeout, getHeaders } from './client';

export async function copyToGlobalClipboard(text: string): Promise<boolean> {
  if (!text) return false;

  // Layer 1: Modern async navigator.clipboard.writeText
  if (navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch (e) {
      console.warn('[Veron] navigator.clipboard.writeText failed, trying fallback:', e);
    }
  }

  // Layer 2: document.execCommand('copy') with offscreen textarea
  try {
    const textArea = document.createElement('textarea');
    textArea.value = text;
    textArea.style.position = 'fixed';
    textArea.style.left = '-9999px';
    textArea.style.top = '-9999px';
    textArea.style.opacity = '0';
    textArea.setAttribute('readonly', '');
    document.body.appendChild(textArea);
    textArea.focus();
    textArea.select();
    textArea.setSelectionRange(0, text.length);
    const success = document.execCommand('copy');
    document.body.removeChild(textArea);
    if (success) {
      return true;
    }
  } catch (e) {
    console.warn('[Veron] document.execCommand copy failed:', e);
  }

  // Layer 3: Veron Backend Native Win32 SetClipboardData
  try {
    const res = await fetchWithTimeout(
      `${API_BASE}/api/clipboard`,
      {
        method: 'POST',
        headers: getHeaders({ 'Content-Type': 'application/json' }),
        body: JSON.stringify({ text }),
      },
      5000
    );
    if (res.ok) {
      const data = await res.json();
      if (data.success) return true;
    }
  } catch (e) {
    console.warn('[Veron] Backend /api/clipboard failed:', e);
  }

  return false;
}

export async function readFromGlobalClipboard(): Promise<string> {
  // Layer 1: Modern async navigator.clipboard.readText
  if (navigator.clipboard && typeof navigator.clipboard.readText === 'function') {
    try {
      const text = await navigator.clipboard.readText();
      if (text) return text;
    } catch (e) {
      console.warn('[Veron] navigator.clipboard.readText failed, trying backend fallback:', e);
    }
  }

  // Layer 2: Veron Backend Native Win32 GetClipboardData
  try {
    const res = await fetchWithTimeout(
      `${API_BASE}/api/clipboard`,
      {
        headers: getHeaders(),
      },
      5000
    );
    if (res.ok) {
      const data = await res.json();
      if (data.success && typeof data.text === 'string') {
        return data.text;
      }
    }
  } catch (e) {
    console.warn('[Veron] Backend GET /api/clipboard failed:', e);
  }

  return '';
}

export async function readImageFromGlobalClipboard(): Promise<File | null> {
  try {
    const res = await fetchWithTimeout(
      `${API_BASE}/api/clipboard/image`,
      {
        headers: getHeaders(),
      },
      8000
    );
    if (res.status === 204 || !res.ok) {
      return null;
    }
    const blob = await res.blob();
    if (!blob || blob.size === 0) {
      return null;
    }
    const contentType = (res.headers.get('content-type') || blob.type || 'image/png').split(';')[0].trim();
    const ext = contentType.includes('webp')
      ? 'webp'
      : contentType.includes('jpeg') || contentType.includes('jpg')
        ? 'jpg'
        : contentType.includes('bmp')
          ? 'bmp'
          : 'png';
    return new File([blob], `screenshot_${Date.now()}.${ext}`, { type: contentType });
  } catch (e) {
    console.warn('[Veron] Backend GET /api/clipboard/image failed:', e);
    return null;
  }
}

export async function fetchSystemInfo(): Promise<SystemInfo> {
  return apiJson('/api/system', { errorMessage: 'Failed to fetch system info' });
}

export async function updateActiveState(
  workspace_id?: string,
  session_id?: string
): Promise<void> {
  await fetchWithTimeout(`${API_BASE}/api/active`, {
    method: 'POST',
    headers: getHeaders({ 'Content-Type': 'application/json' }),
    // An empty string clears the active session on the backend. Omitting the
    // key entirely would leave the previous session untouched.
    body: JSON.stringify({ workspace_id, session_id: session_id ?? '' }),
  }).catch(() => {});
}

export async function openBrowserUrl(url: string): Promise<void> {
  const trimmed = url.trim();
  if (!trimmed) return;

  const isLocalOrDesktop =
    window.location.hostname === 'localhost' ||
    window.location.hostname === '127.0.0.1' ||
    !!(window as any).chrome?.webview;

  if (isLocalOrDesktop) {
    try {
      const res = await fetchWithTimeout(
        `${API_BASE}/api/open-url`,
        {
          method: 'POST',
          headers: getHeaders({ 'Content-Type': 'application/json' }),
          body: JSON.stringify({ url: trimmed }),
        },
        5000
      );
      if (res.ok) return;
    } catch (e) {
      console.warn('[Veron] Failed to open URL via backend:', e);
    }
  }

  window.open(trimmed, '_blank', 'noopener,noreferrer');
}

export async function fetchSettings(): Promise<VeronSettings> {
  return apiJson('/api/settings', { errorMessage: 'Failed to fetch settings' });
}

export async function updateSettings(settings: VeronSettings): Promise<VeronSettings> {
  return apiJson('/api/settings', {
    method: 'POST',
    body: settings,
    errorMessage: 'Failed to update settings',
  });
}

export interface LanStateResponse {
  enabled: boolean;
  ip: string;
  port: number;
  lan_url: string;
  lan_capable: boolean;
  bind_host: string;
}

export async function fetchLanState(): Promise<LanStateResponse> {
  return apiJson('/api/lan', { errorMessage: 'Failed to fetch LAN state' });
}

export async function toggleLanState(): Promise<LanStateResponse> {
  return apiJson('/api/lan/toggle', {
    method: 'POST',
    errorMessage: 'Failed to toggle LAN access',
  });
}

export interface ReverseTunnelStateResponse {
  enabled: boolean;
  active_count: number;
  configured_count: number;
}

export async function fetchReverseTunnelState(): Promise<ReverseTunnelStateResponse> {
  return apiJson('/api/reverse-tunnel', {
    errorMessage: 'Failed to fetch reverse tunnel state',
  });
}

export async function toggleReverseTunnelState(): Promise<ReverseTunnelStateResponse> {
  return apiJson('/api/reverse-tunnel/toggle', {
    method: 'POST',
    errorMessage: 'Failed to toggle reverse SSH tunnel',
  });
}

export async function openLogsFolder(): Promise<void> {
  await apiJson('/api/system/logs/open', {
    method: 'POST',
    errorMessage: 'Failed to open logs folder',
  });
}

export interface DiagnosticLogEntry {
  ts: string;
  level: string;
  target: string;
  message: string;
}

export interface SystemLogsResponse {
  entries: DiagnosticLogEntry[];
  count: number;
  path?: string | null;
}

export async function fetchSystemLogs(options: {
  lines?: number;
  level?: 'all' | 'info' | 'warn' | 'error';
  q?: string;
} = {}): Promise<SystemLogsResponse> {
  const params = new URLSearchParams();
  if (options.lines) params.set('lines', String(options.lines));
  if (options.level && options.level !== 'all') params.set('level', options.level);
  if (options.q?.trim()) params.set('q', options.q.trim());
  const qs = params.toString();
  return apiJson<SystemLogsResponse>(`/api/system/logs${qs ? `?${qs}` : ''}`, {
    errorMessage: 'Failed to fetch diagnostic logs',
  });
}

let lastClientLogSentAt = 0;
export function reportClientLog(
  level: 'info' | 'warn' | 'error',
  source: string,
  message: string
): void {
  const now = Date.now();
  if (now - lastClientLogSentAt < 500) return;
  lastClientLogSentAt = now;
  void fetchWithTimeout(
    `${API_BASE}/api/system/logs/client`,
    {
      method: 'POST',
      headers: getHeaders({ 'Content-Type': 'application/json' }),
      body: JSON.stringify({ level, source, message: message.slice(0, 1500) }),
    },
    3000
  ).catch(() => {});
}

export async function requestShutdown(saveSnapshot = true): Promise<void> {
  await apiJson('/api/system/shutdown', {
    method: 'POST',
    body: { save_snapshot: saveSnapshot },
    errorMessage: 'Failed to request shutdown',
  });
}
