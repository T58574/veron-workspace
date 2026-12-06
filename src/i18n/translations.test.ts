import { describe, it, expect } from 'vitest';
import { dictionaries, en } from '../i18n/translations';
import type { Language, Translations } from '../i18n/types';

/**
 * Walks a translation tree and yields every leaf key as a dotted path.
 */
function leafKeys(value: unknown, prefix = ''): string[] {
  if (value === null || typeof value !== 'object') {
    return [prefix];
  }
  const out: string[] = [];
  for (const [key, child] of Object.entries(value as Record<string, unknown>)) {
    out.push(...leafKeys(child, prefix ? `${prefix}.${key}` : key));
  }
  return out;
}

const LANGUAGES: Language[] = ['en', 'ru'];

describe('translations', () => {
  it('exposes a dictionary for every language', () => {
    for (const lang of LANGUAGES) {
      expect(dictionaries[lang]).toBeDefined();
    }
  });

  it('keeps the English and Russian dictionaries in sync', () => {
    const enKeys = new Set(leafKeys(en));

    for (const lang of LANGUAGES) {
      if (lang === 'en') continue;
      const keys = new Set(leafKeys(dictionaries[lang]));

      const missing = [...enKeys].filter((k) => !keys.has(k));
      const extra = [...keys].filter((k) => !enKeys.has(k));

      expect({ lang, missing }).toEqual({ lang, missing: [] });
      expect({ lang, extra }).toEqual({ lang, extra: [] });
    }
  });

  it('has no empty translation values', () => {
    for (const lang of LANGUAGES) {
      const walk = (value: unknown, path: string) => {
        if (value === null || typeof value !== 'object') {
          expect({ path, value }).toEqual({ path, value: expect.any(String) });
          if (typeof value === 'string') {
            expect(value.trim(), `${lang}.${path} is empty`).not.toBe('');
          }
          return;
        }
        for (const [key, child] of Object.entries(value as Record<string, unknown>)) {
          walk(child, path ? `${path}.${key}` : key);
        }
      };
      walk(dictionaries[lang], '');
    }
  });

  it('uses the same placeholders in every language', () => {
    const placeholders = (value: string) => (value.match(/\{[a-zA-Z0-9_]+\}/g) ?? []).sort();

    const collect = (value: unknown, path: string, out: Map<string, string[]>) => {
      if (value === null || typeof value !== 'object') {
        out.set(path, placeholders(String(value)));
        return;
      }
      for (const [key, child] of Object.entries(value as Record<string, unknown>)) {
        collect(child, path ? `${path}.${key}` : key, out);
      }
    };

    const enPlaceholders = new Map<string, string[]>();
    collect(en, '', enPlaceholders);

    for (const lang of LANGUAGES) {
      if (lang === 'en') continue;
      const other = new Map<string, string[]>();
      collect(dictionaries[lang], '', other);

      for (const [path, expected] of enPlaceholders) {
        expect({ path, actual: other.get(path) }).toEqual({ path, actual: expected });
      }
    }
  });
});

describe('interpolate', () => {
  const interpolate = (template: string, params: Record<string, string | number>) =>
    Object.entries(params).reduce(
      (acc, [key, val]) => acc.replace(new RegExp(`\\{${key}\\}`, 'g'), String(val)),
      template
    );

  it('replaces a placeholder', () => {
    expect(interpolate('Theme: {name}', { name: 'Dark' })).toBe('Theme: Dark');
  });

  it('replaces every occurrence', () => {
    expect(interpolate('{a}-{a}', { a: 'x' })).toBe('x-x');
  });

  it('leaves unknown placeholders alone', () => {
    expect(interpolate('{a} {b}', { a: 'x' })).toBe('x {b}');
  });
});

describe('Translations type', () => {
  it('accepts the English dictionary', () => {
    const typed: Translations = en;
    expect(typed).toBeDefined();
  });
});
