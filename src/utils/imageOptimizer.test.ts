import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { readClipboardImagesDetailed } from './imageOptimizer';
import { readImageFromGlobalClipboard } from '../services/api/system';

describe('clipboard image readers', () => {
  const originalFetch = globalThis.fetch;
  const originalNavigatorDescriptor = Object.getOwnPropertyDescriptor(globalThis, 'navigator');

  beforeEach(() => {
    (globalThis as unknown as { window?: Record<string, unknown> }).window = {
      location: { protocol: 'http:', hostname: '127.0.0.1', port: '4567', search: '', pathname: '/', hash: '' },
      __VERON_TOKEN__: 'test-token',
    };
  });

  afterEach(() => {
    globalThis.fetch = originalFetch;
    if (originalNavigatorDescriptor) {
      Object.defineProperty(globalThis, 'navigator', originalNavigatorDescriptor);
    }
    vi.restoreAllMocks();
  });

  it('reports readable=false when navigator.clipboard.read rejects (e.g. WebView2 NotAllowedError)', async () => {
    Object.defineProperty(globalThis, 'navigator', {
      configurable: true,
      value: {
        clipboard: {
          read: vi.fn().mockRejectedValue(new DOMException('Read permission denied.', 'NotAllowedError')),
        },
      },
    });
    const warnSpy = vi.spyOn(console, 'warn').mockImplementation(() => {});

    const result = await readClipboardImagesDetailed();
    expect(result).toEqual({ files: [], readable: false, hadItems: false });
    expect(warnSpy).toHaveBeenCalledTimes(1);
  });

  it('reports readable=true and hadItems=true when clipboard contains only text', async () => {
    Object.defineProperty(globalThis, 'navigator', {
      configurable: true,
      value: {
        clipboard: {
          read: vi.fn().mockResolvedValue([
            {
              types: ['text/plain'],
              getType: vi.fn(),
            },
          ]),
        },
      },
    });

    const result = await readClipboardImagesDetailed();
    expect(result).toEqual({ files: [], readable: true, hadItems: true });
  });

  it('extracts image files from navigator.clipboard.read', async () => {
    const pngBlob = new Blob([new Uint8Array([137, 80, 78, 71])], { type: 'image/png' });
    Object.defineProperty(globalThis, 'navigator', {
      configurable: true,
      value: {
        clipboard: {
          read: vi.fn().mockResolvedValue([
            {
              types: ['image/png'],
              getType: vi.fn().mockResolvedValue(pngBlob),
            },
          ]),
        },
      },
    });

    const result = await readClipboardImagesDetailed();
    expect(result.readable).toBe(true);
    expect(result.hadItems).toBe(true);
    expect(result.files).toHaveLength(1);
    expect(result.files[0].type).toBe('image/png');
    expect(result.files[0].name).toMatch(/\.png$/);
  });

  it('returns null from readImageFromGlobalClipboard on 204 No Content', async () => {
    globalThis.fetch = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    const file = await readImageFromGlobalClipboard();
    expect(file).toBeNull();
  });

  it('returns a File from readImageFromGlobalClipboard on 200 image/bmp', async () => {
    const bmpBytes = new Uint8Array([0x42, 0x4d, 0x36, 0x00, 0x00, 0x00]);
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(bmpBytes, {
        status: 200,
        headers: { 'Content-Type': 'image/bmp' },
      })
    );
    globalThis.fetch = fetchMock;

    const file = await readImageFromGlobalClipboard();
    expect(file).not.toBeNull();
    expect(file?.type).toBe('image/bmp');
    expect(file?.name).toMatch(/\.bmp$/);
    expect(file?.size).toBe(bmpBytes.length);
    const [, init] = fetchMock.mock.calls[0];
    expect(init.headers['Authorization']).toBe('Bearer test-token');
  });
});
