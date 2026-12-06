import { API_BASE, apiJson, apiVoid, fetchWithTimeout, getHeaders } from './client';

export interface NativeBrowserBounds {
  x: number;
  y: number;
  width: number;
  height: number;
  scale_factor: number;
  physical_x: number;
  physical_y: number;
  physical_width: number;
  physical_height: number;
}

export type NativeBrowserAction =
  | 'back'
  | 'forward'
  | 'reload'
  | 'set_zoom'
  | 'print'
  | 'find'
  | 'clear_data';

export interface NativeBrowserState {
  is_visible: boolean;
  current_url: string;
  title?: string;
  can_go_back: boolean;
  can_go_forward: boolean;
  is_loading: boolean;
  /** The zoom factor the page is rendered with. */
  zoom_level?: number;
}

/** The route the traffic of the browser takes. */
export interface BrowserRouteRequest {
  /** The SSH server whose tunnel carries the traffic. */
  serverId?: string | null;
  /** A local SOCKS5 proxy that carries the traffic. */
  proxyPort?: number | null;
}

export async function openNativeBrowser(
  url?: string,
  route?: BrowserRouteRequest
): Promise<{ success: boolean; routed_via: string; url: string }> {
  return apiJson('/api/browser/open', {
    method: 'POST',
    body: {
      url: url || undefined,
      server_id: route?.serverId || undefined,
      proxy_port: route?.proxyPort || undefined,
    },
    errorMessage: 'Failed to launch native browser',
  });
}

export interface NativeBrowserFingerprintPayload {
  enabled: boolean;
  cpu_threads?: number;
  device_memory?: number;
  gpu_vendor?: string;
  gpu_renderer?: string;
  webrtc_shield?: boolean;
}

export async function showNativeBrowser(params: {
  url: string;
  bounds: NativeBrowserBounds;
  serverId?: string | null;
  proxyPort?: number | null;
  fingerprint?: NativeBrowserFingerprintPayload;
}): Promise<{ success: boolean }> {
  return apiJson('/api/browser/native/show', {
    method: 'POST',
    body: {
      url: params.url,
      server_id: params.serverId || null,
      proxy_port: params.proxyPort || null,
      bounds: params.bounds,
      fingerprint: params.fingerprint || null,
    },
    errorMessage: 'Failed to show native browser',
  });
}

export async function hideNativeBrowser(): Promise<{ success: boolean }> {
  return apiJson('/api/browser/native/hide', {
    method: 'POST',
    errorMessage: 'Failed to hide native browser',
  });
}

export async function updateNativeBrowserBounds(
  bounds: NativeBrowserBounds
): Promise<{ success: boolean }> {
  return apiJson('/api/browser/native/bounds', {
    method: 'POST',
    body: { bounds },
    errorMessage: 'Failed to update browser bounds',
  });
}

export async function navigateNativeBrowser(
  url: string,
  route?: BrowserRouteRequest,
  fingerprint?: NativeBrowserFingerprintPayload
): Promise<{ success: boolean }> {
  return apiJson('/api/browser/native/navigate', {
    method: 'POST',
    body: {
      url,
      server_id: route?.serverId || null,
      proxy_port: route?.proxyPort || null,
      fingerprint: fingerprint || null,
    },
    errorMessage: 'Failed to navigate native browser',
  });
}

export async function sendNativeBrowserAction(
  action: NativeBrowserAction,
  value?: number
): Promise<{ success: boolean }> {
  return apiJson('/api/browser/native/action', {
    method: 'POST',
    body: { action, value: value ?? null },
    errorMessage: `Failed to send browser action: ${action}`,
  });
}

/** Opens the folder the built-in browser writes its downloads to. */
export async function openBrowserDownloadsFolder(): Promise<void> {
  await apiVoid('/api/browser/downloads/open', {
    method: 'POST',
    errorMessage: 'Failed to open the downloads folder',
  });
}

export async function fetchNativeBrowserState(): Promise<NativeBrowserState> {
  const res = await fetchWithTimeout(`${API_BASE}/api/browser/native/state`, {
    headers: getHeaders(),
  });
  if (!res.ok) {
    return {
      is_visible: false,
      current_url: '',
      can_go_back: false,
      can_go_forward: false,
      is_loading: false,
      zoom_level: 1,
    };
  }
  return res.json();
}
