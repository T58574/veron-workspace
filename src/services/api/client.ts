export const DEFAULT_PORT = 4567;
const DEV_PORTS = ['1420', '5173'];

/**
 * Resolve the active server port from window.location.
 * In production/custom-port mode, the WebView URL already points to the correct port.
 * Only fall back to DEFAULT_PORT when running under a Vite dev server (ports 1420/5173).
 */
export function resolvePort(): string {
  if (typeof window === 'undefined') {
    return String(DEFAULT_PORT);
  }
  const { port } = window.location;
  if (DEV_PORTS.includes(port)) {
    return String(DEFAULT_PORT);
  }
  return port;
}

declare global {
  interface Window {
    __VERON_TOKEN__?: string;
  }
}

export function getAuthToken(): string {
  if (typeof window !== 'undefined') {
    if (window.__VERON_TOKEN__) {
      return window.__VERON_TOKEN__;
    }
    try {
      // Always prefer a fresh ?token= in the URL over a stale sessionStorage
      // value so returning tabs recover after a Veron restart and the secret
      // query parameter is stripped from the address bar immediately.
      const urlParams = new URLSearchParams(window.location.search);
      const tokenFromUrl = urlParams.get('token');
      if (tokenFromUrl) {
        sessionStorage.setItem('veron_auth_token', tokenFromUrl);
        urlParams.delete('token');
        const remainingQuery = urlParams.toString();
        const cleanUrl =
          window.location.pathname + (remainingQuery ? `?${remainingQuery}` : '') + window.location.hash;
        window.history.replaceState({}, document.title, cleanUrl);
        return tokenFromUrl;
      }
      const stored = sessionStorage.getItem('veron_auth_token');
      if (stored) return stored;
    } catch {
      // Ignore storage errors in restricted contexts
    }
  }
  return '';
}

export function getBaseUrl(): string {
  if (typeof window === 'undefined') {
    return `http://127.0.0.1:${DEFAULT_PORT}`;
  }
  const { protocol, hostname } = window.location;
  const p = resolvePort();
  return p ? `${protocol}//${hostname}:${p}` : `${protocol}//${hostname}`;
}

export function getWsUrl(sessionId: string): string {
  const { hostname } = window.location;
  const wsProto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
  const p = resolvePort();
  const hostWithPort = p ? `${hostname}:${p}` : hostname;
  const token = getAuthToken();
  const tokenParam = token ? `?token=${encodeURIComponent(token)}` : '';
  return `${wsProto}//${hostWithPort}/ws/terminal/${sessionId}${tokenParam}`;
}

export const API_BASE = getBaseUrl();

export function getHeaders(extraHeaders: Record<string, string> = {}): Record<string, string> {
  const token = getAuthToken();
  const headers: Record<string, string> = { ...extraHeaders };
  if (token) {
    headers['Authorization'] = `Bearer ${token}`;
  }
  return headers;
}

export const DEFAULT_TIMEOUT_MS = 10000;

export async function fetchWithTimeout(
  input: RequestInfo | URL,
  init?: RequestInit,
  timeoutMs: number = DEFAULT_TIMEOUT_MS
): Promise<Response> {
  const signal = init?.signal ?? AbortSignal.timeout(timeoutMs);
  return fetch(input, { ...init, signal });
}

export interface ApiRequestOptions {
  method?: string;
  body?: unknown;
  headers?: Record<string, string>;
  timeoutMs?: number;
  errorMessage?: string;
  signal?: AbortSignal;
}

async function extractErrorMessage(res: Response, fallback: string): Promise<string> {
  try {
    const contentType = res.headers.get('content-type') || '';
    if (contentType.includes('application/json')) {
      const data = await res.json();
      if (data && typeof data.error === 'string' && data.error) {
        return data.error;
      }
      if (data && typeof data.message === 'string' && data.message) {
        return data.message;
      }
    } else {
      const text = (await res.text()).trim();
      if (text) return text;
    }
  } catch {
    // Ignore body read/parse errors and fall back to default message
  }
  return fallback;
}

/**
 * Shared HTTP request helper: injects auth headers, serializes JSON bodies,
 * applies a timeout, and throws an Error with the server-provided message.
 */
export async function apiRequest(path: string, options: ApiRequestOptions = {}): Promise<Response> {
  const {
    method,
    body,
    headers = {},
    timeoutMs = DEFAULT_TIMEOUT_MS,
    errorMessage,
    signal,
  } = options;
  const isFormData = typeof FormData !== 'undefined' && body instanceof FormData;
  const isRawBody = typeof body === 'string' || body instanceof Blob || isFormData;
  const extraHeaders =
    body !== undefined && !isRawBody && !headers['Content-Type']
      ? { 'Content-Type': 'application/json', ...headers }
      : headers;

  const init: RequestInit = {
    method,
    headers: getHeaders(extraHeaders),
    signal,
  };
  if (body !== undefined) {
    init.body = isRawBody ? (body as BodyInit) : JSON.stringify(body);
  }

  const url =
    path.startsWith('http://') || path.startsWith('https://') ? path : `${API_BASE}${path}`;
  const res = await fetchWithTimeout(url, init, timeoutMs);
  if (!res.ok) {
    const msg = await extractErrorMessage(res, errorMessage || `Request failed (${res.status})`);
    throw new Error(msg);
  }
  return res;
}

export async function apiJson<T>(path: string, options?: ApiRequestOptions): Promise<T> {
  const res = await apiRequest(path, options);
  return res.json() as Promise<T>;
}

export async function apiVoid(path: string, options?: ApiRequestOptions): Promise<void> {
  await apiRequest(path, options);
}
