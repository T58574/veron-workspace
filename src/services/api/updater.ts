import { UpdateStateSnapshot } from '../../types';
import { apiJson } from './client';

export async function fetchUpdaterStatus(): Promise<UpdateStateSnapshot> {
  return apiJson('/api/updater/status', { errorMessage: 'Failed to fetch update status' });
}

export async function checkForUpdates(): Promise<UpdateStateSnapshot> {
  return apiJson('/api/updater/check', {
    method: 'POST',
    timeoutMs: 20000,
    errorMessage: 'Failed to check for updates',
  });
}

export async function downloadUpdate(): Promise<UpdateStateSnapshot> {
  return apiJson('/api/updater/download', {
    method: 'POST',
    timeoutMs: 15000,
    errorMessage: 'Failed to start update download',
  });
}

export async function applyUpdate(): Promise<{ restarting: boolean }> {
  return apiJson('/api/updater/apply', {
    method: 'POST',
    timeoutMs: 15000,
    errorMessage: 'Failed to apply update',
  });
}
