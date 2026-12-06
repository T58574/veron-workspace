/**
 * The decisions of the built-in browser: where a link opens and which route
 * its traffic takes.
 *
 * The settings of the browser used to be written and never read: the toggles
 * in the settings panel promised a behaviour the app did not have. These
 * functions are the place where the promise becomes a decision, and they are
 * pure, so the rules can be tested without a browser and without a server.
 */

import {
  BrowserOpenTarget,
  BrowserPreferences,
  BrowserTrafficRouting,
} from './preferences';

/**
 * The local SOCKS5 proxy of the user.
 *
 * The routing through a proxy of the user's own (a client on 127.0.0.1 that
 * Veron does not manage) is a fixed port: the proxy is already running, the
 * traffic only has to be pointed at it.
 */
export const LOCAL_SOCKS5_PORT = 1080;

/** The hosts that serve this machine. */
const LOCAL_HOSTS = ['localhost', '127.0.0.1', '0.0.0.0', '[::1]', '::1'];

/** The host of a URL, without the scheme, the port and the path. */
function hostOf(url: string): string {
  const withoutScheme = url.trim().replace(/^[a-z][a-z0-9+.-]*:\/\//i, '');
  const authority = withoutScheme.split(/[/?#]/)[0];
  if (authority.startsWith('[')) {
    // An IPv6 host: the port follows the closing bracket.
    const end = authority.indexOf(']');
    return end === -1
      ? authority.toLowerCase()
      : authority.slice(0, end + 1).toLowerCase();
  }
  return authority.split(':')[0].toLowerCase();
}

/** Does this URL serve this machine? */
export function isLocalUrl(url: string): boolean {
  if (!url.trim()) return false;
  return LOCAL_HOSTS.includes(hostOf(url));
}

/**
 * Where does this link open?
 *
 * * Veron does not manage the built-in browser → the link goes outside.
 * * The URL belongs to the remote machine of the session → only the built-in
 *   browser reaches it, through the tunnel of the server.
 * * A URL of this machine → the preference for local URLs.
 * * Any other URL → the preference for links.
 */
export function resolveOpenTarget(
  url: string,
  preferences: BrowserPreferences,
  options: { isRemoteSession?: boolean } = {}
): BrowserOpenTarget {
  if (!preferences.manageEnabled) return 'chromium';

  const local = isLocalUrl(url);
  if (local && options.isRemoteSession) return 'veron';

  return local ? preferences.localOpen : preferences.defaultOpen;
}

/** The route the traffic of the browser takes. */
export interface BrowserRoute {
  /** The SSH server whose tunnel carries the traffic. */
  serverId: string | null;
  /** A local SOCKS5 proxy that carries the traffic. */
  proxyPort: number | null;
}

/**
 * Which route does the traffic take?
 *
 * A profile picked by hand wins over the setting: the setting is the
 * default, not an override of the user's choice.
 */
export function resolveRoute(
  routing: BrowserTrafficRouting,
  context: { serverIds: string[]; explicitServerId?: string | null }
): BrowserRoute {
  if (context.explicitServerId) {
    return { serverId: context.explicitServerId, proxyPort: null };
  }

  switch (routing) {
    case 'ssh': {
      // The first configured server carries the traffic.
      return { serverId: context.serverIds[0] ?? null, proxyPort: null };
    }
    case 'socks5':
      return { serverId: null, proxyPort: LOCAL_SOCKS5_PORT };
    case 'direct':
    default:
      return { serverId: null, proxyPort: null };
  }
}
