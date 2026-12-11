import { Terminal } from '@xterm/xterm';
import { PREFERENCE_KEYS, readBoolean } from '../services/preferences';

const EXCLUDED_PROCESSES = new Set([
  'vim',
  'vi',
  'nvim',
  'nano',
  'emacs',
  'htop',
  'top',
  'btop',
  'less',
  'more',
  'man',
  'mc',
  'ranger',
  'tmux',
  'screen',
  'fzf',
]);

export function isLocalEchoEnabled(): boolean {
  // Disabled by default so passwords, PINs, OTPs, and API keys are never
  // echoed in plaintext before the remote PTY disables ECHO.
  return readBoolean(PREFERENCE_KEYS.localEcho, false);
}

/**
 * Strips ANSI escape sequences and non-printable control characters from server output
 * to isolate visible textual characters for prediction matching.
 */
export function extractVisibleText(text: string): string {
  return (
    text
      // The control characters below are the point of this function: they
      // match ANSI escape sequences and other non-printable bytes.
      // oxlint-disable-next-line no-control-regex
      .replace(/\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)/g, '')
      // oxlint-disable-next-line no-control-regex
      .replace(/\x1b\[[0-9;?]*[a-zA-Z]/g, '')
      // oxlint-disable-next-line no-control-regex
      .replace(/\x1b[()][A-Za-z0-9]/g, '')
      // oxlint-disable-next-line no-control-regex
      .replace(/[\x00-\x08\x0b\x0c\x0e-\x1f]/g, '')
  );
}

export class TypeaheadHandler {
  private term: Terminal;
  private sendFn: (data: string) => void;
  private queue: string[] = [];
  private activeProcess: string | null = null;

  constructor(term: Terminal, sendFn: (data: string) => void) {
    this.term = term;
    this.sendFn = sendFn;
  }

  public setActiveProcess(proc: string | null): void {
    this.activeProcess = proc;
    if (proc && EXCLUDED_PROCESSES.has(proc.toLowerCase())) {
      this.reset();
    }
  }

  /**
   * Determine whether speculative local echo should be used for this keystroke.
   */
  private shouldPredict(): boolean {
    if (!isLocalEchoEnabled()) return false;

    // 1. Alternate screen buffer active (e.g. vim, nano, htop, less, full-screen TUIs)
    if (this.term.buffer.active.type === 'alternate') {
      return false;
    }

    // 2. Known interactive full-screen application running
    if (this.activeProcess && EXCLUDED_PROCESSES.has(this.activeProcess.toLowerCase())) {
      return false;
    }

    // 3. Secret/credential prompt detection (prevent echoing secrets on screen)
    try {
      const buffer = this.term.buffer.active;
      const absCursorY = buffer.baseY + buffer.cursorY;
      const currentLine = buffer.getLine(absCursorY)?.translateToString().toLowerCase() || '';
      if (
        /(password|passphrase|passcode|pin|otp|token|secret|api[_ -]?key|sudo|парол|код|секрет|ключ)/i.test(
          currentLine
        )
      ) {
        return false;
      }
    } catch {}

    // 4. Line-boundary safety: prevent line wrapping desync
    try {
      const buffer = this.term.buffer.active;
      if (buffer.cursorX + this.queue.length >= this.term.cols - 2) {
        return false;
      }
    } catch {}

    return true;
  }

  /**
   * Intercept and handle keystrokes from term.onData.
   * Returns true if the key was predicted locally, false if passed through.
   */
  public handleUserInput(data: string): boolean {
    if (!this.shouldPredict()) {
      if (this.queue.length > 0) {
        this.reset();
      }
      this.sendFn(data);
      return false;
    }

    // Backspace handling
    if (data === '\x7f' || data === '\b') {
      if (this.queue.length > 0) {
        this.queue.pop();
        this.term.write('\b \b');
        this.sendFn(data);
        return true;
      }
      this.sendFn(data);
      return false;
    }

    // Single printable character (ASCII or Unicode)
    if (data.length === 1 && data >= ' ' && data !== '\x7f') {
      this.queue.push(data);
      // Render immediately with faint / dimmed styling (\x1b[2m)
      this.term.write(`\x1b[2m${data}\x1b[22m`);
      this.sendFn(data);
      return true;
    }

    // Newline, control keys, Tab, or escape sequences: flush predictions
    if (this.queue.length > 0) {
      this.reset();
    }
    this.sendFn(data);
    return false;
  }

  /**
   * Reconcile server output with unconfirmed predictions.
   * rawWrite receives the unmodified chunk to pass to term.write().
   */
  public handleServerOutput(
    chunk: string | Uint8Array,
    rawWrite: (data: string | Uint8Array) => void
  ): void {
    // Fast path: no unconfirmed predictions
    if (this.queue.length === 0) {
      rawWrite(chunk);
      return;
    }

    // Decode chunk to string if needed
    const chunkStr =
      typeof chunk === 'string'
        ? chunk
        : new TextDecoder('utf-8', { fatal: false }).decode(chunk);

    // Check for newlines or full screen resets: invalidate predictions
    if (chunkStr.includes('\n') || chunkStr.includes('\r') || chunkStr.includes('\x1b[2J')) {
      const count = this.queue.length;
      this.queue = [];
      if (count > 0) {
        this.term.write(`\x1b[${count}D\x1b[K`);
      }
      rawWrite(chunk);
      return;
    }

    const visible = extractVisibleText(chunkStr);
    const count = this.queue.length;

    // Rollback the speculative characters
    this.term.write(`\x1b[${count}D\x1b[K`);

    // Match leading characters of server visible text against prediction queue
    let matched = 0;
    while (
      matched < this.queue.length &&
      matched < visible.length &&
      this.queue[matched] === visible[matched]
    ) {
      matched++;
    }

    if (matched > 0) {
      this.queue.splice(0, matched);
    } else if (visible.length > 0) {
      this.queue = [];
    }

    // Write authoritative server chunk
    rawWrite(chunk);

    // Redraw any remaining unconfirmed predictions in faint style
    if (this.queue.length > 0) {
      const remaining = this.queue.join('');
      this.term.write(`\x1b[2m${remaining}\x1b[22m`);
    }
  }

  /**
   * Roll back any unconfirmed predictions and reset state.
   */
  public reset(): void {
    if (this.queue.length > 0) {
      const count = this.queue.length;
      this.queue = [];
      try {
        this.term.write(`\x1b[${count}D\x1b[K`);
      } catch {}
    }
  }

  public dispose(): void {
    this.reset();
  }
}
