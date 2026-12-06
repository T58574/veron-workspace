import { describe, it, expect, vi, beforeEach } from 'vitest';
import { RemoteServer } from '../types';

const mocks = vi.hoisted(() => ({
  fetchServers: vi.fn(),
  saveServer: vi.fn(),
  deleteServer: vi.fn(),
}));

vi.mock('./api/servers', () => ({
  DEFAULT_SSH_PORT: 22,
  fetchServers: mocks.fetchServers,
  saveServer: mocks.saveServer,
  deleteServer: mocks.deleteServer,
}));

type Registry = typeof import('./serverRegistry');

let registry: Registry;

function server(id: string, host: string, port = 22): RemoteServer {
  return {
    id,
    name: id,
    host,
    port,
    user: 'root',
    reverse_tunnel: false,
    forward_ports: [],
  };
}

beforeEach(async () => {
  vi.resetModules();
  mocks.fetchServers.mockReset();
  mocks.saveServer.mockReset();
  mocks.deleteServer.mockReset();
  registry = await import('./serverRegistry');
});

describe('the registry of the servers', () => {
  it('fetches the list once and shares it', async () => {
    mocks.fetchServers.mockResolvedValue([server('a', '10.0.0.1')]);

    const [first, second] = await Promise.all([
      registry.loadServers(),
      registry.loadServers(),
    ]);

    expect(first).toBe(second);
    expect(mocks.fetchServers).toHaveBeenCalledTimes(1);

    // The list is cached: the next reader gets it without a request.
    await registry.loadServers();
    expect(mocks.fetchServers).toHaveBeenCalledTimes(1);
  });

  it('fetches the list again when it is forced', async () => {
    mocks.fetchServers.mockResolvedValue([server('a', '10.0.0.1')]);

    await registry.loadServers();
    await registry.loadServers({ force: true });

    expect(mocks.fetchServers).toHaveBeenCalledTimes(2);
  });

  it('keeps the servers without the duplicates', async () => {
    mocks.fetchServers.mockResolvedValue([
      server('a', '10.0.0.1'),
      server('b', '10.0.0.1'),
      server('c', '10.0.0.2'),
    ]);

    await registry.loadServers();

    expect(registry.getServers().map((s) => s.id)).toEqual(['a', 'b', 'c']);
    // The same machine twice: one browser profile per machine.
    expect(registry.getUniqueServers().map((s) => s.id)).toEqual(['a', 'c']);
  });

  it('tells the readers when the list changes', async () => {
    mocks.fetchServers.mockResolvedValue([server('a', '10.0.0.1')]);
    const listener = vi.fn();
    const unsubscribe = registry.subscribeServers(listener);

    await registry.loadServers();
    expect(listener).toHaveBeenCalledTimes(1);

    unsubscribe();
    await registry.loadServers({ force: true });
    expect(listener).toHaveBeenCalledTimes(1);
  });

  it('refreshes the list after a change', async () => {
    mocks.fetchServers.mockResolvedValue([server('a', '10.0.0.1')]);
    mocks.saveServer.mockResolvedValue(server('b', '10.0.0.2'));
    mocks.deleteServer.mockResolvedValue(undefined);

    await registry.loadServers();

    await registry.saveServer({ name: 'b' });
    expect(mocks.saveServer).toHaveBeenCalledTimes(1);
    expect(mocks.fetchServers).toHaveBeenCalledTimes(2);

    await registry.removeServer('a');
    expect(mocks.deleteServer).toHaveBeenCalledWith('a');
    expect(mocks.fetchServers).toHaveBeenCalledTimes(3);
  });
});
