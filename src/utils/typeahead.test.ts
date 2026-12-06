import { describe, it, expect } from 'vitest';
import { extractVisibleText } from './typeahead';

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
    // Tab and newline are printable enough to keep.
    expect(extractVisibleText('a\tb\nc')).toBe('a\tb\nc');
  });

  it('handles an empty string', () => {
    expect(extractVisibleText('')).toBe('');
  });
});
