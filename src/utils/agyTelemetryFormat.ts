import type { AgyUsageBucket, AgyUsageGroup } from '../services/api';
import type { Language } from '../i18n/types';

export type MeterTone = 'healthy' | 'warning' | 'danger' | 'neutral';

export function formatCompactTokens(tokens: number): string {
  if (!Number.isFinite(tokens) || tokens <= 0) return '0';
  if (tokens >= 1_000_000) {
    return `${(tokens / 1_000_000).toFixed(1)}M`;
  }
  if (tokens >= 100_000) {
    const roundedK = Math.round(tokens / 1_000);
    if (roundedK >= 1_000) return '1.0M';
    return `${roundedK}k`;
  }
  if (tokens >= 1_000) {
    return `${(tokens / 1_000).toFixed(1)}k`;
  }
  return `${Math.round(tokens)}`;
}

export function getMeterTone(remainingPercent: number | null): MeterTone {
  if (remainingPercent === null || !Number.isFinite(remainingPercent)) return 'neutral';
  if (remainingPercent <= 15) return 'danger';
  if (remainingPercent <= 40) return 'warning';
  return 'healthy';
}

export function isThirdPartyModel(model?: string | null): boolean {
  const m = (model || '').toLowerCase();
  return (
    m.includes('claude') ||
    m.includes('sonnet') ||
    m.includes('opus') ||
    m.includes('haiku') ||
    m.includes('gpt') ||
    m.includes('o1') ||
    m.includes('o3')
  );
}

export function selectActiveQuotaGroup(
  groups: AgyUsageGroup[],
  model?: string | null
): AgyUsageGroup | undefined {
  if (groups.length === 0) return undefined;
  const wantThirdParty = isThirdPartyModel(model);
  return (
    groups.find((g) => {
      const lower = g.name.toLowerCase();
      return wantThirdParty
        ? lower.includes('claude') || lower.includes('gpt')
        : lower.includes('gemini');
    }) || groups[0]
  );
}

export function findQuotaBucket(
  group: AgyUsageGroup | undefined,
  windowKey: '5h' | 'weekly'
): AgyUsageBucket | undefined {
  if (!group) return undefined;
  return group.buckets.find(
    (b) => b.window === windowKey || b.id.endsWith(windowKey === '5h' ? '-5h' : '-weekly')
  );
}

export function bucketRemainingPercent(bucket: AgyUsageBucket | undefined): number | null {
  if (!bucket || typeof bucket.remaining_fraction !== 'number') return null;
  return Math.min(100, Math.max(0, Math.round(bucket.remaining_fraction * 100)));
}

export function formatShortReset(
  resetIso: string | null | undefined,
  nowMs: number,
  lang: Language
): string {
  if (!resetIso) return '';
  const targetMs = Date.parse(resetIso);
  if (Number.isNaN(targetMs)) return '';
  const diffMin = Math.max(0, Math.round((targetMs - nowMs) / 60_000));
  const dUnit = lang === 'ru' ? 'д' : 'd';
  const hUnit = lang === 'ru' ? 'ч' : 'h';
  const mUnit = lang === 'ru' ? 'м' : 'm';
  if (diffMin === 0) return `0${mUnit}`;
  const days = Math.floor(diffMin / 1440);
  const hours = Math.floor((diffMin % 1440) / 60);
  const mins = diffMin % 60;
  if (days > 0) return hours > 0 ? `${days}${dUnit}${hours}${hUnit}` : `${days}${dUnit}`;
  if (hours > 0) return mins > 0 ? `${hours}${hUnit}${mins}${mUnit}` : `${hours}${hUnit}`;
  return `${mins}${mUnit}`;
}

export function shortGroupLabel(groupName: string): string {
  const lower = groupName.toLowerCase();
  if (lower.includes('claude') || lower.includes('gpt')) return 'Claude / GPT';
  if (lower.includes('gemini')) return 'Gemini';
  return groupName;
}
