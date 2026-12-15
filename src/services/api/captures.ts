import { CapturesInfo, CaptureStatsResponse, CleanupCapturesResult } from '../../types';
import { API_BASE, apiJson, apiVoid, fetchWithTimeout, getAuthToken, getHeaders } from './client';

export async function uploadScreenshot(
  base64Data: string,
  sessionId?: string,
  filename?: string,
  pasteToTerminal: boolean = true,
  pathFormat?: string,
  originalSizeBytes?: number
): Promise<{ success: boolean; file_path: string; relative_path: string; remote_path?: string | null }> {
  return apiJson('/api/upload', {
    method: 'POST',
    timeoutMs: 30000,
    errorMessage: 'Failed to upload image',
    body: {
      image: base64Data,
      filename,
      session_id: sessionId,
      paste_to_terminal: pasteToTerminal,
      path_format: pathFormat,
      original_size_bytes: originalSizeBytes,
    },
  });
}

export async function fetchCapturesInfo(): Promise<CapturesInfo> {
  return apiJson('/api/captures', { errorMessage: 'Failed to fetch captures info' });
}

export async function clearCaptures(): Promise<number> {
  const data = await apiJson<{ deleted?: number }>('/api/captures', {
    method: 'DELETE',
    errorMessage: 'Failed to clear captures',
  });
  return data.deleted || 0;
}

export async function cleanupCaptures(
  olderThanDays?: number,
  maxTotalMb?: number
): Promise<CleanupCapturesResult> {
  return apiJson('/api/captures/cleanup', {
    method: 'POST',
    errorMessage: 'Failed to clean up captures',
    body: {
      older_than_days: olderThanDays,
      max_total_mb: maxTotalMb,
    },
  });
}

export async function openCapturesFolder(): Promise<void> {
  await fetchWithTimeout(`${API_BASE}/api/captures/open`, {
    method: 'POST',
    headers: getHeaders(),
  });
}

export interface CaptureItem {
  filename: string;
  file_path: string;
  size_bytes: number;
  modified_ts: number;
  url: string;
}

export function getCaptureFileUrl(filename: string): string {
  const token = getAuthToken();
  const tokenParam = token ? `?token=${encodeURIComponent(token)}` : '';
  return `${API_BASE}/api/captures/file/${encodeURIComponent(filename)}${tokenParam}`;
}

export async function fetchCapturesList(): Promise<CaptureItem[]> {
  const items = await apiJson<CaptureItem[]>('/api/captures/list', {
    errorMessage: 'Failed to fetch captures list',
  });
  return items.map((item) => ({
    ...item,
    url: getCaptureFileUrl(item.filename),
  }));
}

export async function deleteCaptureFile(filename: string): Promise<void> {
  await apiVoid(`/api/captures/file/${encodeURIComponent(filename)}`, {
    method: 'DELETE',
    errorMessage: 'Failed to delete capture file',
  });
}

export async function fetchCaptureStats(): Promise<CaptureStatsResponse> {
  return apiJson('/api/captures/stats', { errorMessage: 'Failed to fetch capture statistics' });
}

export interface PruneTtlResponse {
  local_deleted: number;
  local_freed_bytes: number;
  remote_deleted: number;
  remote_freed_bytes: number;
}

export async function pruneCapturesTtl(): Promise<PruneTtlResponse> {
  return apiJson('/api/captures/prune-ttl', {
    method: 'POST',
    timeoutMs: 60000,
    errorMessage: 'Failed to run TTL capture cleanup',
  });
}
