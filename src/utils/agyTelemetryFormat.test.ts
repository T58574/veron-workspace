import { describe, expect, it } from 'vitest';
import {
  bucketRemainingPercent,
  findQuotaBucket,
  formatCompactTokens,
  formatShortReset,
  getMeterTone,
  selectActiveQuotaGroup,
} from './agyTelemetryFormat';
import type { AgyUsageGroup } from '../services/api';

const GROUPS: AgyUsageGroup[] = [
  {
    name: 'Gemini Models',
    buckets: [
      { id: 'gem-5h', name: '5h', window: '5h', remaining_fraction: 0.84, reset_time: null },
      { id: 'gem-weekly', name: 'Weekly', window: 'weekly', remaining_fraction: 0.62, reset_time: null },
    ],
  },
  {
    name: 'Claude / GPT Models',
    buckets: [
      { id: 'cg-5h', name: '5h', window: '5h', remaining_fraction: 0.25, reset_time: null },
      { id: 'cg-weekly', name: 'Weekly', window: 'weekly', remaining_fraction: 0.1, reset_time: null },
    ],
  },
];

describe('agyTelemetryFormat', () => {
  it('formats token counts compactly', () => {
    expect(formatCompactTokens(0)).toBe('0');
    expect(formatCompactTokens(850)).toBe('850');
    expect(formatCompactTokens(12_500)).toBe('12.5k');
    expect(formatCompactTokens(842_000)).toBe('842k');
    expect(formatCompactTokens(1_000_000)).toBe('1.0M');
  });

  it('maps remaining percent to semantic meter tones', () => {
    expect(getMeterTone(null)).toBe('neutral');
    expect(getMeterTone(80)).toBe('healthy');
    expect(getMeterTone(35)).toBe('warning');
    expect(getMeterTone(12)).toBe('danger');
  });

  it('selects matching quota group by active model', () => {
    const gem = selectActiveQuotaGroup(GROUPS, 'gemini-2.5-pro');
    expect(gem?.name).toBe('Gemini Models');
    expect(bucketRemainingPercent(findQuotaBucket(gem, '5h'))).toBe(84);

    const claude = selectActiveQuotaGroup(GROUPS, 'claude-sonnet-4');
    expect(claude?.name).toBe('Claude / GPT Models');
    expect(bucketRemainingPercent(findQuotaBucket(claude, 'weekly'))).toBe(10);
  });

  it('formats short reset countdowns in EN and RU', () => {
    const base = Date.parse('2026-12-27T10:00:00Z');
    const in2h30 = new Date(base + 150 * 60_000).toISOString();
    const in2d4h = new Date(base + (2 * 1440 + 240) * 60_000).toISOString();
    expect(formatShortReset(in2h30, base, 'en')).toBe('2h30m');
    expect(formatShortReset(in2h30, base, 'ru')).toBe('2ч30м');
    expect(formatShortReset(in2d4h, base, 'en')).toBe('2d4h');
    expect(formatShortReset(in2d4h, base, 'ru')).toBe('2д4ч');
  });
});
