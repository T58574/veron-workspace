import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import {
  MAX_RECONNECT_ATTEMPTS,
  NORMAL_CLOSURE,
  OPEN_SETTLE_MS,
  SOCKET_CLOSED,
  SOCKET_CONNECTING,
  SOCKET_OPEN,
  TerminalEnvironment,
  TerminalSocket,
  TerminalTransport,
  reconnectDelay,
} from './terminalTransport';

/** A socket that does nothing on its own: the test drives every step. */
class FakeSocket implements TerminalSocket {
  binaryType = '';
  readyState = SOCKET_CONNECTING;
  onopen: ((event: Event) => void) | null = null;
  onmessage: ((event: MessageEvent) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  onerror: ((event: Event) => void) | null = null;
  readonly sent: string[] = [];
  closedWith: number | null = null;

  send(data: string): void {
    this.sent.push(data);
  }

  close(code?: number): void {
    this.closedWith = code ?? null;
    this.readyState = SOCKET_CLOSED;
  }

  open(): void {
    this.readyState = SOCKET_OPEN;
    this.onopen?.({} as Event);
  }

  receive(data: string | ArrayBuffer): void {
    this.onmessage?.({ data } as MessageEvent);
  }

  serverClose(code: number): void {
    this.readyState = SOCKET_CLOSED;
    this.onclose?.({ code } as CloseEvent);
  }
}

/** The world around the transport: visible, and awake on demand. */
function fakeEnvironment(visible = true) {
  let wake: (() => void) | null = null;
  const environment: TerminalEnvironment = {
    isVisible: () => visible,
    onWake: (handler) => {
      wake = handler;
      return () => {
        wake = null;
      };
    },
  };
  return {
    environment,
    wake: () => wake?.(),
    hide: () => {
      visible = false;
    },
  };
}

function setup(options: { alive?: boolean; size?: { rows: number; cols: number } | null } = {}) {
  const sockets: FakeSocket[] = [];
  const chunks: { chunk: string | Uint8Array; isHistory: boolean }[] = [];
  const world = fakeEnvironment();

  const transport = new TerminalTransport({
    sessionId: 'session-1',
    createSocket: () => {
      const socket = new FakeSocket();
      sockets.push(socket);
      return socket;
    },
    onMessage: (chunk, isHistory) => {
      chunks.push({ chunk, isHistory });
    },
    isSessionAlive: () => options.alive ?? true,
    getSize: () => options.size ?? null,
    environment: world.environment,
  });

  return { transport, sockets, chunks, world };
}

describe('the reconnect backoff', () => {
  it('grows and is capped', () => {
    expect(reconnectDelay(0)).toBe(1000);
    expect(reconnectDelay(1)).toBe(1500);
    expect(reconnectDelay(2)).toBe(2250);
    expect(reconnectDelay(10)).toBe(8000);
  });
});

describe('the terminal transport', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('marks the first chunk after a connect as the replayed history', () => {
    const { transport, sockets, chunks } = setup();
    transport.start();

    sockets[0].open();
    sockets[0].receive('history');
    sockets[0].receive('live');

    expect(chunks.map((c) => c.chunk)).toEqual(['history', 'live']);
    expect(chunks.map((c) => c.isHistory)).toEqual([true, false]);
  });

  it('sends the size of the terminal once the socket is open', () => {
    const { transport, sockets } = setup({ size: { rows: 24, cols: 80 } });
    transport.start();
    sockets[0].open();

    vi.advanceTimersByTime(OPEN_SETTLE_MS);

    expect(sockets[0].sent).toEqual([
      JSON.stringify({ type: 'resize', rows: 24, cols: 80 }),
    ]);
  });

  it('sends no size while the terminal has none', () => {
    const { transport, sockets } = setup();
    transport.start();
    sockets[0].open();

    vi.advanceTimersByTime(OPEN_SETTLE_MS);

    // The size comes from the terminal; without one nothing is sent.
    expect(sockets[0].sent).toEqual([]);
  });

  it('sends the frames the server understands', () => {
    const { transport, sockets } = setup();
    transport.start();
    sockets[0].open();

    expect(transport.sendInput('ls\n')).toBe(true);
    expect(transport.sendResize(24, 80)).toBe(true);

    expect(sockets[0].sent).toEqual([
      JSON.stringify({ type: 'input', data: 'ls\n' }),
      JSON.stringify({ type: 'resize', rows: 24, cols: 80 }),
    ]);
  });

  it('does not send anything while the socket is closed', () => {
    const { transport, sockets } = setup();
    transport.start();

    expect(transport.sendInput('ls\n')).toBe(false);
    expect(transport.isOpen).toBe(false);

    sockets[0].open();
    expect(transport.isOpen).toBe(true);
  });

  it('reconnects with the backoff after an abnormal close', () => {
    const { transport, sockets } = setup();
    transport.start();
    sockets[0].open();

    sockets[0].serverClose(1006);
    expect(sockets).toHaveLength(1);

    vi.advanceTimersByTime(999);
    expect(sockets).toHaveLength(1);

    vi.advanceTimersByTime(1);
    expect(sockets).toHaveLength(2);
  });

  it('gives up after ten attempts', () => {
    const { transport, sockets } = setup();
    transport.start();

    for (let attempt = 0; attempt < MAX_RECONNECT_ATTEMPTS + 2; attempt++) {
      sockets[sockets.length - 1].serverClose(1006);
      vi.advanceTimersByTime(8000);
    }

    // The first socket plus one attempt per round: ten tries, then silence.
    expect(sockets).toHaveLength(MAX_RECONNECT_ATTEMPTS + 1);
  });

  it('does not retry an ordinary close', () => {
    const { transport, sockets } = setup();
    transport.start();
    sockets[0].open();

    sockets[0].serverClose(NORMAL_CLOSURE);
    vi.advanceTimersByTime(30000);

    expect(sockets).toHaveLength(1);
  });

  it('does not retry a session that is gone', () => {
    const { transport, sockets } = setup({ alive: false });
    transport.start();

    sockets[0].serverClose(1006);
    vi.advanceTimersByTime(30000);

    expect(sockets).toHaveLength(1);
  });

  it('reconnects at once when the page wakes up', () => {
    const { transport, sockets, world } = setup();
    transport.start();
    sockets[0].open();

    sockets[0].serverClose(NORMAL_CLOSURE);
    world.wake();

    expect(sockets).toHaveLength(2);
  });

  it('waits when the page is not in front of the user', () => {
    const { transport, sockets, world } = setup();
    transport.start();
    sockets[0].open();

    sockets[0].serverClose(NORMAL_CLOSURE);
    world.hide();
    world.wake();

    expect(sockets).toHaveLength(1);
  });

  it('closes the socket when it is disposed', () => {
    const { transport, sockets } = setup();
    transport.start();
    sockets[0].open();

    transport.dispose();

    expect(sockets[0].closedWith).toBe(NORMAL_CLOSURE);
    expect(transport.isOpen).toBe(false);
  });

  it('reconnects explicitly when called and socket is closed', () => {
    const { transport, sockets } = setup();
    transport.start();
    sockets[0].open();

    sockets[0].serverClose(NORMAL_CLOSURE);
    expect(sockets).toHaveLength(1);

    transport.reconnect();
    expect(sockets).toHaveLength(2);
  });

  it('does nothing on reconnect if socket is already open', () => {
    const { transport, sockets } = setup();
    transport.start();
    sockets[0].open();

    transport.reconnect();
    expect(sockets).toHaveLength(1);
  });
});
