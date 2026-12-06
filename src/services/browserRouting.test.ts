import { describe, it, expect } from 'vitest';
import { DEFAULT_BROWSER_PREFERENCES, BrowserPreferences } from './preferences';
import { isLocalUrl, resolveOpenTarget, resolveRoute, LOCAL_SOCKS5_PORT } from './browserRouting';

function preferences(patch: Partial<BrowserPreferences> = {}): BrowserPreferences {
  return { ...DEFAULT_BROWSER_PREFERENCES, ...patch };
}

describe('the local URLs', () => {
  it('recognises the hosts of this machine', () => {
    expect(isLocalUrl('http://localhost:3000/admin')).toBe(true);
    expect(isLocalUrl('127.0.0.1:8080')).toBe(true);
    expect(isLocalUrl('http://[::1]:9000/')).toBe(true);
    expect(isLocalUrl('http://0.0.0.0:5173')).toBe(true);
  });

  it('leaves the other hosts alone', () => {
    expect(isLocalUrl('https://example.com')).toBe(false);
    expect(isLocalUrl('http://localhost.example.com')).toBe(false);
    expect(isLocalUrl('')).toBe(false);
  });
});

describe('where a link opens', () => {
  it('follows the preference for links', () => {
    expect(resolveOpenTarget('https://example.com', preferences())).toBe('veron');
    expect(
      resolveOpenTarget('https://example.com', preferences({ defaultOpen: 'chromium' }))
    ).toBe('chromium');
  });

  it('follows the preference for local URLs', () => {
    expect(resolveOpenTarget('http://localhost:3000', preferences())).toBe('veron');
    expect(
      resolveOpenTarget('http://localhost:3000', preferences({ localOpen: 'chromium' }))
    ).toBe('chromium');
    // The preference for links does not touch the local URLs.
    expect(
      resolveOpenTarget(
        'http://localhost:3000',
        preferences({ defaultOpen: 'chromium', localOpen: 'veron' })
      )
    ).toBe('veron');
  });

  it('sends the link outside when Veron may not manage the browser', () => {
    expect(
      resolveOpenTarget('https://example.com', preferences({ manageEnabled: false }))
    ).toBe('chromium');
    expect(
      resolveOpenTarget(
        'http://localhost:3000',
        preferences({ manageEnabled: false, localOpen: 'veron' })
      )
    ).toBe('chromium');
  });

  it('keeps the URL of a remote machine in the built-in browser', () => {
    // The external browser would open the local machine instead of the remote.
    expect(
      resolveOpenTarget(
        'http://localhost:3000',
        preferences({ localOpen: 'chromium' }),
        { isRemoteSession: true }
      )
    ).toBe('veron');
  });
});

describe('the route of the traffic', () => {
  it('is direct when the setting says so', () => {
    expect(resolveRoute('direct', { serverIds: ['a', 'b'] })).toEqual({
      serverId: null,
      proxyPort: null,
    });
  });

  it('goes through the first configured server', () => {
    expect(resolveRoute('ssh', { serverIds: ['a', 'b'] })).toEqual({
      serverId: 'a',
      proxyPort: null,
    });
    // Without a server there is nothing to route through.
    expect(resolveRoute('ssh', { serverIds: [] })).toEqual({
      serverId: null,
      proxyPort: null,
    });
  });

  it('goes through the local proxy', () => {
    expect(resolveRoute('socks5', { serverIds: ['a'] })).toEqual({
      serverId: null,
      proxyPort: LOCAL_SOCKS5_PORT,
    });
  });

  it('obeys the profile picked by hand', () => {
    expect(
      resolveRoute('direct', { serverIds: ['a', 'b'], explicitServerId: 'b' })
    ).toEqual({ serverId: 'b', proxyPort: null });
  });
});
