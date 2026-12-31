import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import {
  extractVisibleText,
  isLocalEchoEnabled,
  isPrintableSingleChar,
  TypeaheadHandler,
} from './typeahead';

function createMockTerm(initialLine = 'user@host:~$ ', cursorX = initialLine.length) {
  let line = initialLine;
  let cx = cursorX;
  const buf = {
    type: 'normal' as 'normal' | 'alternate',
    baseY: 0,
    viewportY: 0,
    cursorY: 0,
    get cursorX() {
      return cx;
    },
    getLine: () => ({
      translateToString: () => line,
    }),
  };

  return {
    cols: 80,
    rows: 24,
    options: { fontFamily: 'monospace', fontSize: 13 },
    buffer: { active: buf },
    write: vi.fn(),
    setLine(nextLine: string, nextCursorX = nextLine.length) {
      line = nextLine;
      cx = nextCursorX;
    },
    setBufferType(t: 'normal' | 'alternate') {
      buf.type = t;
    },
  };
}

describe('extractVisibleText', () => {
  it('keeps plain text untouched', () => {
    expect(extractVisibleText('hello world')).toBe('hello world');
  });

  it('strips CSI sequences', () => {
    expect(extractVisibleText('\x1b[31mred\x1b[0m')).toBe('red');
    expect(extractVisibleText('\x1b[2J\x1b[Hcleared')).toBe('cleared');
  });

  it('strips OSC sequences', () => {
    expect(extractVisibleText('\x1b]0;window title\x07text')).toBe('text');
    expect(extractVisibleText('\x1b]0;window title\x1b\\text')).toBe('text');
  });

  it('strips character set selectors', () => {
    expect(extractVisibleText('\x1b(Bplain')).toBe('plain');
  });

  it('strips other control characters but keeps the printable ones', () => {
    expect(extractVisibleText('a\x00b\x1fc')).toBe('abc');
    expect(extractVisibleText('a\tb\nc')).toBe('a\tb\nc');
  });

  it('handles an empty string', () => {
    expect(extractVisibleText('')).toBe('');
  });
});

describe('isLocalEchoEnabled & isPrintableSingleChar', () => {
  it('resolves auto/always/off modes properly', () => {
    expect(isLocalEchoEnabled(true, 'auto')).toBe(true);
    expect(isLocalEchoEnabled(false, 'auto')).toBe(false);
    expect(isLocalEchoEnabled(false, 'always')).toBe(true);
    expect(isLocalEchoEnabled(true, 'off')).toBe(false);
  });

  it('detects printable ASCII and Cyrillic characters', () => {
    expect(isPrintableSingleChar('a')).toBe(true);
    expect(isPrintableSingleChar('Ж')).toBe(true);
    expect(isPrintableSingleChar(' ')).toBe(true);
    expect(isPrintableSingleChar('\r')).toBe(false);
    expect(isPrintableSingleChar('\x7f')).toBe(false);
    expect(isPrintableSingleChar('ab')).toBe(false);
  });
});

describe('TypeaheadHandler (non-destructive overlay)', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('queues printable input without calling term.write and reconciles from buffer', () => {
    const term = createMockTerm('user@host:~$ ');
    const send = vi.fn();
    const onOffset = vi.fn();
    const handler = new TypeaheadHandler(term as any, send, {
      isRemote: true,
      onPredictedOffsetChange: onOffset,
    });

    expect(handler.handleUserInput('l')).toBe(true);
    expect(handler.handleUserInput('s')).toBe(true);
    expect(term.write).not.toHaveBeenCalled();
    expect(send).toHaveBeenCalledTimes(2);
    expect(handler.getPendingText()).toBe('ls');
    expect(onOffset).toHaveBeenLastCalledWith(2);

    // Server echoes 'l' first
    term.setLine('user@host:~$ l');
    handler.reconcileAfterWrite();
    expect(handler.getPendingText()).toBe('s');
    expect(onOffset).toHaveBeenLastCalledWith(1);

    // Server echoes 's'
    term.setLine('user@host:~$ ls');
    handler.reconcileAfterWrite();
    expect(handler.getPendingText()).toBe('');
    expect(onOffset).toHaveBeenLastCalledWith(0);
    handler.dispose();
  });

  it('handles backspace and Cyrillic input cleanly', () => {
    const term = createMockTerm('> ');
    const send = vi.fn();
    const handler = new TypeaheadHandler(term as any, send, { isRemote: true });

    expect(handler.handleUserInput('п')).toBe(true);
    expect(handler.handleUserInput('р')).toBe(true);
    expect(handler.getPendingText()).toBe('пр');

    expect(handler.handleUserInput('\x7f')).toBe(true);
    expect(handler.getPendingText()).toBe('п');
    expect(term.write).not.toHaveBeenCalled();
    handler.dispose();
  });

  it('suppresses prediction on password prompts and alternate screens', () => {
    const term = createMockTerm('Password: ');
    const send = vi.fn();
    const handler = new TypeaheadHandler(term as any, send, { isRemote: true });

    expect(handler.handleUserInput('s')).toBe(false);
    expect(handler.getPendingText()).toBe('');

    term.setLine('user@host:~$ ');
    term.setBufferType('alternate');
    expect(handler.handleUserInput('j')).toBe(false);
    expect(handler.getPendingText()).toBe('');
    handler.dispose();
  });

  it('suppresses prediction after repeated unconfirmed timeouts', () => {
    const term = createMockTerm('Enter token: ');
    term.setLine('Enter secret_input: ');
    const send = vi.fn();
    const handler = new TypeaheadHandler(term as any, send, { isRemote: true });

    term.setLine('custom prompt: ');
    expect(handler.handleUserInput('a')).toBe(true);
    vi.advanceTimersByTime(700);
    expect(handler.getPendingText()).toBe('');

    expect(handler.handleUserInput('b')).toBe(true);
    vi.advanceTimersByTime(700);
    expect(handler.getPendingText()).toBe('');

    // Third keystroke is now suppressed until newline
    expect(handler.handleUserInput('c')).toBe(false);

    // Newline re-enables prediction
    handler.handleUserInput('\r');
    expect(handler.handleUserInput('l')).toBe(true);
    handler.dispose();
  });
});
