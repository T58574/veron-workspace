import { apiJson } from './client';

export type VoiceModelStatus =
  | 'not_downloaded'
  | 'downloading'
  | 'loading'
  | 'ready'
  | 'error';

export interface VoiceModelProgress {
  status: VoiceModelStatus;
  model_pack: string;
  current_file?: string | null;
  downloaded_bytes: number;
  total_bytes: number;
  percent: number;
  size_bytes: number;
  error?: string | null;
}

export interface VoiceStatusResponse {
  platform_supported: boolean;
  enabled: boolean;
  hotkey?: string | null;
  hotkey_registered: boolean;
  hotkey_error?: string | null;
  language: string;
  model_pack: string;
  device?: string | null;
  overlay_enabled: boolean;
  devices: string[];
  model: VoiceModelProgress;
  is_listening: boolean;
  last_transcript: string;
}

export interface UpdateVoiceSettingsPayload {
  enabled?: boolean;
  hotkey?: string;
  language?: string;
  model_pack?: string;
  device?: string;
  overlay_enabled?: boolean;
}

export async function fetchVoiceStatus(): Promise<VoiceStatusResponse> {
  return apiJson<VoiceStatusResponse>('/api/voice/status', {
    timeoutMs: 10000,
    errorMessage: 'Failed to load voice status',
  });
}

export async function updateVoiceSettings(
  payload: UpdateVoiceSettingsPayload
): Promise<VoiceStatusResponse> {
  return apiJson<VoiceStatusResponse>('/api/voice/settings', {
    method: 'POST',
    body: payload,
    timeoutMs: 10000,
    errorMessage: 'Failed to update voice settings',
  });
}

export async function downloadVoiceModel(): Promise<VoiceStatusResponse> {
  return apiJson<VoiceStatusResponse>('/api/voice/model/download', {
    method: 'POST',
    timeoutMs: 10000,
    errorMessage: 'Failed to start TinyASR model download',
  });
}

export async function deleteVoiceModel(): Promise<VoiceStatusResponse> {
  return apiJson<VoiceStatusResponse>('/api/voice/model', {
    method: 'DELETE',
    timeoutMs: 15000,
    errorMessage: 'Failed to delete TinyASR model',
  });
}
