import {
  ConfigContentResponse,
  NamedConfig,
  RestartServiceResponse,
  SaveConfigContentResponse,
} from '../../types';
import { API_BASE, apiJson, apiVoid, fetchWithTimeout, getHeaders } from './client';

export class ConfigConflictError extends Error {
  readonly currentSha256: string;

  constructor(message: string, currentSha256: string) {
    super(message);
    this.name = 'ConfigConflictError';
    this.currentSha256 = currentSha256;
  }
}

export async function fetchConfigs(): Promise<NamedConfig[]> {
  return apiJson('/api/configs', { errorMessage: 'Failed to load named configs' });
}

export async function saveConfigEntry(
  entry: Omit<NamedConfig, 'id'> & { id?: string }
): Promise<NamedConfig> {
  return apiJson('/api/configs', {
    method: 'POST',
    body: {
      id: entry.id ?? '',
      name: entry.name,
      server_id: entry.server_id ?? null,
      path: entry.path,
      format: entry.format || 'auto',
      is_secret: Boolean(entry.is_secret),
      restart_service: entry.restart_service ?? null,
      restart_user_unit: entry.restart_user_unit ?? true,
      description: entry.description ?? null,
    },
    errorMessage: 'Failed to save config entry',
  });
}

export async function deleteConfigEntry(id: string): Promise<void> {
  await apiVoid(`/api/configs/${encodeURIComponent(id)}`, {
    method: 'DELETE',
    errorMessage: 'Failed to remove config entry',
  });
}

export async function fetchConfigContent(id: string): Promise<ConfigContentResponse> {
  return apiJson(`/api/configs/${encodeURIComponent(id)}/content`, {
    timeoutMs: 25000,
    errorMessage: 'Failed to load config file',
  });
}

export async function saveConfigContent(
  id: string,
  payload: {
    content: string;
    expected_sha256?: string | null;
    create_backup?: boolean;
  }
): Promise<SaveConfigContentResponse> {
  const res = await fetchWithTimeout(
    `${API_BASE}/api/configs/${encodeURIComponent(id)}/content`,
    {
      method: 'PUT',
      headers: getHeaders({ 'Content-Type': 'application/json' }),
      body: JSON.stringify(payload),
    },
    25000
  );

  if (res.status === 409) {
    let msg = 'File changed externally since it was loaded';
    let currentSha = '';
    try {
      const data = await res.json();
      if (typeof data?.error === 'string') msg = data.error;
      if (typeof data?.current_sha256 === 'string') currentSha = data.current_sha256;
    } catch {
      // ignore parse failure
    }
    throw new ConfigConflictError(msg, currentSha);
  }

  if (!res.ok) {
    let msg = `Failed to save config (${res.status})`;
    try {
      const data = await res.json();
      if (typeof data?.error === 'string' && data.error) msg = data.error;
    } catch {
      // ignore
    }
    throw new Error(msg);
  }

  return res.json() as Promise<SaveConfigContentResponse>;
}

export async function restartConfigService(id: string): Promise<RestartServiceResponse> {
  return apiJson(`/api/configs/${encodeURIComponent(id)}/restart`, {
    method: 'POST',
    timeoutMs: 30000,
    errorMessage: 'Failed to restart service',
  });
}
