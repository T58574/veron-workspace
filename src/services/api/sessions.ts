import { SessionInfo } from '../../types';
import { API_BASE, apiJson, apiRequest, fetchWithTimeout, getHeaders } from './client';

export async function fetchSessions(): Promise<SessionInfo[]> {
  return apiJson('/api/sessions', { errorMessage: 'Failed to fetch sessions' });
}

export async function createSession(params: {
  shell?: string;
  cwd?: string;
  name?: string;
  workspace_id?: string;
  init_cmd?: string;
  rows?: number;
  cols?: number;
}): Promise<SessionInfo> {
  return apiJson('/api/sessions', {
    method: 'POST',
    body: params,
    errorMessage: 'Failed to create session',
  });
}

export async function closeSession(id: string): Promise<void> {
  const res = await fetchWithTimeout(`${API_BASE}/api/sessions/${id}`, {
    method: 'DELETE',
    headers: getHeaders(),
  });
  if (!res.ok && res.status !== 404) throw new Error('Failed to close session');
}

/**
 * Restarts the SSH process of a remote session that lost its connection.
 *
 * The session keeps its id, so the pane that is already open stays in place
 * and its scrollback is preserved.
 */
export async function reconnectSession(id: string): Promise<SessionInfo> {
  return apiJson(`/api/sessions/${encodeURIComponent(id)}/reconnect`, {
    method: 'POST',
    errorMessage: 'Failed to reconnect to server',
  });
}

export async function exportSessionLog(
  sessionId: string,
  sessionName: string,
  format: 'text' | 'raw' = 'text'
): Promise<string> {
  const res = await apiRequest(`/api/sessions/${sessionId}/export?format=${format}`, {
    timeoutMs: 30000,
    errorMessage: 'Failed to export session log',
  });

  const blob = await res.blob();
  const text = await blob.text();

  try {
    const downloadUrl = window.URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.style.display = 'none';
    a.href = downloadUrl;
    const timestamp = new Date().toISOString().replace(/[:.]/g, '-').slice(0, 19);
    const ext = format === 'raw' ? 'raw.log' : 'log';
    const cleanName = sessionName.replace(/[^a-zA-Z0-9_-]/g, '_');
    a.download = `veron_${cleanName}_${timestamp}.${ext}`;
    document.body.appendChild(a);
    a.click();
    setTimeout(() => {
      document.body.removeChild(a);
      window.URL.revokeObjectURL(downloadUrl);
    }, 100);
  } catch (e) {
    console.warn('[Veron] Auto-download triggered fallback:', e);
  }

  return text;
}

export async function renameSession(sessionId: string, name: string): Promise<void> {
  const res = await fetchWithTimeout(`${API_BASE}/api/sessions/${sessionId}`, {
    method: 'PATCH',
    headers: getHeaders({ 'Content-Type': 'application/json' }),
    body: JSON.stringify({ name }),
  });
  if (!res.ok) throw new Error('Failed to rename session');
}

export async function sendSessionInput(sessionId: string, data: string): Promise<void> {
  const res = await fetchWithTimeout(`${API_BASE}/api/sessions/${sessionId}/input`, {
    method: 'POST',
    headers: getHeaders({ 'Content-Type': 'application/json' }),
    body: JSON.stringify({ data }),
  });
  if (!res.ok) throw new Error('Failed to send terminal input');
}

export async function dismissRestoredCommand(sessionId: string): Promise<void> {
  await fetchWithTimeout(`${API_BASE}/api/sessions/${encodeURIComponent(sessionId)}/dismiss-restored`, {
    method: 'POST',
    headers: getHeaders(),
  }).catch(() => {});
}
