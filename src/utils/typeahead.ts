import { Terminal } from '@xterm/xterm';
import { loadLocalEchoMode, LocalEchoMode } from '../services/preferences';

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

const STALE_TIMEOUT_MS = 650;

const SECRET_PROMPT_RE =
  /(password|passphrase|passcode|pin|otp|token|secret|api[_ -]?key|sudo|парол|код|секрет|ключ)/i;

export function isLocalEchoEnabled(isRemote = true, mode: LocalEchoMode = loadLocalEchoMode()): boolean {
  if (mode === 'always') return true;
  if (mode === 'off') return false;
  return isRemote;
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

export function isPrintableSingleChar(data: string): boolean {
  const chars = Array.from(data);
  if (chars.length !== 1) return false;
  const code = chars[0].codePointAt(0) ?? 0;
  return code >= 0x20 && code !== 0x7f;
}

function charCellWidth(ch: string): number {
  const cp = ch.codePointAt(0) ?? 0;
  if (
    (cp >= 0x1100 && cp <= 0x115f) ||
    (cp >= 0x2e80 && cp <= 0xa4cf) ||
    (cp >= 0xac00 && cp <= 0xd7a3) ||
    (cp >= 0xf900 && cp <= 0xfaff) ||
    (cp >= 0xfe10 && cp <= 0xfe6f) ||
    (cp >= 0xff00 && cp <= 0xff60) ||
    (cp >= 0xffe0 && cp <= 0xffe6) ||
    (cp >= 0x20000 && cp <= 0x3fffd)
  ) {
    return 2;
  }
  return 1;
}

interface PredictedChar {
  ch: string;
  width: number;
  sentAt: number;
}

export interface TypeaheadOptions {
  isRemote?: boolean;
  containerEl?: HTMLElement | null;
  onPredictedOffsetChange?: (cols: number) => void;
}

/**
 * Non-destructive local predictive echo for SSH sessions.
 *
 * Unlike destructive `\x1b[ND\x1b[K` echo, this handler NEVER writes
 * speculative characters into the xterm buffer. Instead, it renders them in a
 * lightweight DOM overlay positioned precisely at the active cursor and shifts
 * the smooth caret immediately (<1ms). When authoritative server output lands
 * in the xterm buffer, matching predictions are retired cleanly without ever
 * corrupting prompts, TUIs, or line wrapping.
 */
export class TypeaheadHandler {
  private term: Terminal;
  private sendFn: (data: string) => void;
  private isRemote: boolean;
  private containerEl: HTMLElement | null;
  private onPredictedOffsetChange?: (cols: number) => void;
  private overlayEl: HTMLSpanElement | null = null;

  private queue: PredictedChar[] = [];
  private anchorX = 0;
  private anchorAbsY = 0;
  private activeProcess: string | null = null;
  private consecutiveMisses = 0;
  private echoSuppressedUntilNewline = false;
  private staleTimer: ReturnType<typeof setTimeout> | null = null;
  private lastOffsetCols = 0;

  constructor(
    term: Terminal,
    sendFn: (data: string) => void,
    options: TypeaheadOptions = {}
  ) {
    this.term = term;
    this.sendFn = sendFn;
    this.isRemote = options.isRemote ?? true;
    this.containerEl = options.containerEl ?? null;
    this.onPredictedOffsetChange = options.onPredictedOffsetChange;
  }

  public setActiveProcess(proc: string | null): void {
    this.activeProcess = proc;
    if (proc && EXCLUDED_PROCESSES.has(proc.toLowerCase())) {
      this.reset();
    }
  }

  public setThemeColors(fg?: string, bg?: string): void {
    if (!this.overlayEl) return;
    if (fg) this.overlayEl.style.color = fg;
    if (bg) this.overlayEl.style.backgroundColor = bg;
  }

  public getPredictedCols(): number {
    return this.queue.reduce((sum, item) => sum + item.width, 0);
  }

  public getPendingText(): string {
    return this.queue.map((item) => item.ch).join('');
  }

  private ensureOverlay(): HTMLSpanElement | null {
    if (this.overlayEl) return this.overlayEl;
    if (!this.containerEl || typeof document === 'undefined') return null;
    const screenEl = this.containerEl.querySelector('.xterm-screen') as HTMLElement | null;
    if (!screenEl) return null;

    const el = document.createElement('span');
    el.className = 'veron-typeahead-overlay';
    el.setAttribute('aria-hidden', 'true');
    el.style.position = 'absolute';
    el.style.top = '0';
    el.style.left = '0';
    el.style.pointerEvents = 'none';
    el.style.whiteSpace = 'pre';
    el.style.zIndex = '9';
    el.style.opacity = '0.9';
    el.style.display = 'none';
    el.style.color = 'var(--veron-terminal-fg, #e6e6e6)';
    el.style.backgroundColor = 'var(--veron-terminal-bg, transparent)';
    screenEl.appendChild(el);
    this.overlayEl = el;
    return el;
  }

  private measureCell(): { width: number; height: number } {
    const core = (this.term as any)._core;
    const dims = core?._renderService?.dimensions?.css?.cell;
    if (dims?.width > 0 && dims?.height > 0) {
      return { width: dims.width, height: dims.height };
    }
    const screenEl = this.containerEl?.querySelector('.xterm-screen') as HTMLElement | null;
    if (screenEl && screenEl.clientWidth > 0 && this.term.cols > 0 && this.term.rows > 0) {
      return {
        width: screenEl.clientWidth / this.term.cols,
        height: screenEl.clientHeight / this.term.rows,
      };
    }
    return { width: 8, height: 16 };
  }

  private notifyOffset(): void {
    const next = this.getPredictedCols();
    if (next !== this.lastOffsetCols) {
      this.lastOffsetCols = next;
      this.onPredictedOffsetChange?.(next);
    }
  }

  private renderOverlay(): void {
    this.notifyOffset();
    if (this.queue.length === 0) {
      if (this.overlayEl) {
        this.overlayEl.style.display = 'none';
        this.overlayEl.textContent = '';
      }
      return;
    }

    const el = this.ensureOverlay();
    if (!el) return;

    const buffer = this.term.buffer.active;
    const visibleY = this.anchorAbsY - buffer.viewportY;
    if (visibleY < 0 || visibleY >= this.term.rows) {
      el.style.display = 'none';
      return;
    }

    const cell = this.measureCell();
    const px = Math.round(this.anchorX * cell.width * 10) / 10;
    const py = Math.round(visibleY * cell.height * 10) / 10;

    el.textContent = this.getPendingText();
    el.style.fontFamily = this.term.options.fontFamily || 'monospace';
    el.style.fontSize = `${this.term.options.fontSize ?? 13}px`;
    el.style.lineHeight = `${Math.round(cell.height)}px`;
    el.style.height = `${Math.round(cell.height)}px`;
    el.style.transform = `translate3d(${px}px, ${py}px, 0)`;
    el.style.display = 'block';
  }

  private armStaleTimer(): void {
    if (this.staleTimer) clearTimeout(this.staleTimer);
    this.staleTimer = setTimeout(() => {
      this.staleTimer = null;
      if (this.queue.length > 0) {
        this.consecutiveMisses++;
        if (this.consecutiveMisses >= 2) {
          this.echoSuppressedUntilNewline = true;
        }
        this.reset();
      }
    }, STALE_TIMEOUT_MS);
  }

  /**
   * Determine whether speculative local echo should be used for this keystroke.
   */
  public shouldPredict(): boolean {
    if (!isLocalEchoEnabled(this.isRemote)) return false;
    if (this.echoSuppressedUntilNewline) return false;

    // 1. Alternate screen buffer active (vim, nano, htop, less, full-screen TUIs)
    if (this.term.buffer.active.type === 'alternate') {
      return false;
    }

    // 2. Known interactive full-screen application running
    if (this.activeProcess && EXCLUDED_PROCESSES.has(this.activeProcess.toLowerCase())) {
      return false;
    }

    // 3. Secret/credential prompt detection
    try {
      const buffer = this.term.buffer.active;
      const absCursorY = buffer.baseY + buffer.cursorY;
      const currentLine = buffer.getLine(absCursorY)?.translateToString().toLowerCase() || '';
      if (SECRET_PROMPT_RE.test(currentLine)) {
        return false;
      }
    } catch {
      return false;
    }

    // 4. Line-boundary safety: prevent wrapping desync
    try {
      const buffer = this.term.buffer.active;
      const startX = this.queue.length > 0 ? this.anchorX : buffer.cursorX;
      if (startX + this.getPredictedCols() >= this.term.cols - 2) {
        return false;
      }
    } catch {
      return false;
    }

    return true;
  }

  /**
   * Intercept keystrokes from `term.onData`. Always forwards immediately to
   * the transport so there is zero wire buffering delay.
   */
  public handleUserInput(data: string): boolean {
    const canPredict = this.shouldPredict();
    const isNewline = data === '\r' || data === '\n';

    if (isNewline) {
      this.echoSuppressedUntilNewline = false;
      this.consecutiveMisses = 0;
    }

    if (!canPredict) {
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
        if (this.queue.length === 0) {
          this.reset();
        } else {
          this.armStaleTimer();
          this.renderOverlay();
        }
        this.sendFn(data);
        return true;
      }
      this.sendFn(data);
      return false;
    }

    // Single printable character (ASCII, Cyrillic, Unicode)
    if (isPrintableSingleChar(data)) {
      const buffer = this.term.buffer.active;
      if (this.queue.length === 0) {
        this.anchorX = buffer.cursorX;
        this.anchorAbsY = buffer.baseY + buffer.cursorY;
      }
      this.queue.push({
        ch: data,
        width: charCellWidth(data),
        sentAt: typeof performance !== 'undefined' ? performance.now() : Date.now(),
      });
      this.armStaleTimer();
      this.renderOverlay();
      this.sendFn(data);
      return true;
    }

    // Control keys, Tab, Enter, arrows, paste: clear overlay immediately
    if (this.queue.length > 0) {
      this.reset();
    }
    this.sendFn(data);
    return false;
  }

  /**
   * Reconciles unconfirmed predictions against the real xterm buffer AFTER
   * authoritative server output has been written.
   */
  public reconcileAfterWrite(): void {
    if (this.queue.length === 0) return;

    const buffer = this.term.buffer.active;
    if (buffer.type === 'alternate') {
      this.reset();
      return;
    }

    const cursorAbsY = buffer.baseY + buffer.cursorY;
    if (cursorAbsY !== this.anchorAbsY) {
      this.reset();
      return;
    }

    const line = buffer.getLine(this.anchorAbsY);
    if (!line) {
      this.reset();
      return;
    }

    const lineText = line.translateToString(false);
    let matched = 0;
    let col = this.anchorX;

    while (matched < this.queue.length) {
      const item = this.queue[matched];
      if (col < lineText.length && lineText[col] === item.ch) {
        matched++;
        col += item.width;
      } else {
        break;
      }
    }

    if (matched > 0) {
      this.queue.splice(0, matched);
      this.anchorX = col;
      this.consecutiveMisses = 0;
      if (this.queue.length === 0) {
        this.reset();
      } else {
        this.armStaleTimer();
        this.renderOverlay();
      }
      return;
    }

    // If the real cursor already moved past our anchor, the server echoed
    // something different (e.g. autocomplete, prompt rewrite, or masked input).
    if (buffer.cursorX < this.anchorX) {
      this.reset();
    } else if (buffer.cursorX > this.anchorX) {
      this.anchorX = buffer.cursorX;
      this.renderOverlay();
    }
  }

  /**
   * Compatibility shim: writes raw chunk directly to xterm without mutating
   * the buffer with speculative escape sequences.
   */
  public handleServerOutput(
    chunk: string | Uint8Array,
    rawWrite: (data: string | Uint8Array) => void
  ): void {
    rawWrite(chunk);
  }

  /**
   * Clears unconfirmed predictions cleanly without touching the terminal buffer.
   */
  public reset(): void {
    if (this.staleTimer) {
      clearTimeout(this.staleTimer);
      this.staleTimer = null;
    }
    this.queue = [];
    this.renderOverlay();
  }

  public dispose(): void {
    this.reset();
    if (this.overlayEl?.parentElement) {
      this.overlayEl.parentElement.removeChild(this.overlayEl);
    }
    this.overlayEl = null;
  }
}
