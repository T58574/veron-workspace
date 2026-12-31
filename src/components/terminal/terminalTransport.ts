/**
 * The wire of a terminal session: the socket, the reconnect policy, the frames.
 *
 * The desktop pane and the mobile pane each carried their own copy of these
 * rules: the backoff (1000 ms, ×1.5 per attempt, capped at 8000 ms, ten
 * attempts), the immediate reconnect when the tab wakes up, the rule that the
 * first chunk after a connect is the replayed history, and the two frames the
 * server understands.
 *
 * This module owns them once. The socket and the environment are injected, so
 * the tests drive the whole policy without a server and without a browser.
 */

/** The part of a WebSocket the transport needs. */
export interface TerminalSocket {
  binaryType: string;
  readonly readyState: number;
  send(data: string): void;
  close(code?: number): void;
  onopen: ((event: Event) => void) | null;
  onmessage: ((event: MessageEvent) => void) | null;
  onclose: ((event: CloseEvent) => void) | null;
  onerror: ((event: Event) => void) | null;
}

/** The states of a socket, named so this module needs no DOM to talk about them. */
export const SOCKET_CONNECTING = 0;
export const SOCKET_OPEN = 1;
export const SOCKET_CLOSED = 3;

/** The close code of an ordinary shutdown: the server reads it as "do not retry". */
export const NORMAL_CLOSURE = 1000;

/** The backoff of the reconnect. */
export const RECONNECT_BASE_DELAY_MS = 1000;
export const RECONNECT_FACTOR = 1.5;
export const RECONNECT_MAX_DELAY_MS = 8000;
export const MAX_RECONNECT_ATTEMPTS = 10;

/** How long to wait before the attempt that follows `attempt`. */
export function reconnectDelay(attempt: number): number {
  return Math.min(
    RECONNECT_BASE_DELAY_MS * Math.pow(RECONNECT_FACTOR, attempt),
    RECONNECT_MAX_DELAY_MS
  );
}

/**
 * How long the transport waits after the socket opens before it measures the
 * terminal: the terminal needs a moment to be laid out.
 */
export const OPEN_SETTLE_MS = 100;

/** What the transport needs from the world around it. */
export interface TerminalEnvironment {
  /** Is the page in front of the user right now? */
  isVisible: () => boolean;
  /** Calls back when the network comes back or the page wakes up. */
  onWake: (handler: () => void) => () => void;
}

/** The browser the transport lives in. */
export const browserEnvironment: TerminalEnvironment = {
  isVisible: () => document.visibilityState === 'visible',
  onWake: (handler) => {
    window.addEventListener('online', handler);
    document.addEventListener('visibilitychange', handler);
    return () => {
      window.removeEventListener('online', handler);
      document.removeEventListener('visibilitychange', handler);
    };
  },
};

export interface TerminalTransportOptions {
  /** The session the socket belongs to. */
  sessionId: string;
  /** Creates the socket. Injected, so the tests drive a fake one. */
  createSocket: (sessionId: string) => TerminalSocket;
  /**
   * Every chunk the server sends.
   *
   * `isHistory` is true for the first chunk after a connect: the server
   * replays the scrollback in it before the live output starts.
   */
  onMessage: (chunk: string | Uint8Array, isHistory: boolean) => void;
  /** The session is gone: stop reconnecting. */
  isSessionAlive: () => boolean;
  /** The size of the terminal, sent when the socket opens. */
  getSize?: () => { rows: number; cols: number } | null;
  /** The socket is open. `isReconnect` is true for every connect but the first. */
  onOpen?: (isReconnect: boolean) => void;
  /** The terminal has settled: fit it now, its size is about to be sent. */
  onReady?: () => void;
  /** The world around the transport. */
  environment?: TerminalEnvironment;
}

/**
 * The connection to a terminal session.
 *
 * The transport is the only thing that talks to the socket: the panes write
 * to the terminal, the transport carries the bytes.
 */
export class TerminalTransport {
  private socket: TerminalSocket | null = null;
  private retryCount = 0;
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private openTimer: ReturnType<typeof setTimeout> | null = null;
  private isFirstChunk = true;
  private hasOpened = false;
  private isDisposed = false;
  private unwake: (() => void) | null = null;
  private readonly environment: TerminalEnvironment;

  constructor(private readonly options: TerminalTransportOptions) {
    this.environment = options.environment ?? browserEnvironment;
  }

