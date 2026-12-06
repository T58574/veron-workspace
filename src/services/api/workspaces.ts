import { Workspace } from '../../types';
import { API_BASE, apiJson, fetchWithTimeout, getHeaders } from './client';

export async function fetchWorkspaces(): Promise<Workspace[]> {
  return apiJson('/api/workspaces', { errorMessage: 'Failed to fetch workspaces' });
}

export async function createWorkspace(
  name: string,
  path?: string,
  kind?: string
): Promise<Workspace> {
  return apiJson('/api/workspaces', {
    method: 'POST',
    body: { name, path: path || undefined, kind: kind || undefined },
    errorMessage: 'Failed to create workspace',
  });
}

export async function renameWorkspace(id: string, name: string): Promise<boolean> {
  const res = await fetchWithTimeout(`${API_BASE}/api/workspaces/${id}`, {
    method: 'PATCH',
    headers: getHeaders({ 'Content-Type': 'application/json' }),
    body: JSON.stringify({ name }),
  });
  return res.ok;
}

export async function deleteWorkspace(id: string): Promise<boolean> {
  const res = await fetchWithTimeout(`${API_BASE}/api/workspaces/${id}`, {
    method: 'DELETE',
    headers: getHeaders(),
  });
  return res.ok;
}
