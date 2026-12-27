import React, { useEffect, useRef, useState } from 'react';
import { RefreshCw } from 'lucide-react';
import { useI18n } from '../../i18n';
import { useAgyTelemetry } from '../../hooks/useAgyTelemetry';
import {
  bucketRemainingPercent,
  findQuotaBucket,
  formatCompactTokens,
  formatShortReset,
  getMeterTone,
  MeterTone,
  selectActiveQuotaGroup,
  shortGroupLabel,
} from '../../utils/agyTelemetryFormat';

interface TerminalQuotaBarProps {
  serverId?: string | null;
  cwd?: string | null;
  enabled: boolean;
  isActive: boolean;
}

function toneFillClass(tone: MeterTone): string {
  switch (tone) {
    case 'healthy':
      return 'bg-veron-success';
    case 'warning':
      return 'bg-veron-warning';
    case 'danger':
      return 'bg-veron-danger';
    default:
      return 'bg-veron-muted';
  }
}

function toneTextClass(tone: MeterTone): string {
  switch (tone) {
    case 'danger':
      return 'text-veron-danger';
    case 'warning':
      return 'text-veron-warning';
    default:
      return 'text-veron-text';
  }
}

export const TerminalQuotaBar: React.FC<TerminalQuotaBarProps> = ({
  serverId,
  cwd,
  enabled,
  isActive,
}) => {
  const { t, language } = useI18n();
  const { context, groups, isRefreshing, refreshIfStaleOnHover, forceRefresh } =
    useAgyTelemetry(serverId, enabled, cwd);

  const [isHovered, setIsHovered] = useState(false);
  const [nowMs, setNowMs] = useState(() => Date.now());
  const closeTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  // Refresh relative reset countdown once a minute only while popover is open.
  useEffect(() => {
    if (!isHovered) return;
    setNowMs(Date.now());
    const id = setInterval(() => setNowMs(Date.now()), 60_000);
    return () => clearInterval(id);
  }, [isHovered]);

  useEffect(() => {
    return () => {
      if (closeTimerRef.current) clearTimeout(closeTimerRef.current);
    };
  }, []);

  if (!enabled || (!context && groups.length === 0)) {
    return null;
  }

  const activeGroup = selectActiveQuotaGroup(groups, context?.model);
  const bucket5h = findQuotaBucket(activeGroup, '5h');
  const pct5h = bucketRemainingPercent(bucket5h);
  const reset5h = formatShortReset(bucket5h?.reset_time, nowMs, language);

  const ctxPct = context ? context.remaining_percent : null;
  const ctxTone = getMeterTone(ctxPct);
  const quota5hTone = getMeterTone(pct5h);

  const handleMouseEnter = () => {
    if (closeTimerRef.current) {
      clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
    setIsHovered(true);
    setNowMs(Date.now());
    refreshIfStaleOnHover();
  };

  const handleMouseLeave = () => {
    closeTimerRef.current = setTimeout(() => {
      setIsHovered(false);
    }, 120);
  };

  return (
    <div
      onMouseEnter={handleMouseEnter}
      onMouseLeave={handleMouseLeave}
      onMouseDown={(e) => e.stopPropagation()}
      onClick={(e) => e.stopPropagation()}
      className={`relative h-6 px-3 flex items-center justify-between gap-3 select-none border-t font-mono text-[10px] tabular-nums transition-colors duration-150 ${
        isActive
          ? 'bg-veron-cardHeader/70 border-veron-borderSubtle text-veron-muted'
          : 'bg-veron-cardHeader/35 border-veron-borderSubtle/70 text-veron-faint'
      }`}
    >
      {/* Inline slim scales */}
      <div className="flex items-center gap-3 min-w-0">
        {context && ctxPct !== null && (
          <div className="flex items-center gap-1.5 min-w-0">
            <span className="uppercase tracking-wider text-[9px] text-veron-faint shrink-0">
              {t.terminal.quotaContextShort}
            </span>
            <div className="w-20 h-1.5 rounded-full bg-veron-control overflow-hidden shrink-0">
              <div
                className={`h-full rounded-full transition-[width] duration-300 ease-apple ${toneFillClass(ctxTone)}`}
                style={{ width: `${Math.max(2, ctxPct)}%` }}
              />
            </div>
            <span className={`font-medium shrink-0 ${toneTextClass(ctxTone)}`}>
              {ctxPct}%
            </span>
            <span className="text-veron-faint truncate hidden sm:inline">
              · {formatCompactTokens(context.remaining_tokens)}
            </span>
            {context.is_thinking && (
              <span
                className="w-1.5 h-1.5 rounded-full bg-accent animate-pulse shrink-0"
                title={t.terminal.statusBusy}
              />
            )}
          </div>
        )}

        {pct5h !== null && (
          <div className="flex items-center gap-1.5 min-w-0">
            {context && <span className="text-veron-borderStrong">|</span>}
            <span className="text-[9px] text-veron-faint shrink-0">
              {t.terminal.quota5hShort}
            </span>
            <div className="w-14 h-1.5 rounded-full bg-veron-control overflow-hidden shrink-0">
              <div
                className={`h-full rounded-full transition-[width] duration-300 ease-apple ${toneFillClass(quota5hTone)}`}
                style={{ width: `${Math.max(2, pct5h)}%` }}
              />
            </div>
            <span className={`font-medium shrink-0 ${toneTextClass(quota5hTone)}`}>
              {pct5h}%
            </span>
            {reset5h && (
              <span className="text-veron-faint shrink-0 hidden md:inline">
                · {reset5h}
              </span>
            )}
          </div>
        )}
      </div>

      {/* Subtle hint for weekly limits on hover */}
      <div className="flex items-center gap-1.5 text-[9px] text-veron-faint shrink-0">
        {groups.length > 0 && (
          <span className="opacity-70 hover:opacity-100 transition-opacity">
            {t.terminal.quotaWeeklyHint}
          </span>
        )}
      </div>

      {/* Hover Popover: full context + 5h & Weekly (7d) breakdown */}
      {isHovered && (
        <div
          role="tooltip"
          className="absolute bottom-full left-2 mb-1.5 z-40 w-68 rounded-xl bg-veron-elevated border border-veron-border shadow-pop p-3 text-[11px] font-sans text-veron-text animate-fade-in"
        >
          <div className="flex items-center justify-between gap-2 pb-2 mb-2 border-b border-veron-borderSubtle">
            <div className="min-w-0">
              <div className="text-[11px] font-semibold text-veron-text truncate">
                {t.terminal.quotaPopoverTitle}
              </div>
              {context?.model && (
                <div className="text-[10px] font-mono text-veron-faint truncate">
                  {context.model}
                </div>
              )}
            </div>
            <button
              type="button"
              onClick={() => forceRefresh()}
              title={t.terminal.quotaRefresh}
              className="p-1 rounded-md text-veron-muted hover:text-veron-text hover:bg-veron-hover transition-colors cursor-pointer shrink-0"
            >
              <RefreshCw className={`w-3 h-3 ${isRefreshing ? 'animate-spin text-accent' : ''}`} />
            </button>
          </div>

          {context && ctxPct !== null && (
            <div className="mb-2.5">
              <div className="flex items-center justify-between text-[10px] mb-1">
                <span className="text-veron-muted">{t.terminal.quotaContextLabel}</span>
                <span className="font-mono tabular-nums text-veron-text">
                  {ctxPct}% · {formatCompactTokens(context.used_tokens)} /{' '}
                  {formatCompactTokens(context.max_tokens)}
                </span>
              </div>
              <div className="w-full h-1.5 rounded-full bg-veron-control overflow-hidden">
                <div
                  className={`h-full rounded-full transition-[width] duration-300 ease-apple ${toneFillClass(ctxTone)}`}
                  style={{ width: `${Math.max(2, ctxPct)}%` }}
                />
              </div>
            </div>
          )}

          {groups.length > 0 && (
            <div className="space-y-2.5">
              {/* 5-hour limits */}
              <div>
                <div className="text-[10px] font-medium text-veron-muted mb-1">
                  {t.terminal.quota5hLabel}
                </div>
                <div className="space-y-1.5">
                  {groups.map((g) => {
                    const b = findQuotaBucket(g, '5h');
                    const pct = bucketRemainingPercent(b);
                    const tone = getMeterTone(pct);
                    const reset = formatShortReset(b?.reset_time, nowMs, language);
                    const isSelected = g.name === activeGroup?.name;
                    return (
                      <div key={`${g.name}-5h`} className="space-y-0.5">
                        <div className="flex items-center justify-between text-[10px]">
                          <span className="flex items-center gap-1 text-veron-text truncate">
                            {isSelected && (
                              <span className="w-1.5 h-1.5 rounded-full bg-accent shrink-0" />
                            )}
                            <span className="truncate">{shortGroupLabel(g.name)}</span>
                          </span>
                          <span className="font-mono tabular-nums text-veron-muted shrink-0">
                            <span className={toneTextClass(tone)}>
                              {pct !== null ? `${pct}%` : '—'}
                            </span>
                            {reset ? ` · ${reset}` : ''}
                          </span>
                        </div>
                        <div className="w-full h-1 rounded-full bg-veron-control overflow-hidden">
                          <div
                            className={`h-full rounded-full ${toneFillClass(tone)}`}
                            style={{ width: `${pct !== null ? Math.max(2, pct) : 0}%` }}
                          />
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>

              {/* Weekly (7d) limits */}
              <div className="pt-2 border-t border-veron-borderSubtle">
                <div className="text-[10px] font-medium text-veron-muted mb-1">
                  {t.terminal.quotaWeeklyLabel}
                </div>
                <div className="space-y-1.5">
                  {groups.map((g) => {
                    const b = findQuotaBucket(g, 'weekly');
                    const pct = bucketRemainingPercent(b);
                    const tone = getMeterTone(pct);
                    const reset = formatShortReset(b?.reset_time, nowMs, language);
                    const isSelected = g.name === activeGroup?.name;
                    return (
                      <div key={`${g.name}-weekly`} className="space-y-0.5">
                        <div className="flex items-center justify-between text-[10px]">
                          <span className="flex items-center gap-1 text-veron-text truncate">
                            {isSelected && (
                              <span className="w-1.5 h-1.5 rounded-full bg-accent shrink-0" />
                            )}
                            <span className="truncate">{shortGroupLabel(g.name)}</span>
                          </span>
                          <span className="font-mono tabular-nums text-veron-muted shrink-0">
                            <span className={toneTextClass(tone)}>
                              {pct !== null ? `${pct}%` : '—'}
                            </span>
                            {reset ? ` · ${reset}` : ''}
                          </span>
                        </div>
                        <div className="w-full h-1 rounded-full bg-veron-control overflow-hidden">
                          <div
                            className={`h-full rounded-full ${toneFillClass(tone)}`}
                            style={{ width: `${pct !== null ? Math.max(2, pct) : 0}%` }}
                          />
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
};
