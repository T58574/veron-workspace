import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { apiJson, apiRequest, apiVoid } from './client';

describe('API client helpers', () => {
  const originalFetch = globalThis.fetch;

  beforeEach(() => {
    (globalThis as unknown as { window?: Record<string, unknown> }).window = {
      location: { protocol: 'http:', hostname: '127.0.0.1', port: '4567', search: '', pathname: '/', hash: '' },
      __VERON_TOKEN__: 'test-token',
    };
  });

  afterEach(() => {
    globalThis.fetch = originalFetch;
    vi.restoreAllMocks();
  });

  it('sends bearer token and JSON content-type for object bodies', async () => {
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ ok: true }), {
        status: 200,
        headers: { 'Content-Type': 'application/json' },
      })
    );
    globalThis.fetch = fetchMock;

    const result = await apiJson<{ ok: boolean }>('/api/demo', {
      method: 'POST',
      body: { name: 'veron' },
    });

    expect(result).toEqual({ ok: true });
    expect(fetchMock).toHaveBeenCalledTimes(1);
    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toMatch(/\/api\/demo$/);
    expect(init.method).toBe('POST');
    expect(init.body).toBe(JSON.stringify({ name: 'veron' }));
    expect(init.headers['Content-Type']).toBe('application/json');
    expect(init.headers['Authorization']).toBe('Bearer test-token');
  });

  it('extracts JSON error messages from failed responses', async () => {
    globalThis.fetch = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ error: 'Workspace limit reached' }), {
        status: 400,
        headers: { 'Content-Type': 'application/json' },
      })
    );

    await expect(
      apiJson('/api/workspaces', { method: 'POST', errorMessage: 'Fallback error' })
    ).rejects.toThrow('Workspace limit reached');
  });

  it('extracts plain-text error messages and falls back when body is empty', async () => {
    globalThis.fetch = vi.fn().mockResolvedValue(
      new Response('Tunnel failed', {
        status: 502,
        headers: { 'Content-Type': 'text/plain' },
      })
    );
    await expect(apiVoid('/api/browser/open', { errorMessage: 'Fallback' })).rejects.toThrow(
      'Tunnel failed'
    );

    globalThis.fetch = vi.fn().mockResolvedValue(new Response('', { status: 500 }));
    await expect(apiRequest('/api/tasks', { errorMessage: 'Failed to fetch tasks' })).rejects.toThrow(
      'Failed to fetch tasks'
    );
  });
});
