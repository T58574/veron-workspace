import { describe, it, expect } from 'vitest';
import { isKey } from './terminalKeys';

/** A keyboard event with the fields the detection reads. */
function keyEvent(key: string, code = ''): KeyboardEvent {
  return { key, code } as KeyboardEvent;
}

describe('the letters of the keyboard', () => {
  it('matches the character the key produced', () => {
    expect(isKey(keyEvent('c'), 'c')).toBe(true);
    expect(isKey(keyEvent('C'), 'c')).toBe(true);
    expect(isKey(keyEvent('v'), 'v')).toBe(true);
    expect(isKey(keyEvent('x'), 'c')).toBe(false);
  });

  it('matches the physical key whatever the layout is', () => {
    expect(isKey(keyEvent('с', 'KeyC'), 'c')).toBe(true);
    expect(isKey(keyEvent('щ', 'KeyW'), 'w')).toBe(true);
    expect(isKey(keyEvent('м', 'KeyV'), 'v')).toBe(true);
  });

  it('matches the letter of the Russian layout', () => {
    expect(isKey(keyEvent('с'), 'c')).toBe(true);
    expect(isKey(keyEvent('С'), 'c')).toBe(true);
    expect(isKey(keyEvent('м'), 'v')).toBe(true);
    expect(isKey(keyEvent('ь'), 'm')).toBe(true);
    expect(isKey(keyEvent('ц'), 'w')).toBe(true);
    expect(isKey(keyEvent('а'), 'f')).toBe(true);
    expect(isKey(keyEvent('е'), 't')).toBe(true);
    expect(isKey(keyEvent('в'), 'd')).toBe(true);
    expect(isKey(keyEvent('и'), 'b')).toBe(true);
    expect(isKey(keyEvent('к'), 'r')).toBe(true);
  });

  it('does not confuse the letters of the two alphabets', () => {
    // The Russian 'т' is the Latin 'n' by layout, not the Latin 'c'.
    expect(isKey(keyEvent('т'), 'c')).toBe(false);
    expect(isKey(keyEvent('щ'), 'c')).toBe(false);
    expect(isKey(keyEvent('с'), 'n')).toBe(false);
  });
});