  /** Opens the socket and starts watching for the page to wake up. */
  start(): void {
    if (this.isDisposed) return;
    this.openSocket();
    this.unwake = this.environment.onWake(() => this.handleWake());
  }

  /** Closes the socket and stops watching. */
  dispose(): void {
    this.isDisposed = true;
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    if (this.openTimer) {
      clearTimeout(this.openTimer);
      this.openTimer = null;
    }
    this.unwake?.();
    this.unwake = null;

    const socket = this.socket;
    this.socket = null;
    if (
      socket &&
      (socket.readyState === SOCKET_OPEN || socket.readyState === SOCKET_CONNECTING)
    ) {
      socket.close(NORMAL_CLOSURE);
    }
  }

  /** Sends the keystrokes to the shell. */
  sendInput(data: string): boolean {
    const socket = this.socket;
    if (!socket || socket.readyState !== SOCKET_OPEN) return false;
    socket.send(JSON.stringify({ type: 'input', data }));
    return true;
  }

  /** Tells the server how many rows and columns the terminal has. */
  sendResize(rows: number, cols: number): boolean {
    const socket = this.socket;
    if (!socket || socket.readyState !== SOCKET_OPEN) return false;
    socket.send(JSON.stringify({ type: 'resize', rows, cols }));
    return true;
  }

  /** Is the socket open right now? */
  get isOpen(): boolean {
    return !!this.socket && this.socket.readyState === SOCKET_OPEN;
  }

  /** Re-establishes the connection immediately if disconnected or stalled. */
  reconnect(): void {
    if (this.isDisposed) return;
    if (!this.options.isSessionAlive()) return;

    this.retryCount = 0;
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    const socket = this.socket;
    if (!socket || socket.readyState !== SOCKET_OPEN) {
      if (socket && socket.readyState === SOCKET_CONNECTING) {
        socket.onopen = null;
        socket.onmessage = null;
        socket.onclose = null;
        socket.onerror = null;
        socket.close(NORMAL_CLOSURE);
      }
      this.openSocket();
    }
  }

  private openSocket(): void {
    if (this.isDisposed) return;

    const socket = this.options.createSocket(this.options.sessionId);
    socket.binaryType = 'arraybuffer';
    this.socket = socket;

    socket.onopen = () => this.handleOpen();
    socket.onmessage = (event) => this.handleMessage(event);
    socket.onclose = (event) => this.handleClose(event);
    socket.onerror = () => {
      // The close handler owns the reconnect.
    };
  }

  private handleOpen(): void {
    this.retryCount = 0;
    const isReconnect = this.hasOpened;
    this.hasOpened = true;
    // The server replays the scrollback on every connect.
    this.isFirstChunk = true;
    this.options.onOpen?.(isReconnect);

    if (this.openTimer) clearTimeout(this.openTimer);
    this.openTimer = setTimeout(() => {
      this.openTimer = null;
      if (this.isDisposed) return;
      this.options.onReady?.();
      const size = this.options.getSize?.();
      if (size && size.rows && size.cols) {
        this.sendResize(size.rows, size.cols);
      }
    }, OPEN_SETTLE_MS);
  }

  private handleMessage(event: MessageEvent): void {
    const data = event.data;
    const payload = typeof data === 'string' ? data : new Uint8Array(data);
    const isHistory = this.isFirstChunk;
    this.isFirstChunk = false;
    this.options.onMessage(payload, isHistory);
  }

  private handleClose(event: CloseEvent): void {
    if (this.isDisposed) return;
    if (!this.options.isSessionAlive()) return;

    if (event.code !== NORMAL_CLOSURE && this.retryCount < MAX_RECONNECT_ATTEMPTS) {
      const delay = reconnectDelay(this.retryCount);
      this.retryCount++;
      if (this.reconnectTimer) clearTimeout(this.reconnectTimer);
      this.reconnectTimer = setTimeout(() => {
        this.reconnectTimer = null;
        this.openSocket();
      }, delay);
    }
  }

  private handleWake(): void {
    if (this.isDisposed) return;
    if (!this.options.isSessionAlive()) return;
    if (!this.environment.isVisible()) return;

    const socket = this.socket;
    if (!socket || socket.readyState === SOCKET_CLOSED) {
      this.retryCount = 0;
      if (this.reconnectTimer) {
        clearTimeout(this.reconnectTimer);
        this.reconnectTimer = null;
      }
      this.openSocket();
    }
  }
}
