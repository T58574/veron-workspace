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
  title?: string | null;
  conversationId?: string | null;
  enabled: boolean;
  isActive: boolean;
  onSelectConversation?: (conversationId: string | null) => void;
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

function shortWorkspaceName(path: string): string {
  const clean = path.replace(/\\/g, '/').replace(/\/+$/, '');
  if (!clean) return '';
  const parts = clean.split('/');
  return parts[parts.length - 1] || clean;
}

export const TerminalQuotaBar: React.FC<TerminalQuotaBarProps> = ({
  serverId,
  cwd,
  title,
  conversationId,
  enabled,
  isActive,
  onSelectConversation,
}) => {
  const { t, language } = useI18n();
  const { context, conversations, groups, isRefreshing, refreshIfStaleOnHover, forceRefresh } =
    useAgyTelemetry(serverId, enabled, cwd, {
      conversationId,
      title,
    });

  const [isHovered, setIsHovered] = useState(false);
  const [nowMs, setNowMs] = useState(() => Date.now());
  const closeTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    if (!isHovered) return;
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
  const bucket7d = findQuotaBucket(activeGroup, 'weekly');
  const pct5h = bucketRemainingPercent(bucket5h);
  const pct7d = bucketRemainingPercent(bucket7d);

  const ctxPct = context ? context.remaining_percent : null;
  const ctxTone = getMeterTone(ctxPct);
  const quota5hTone = getMeterTone(pct5h);
  const quota7dTone = getMeterTone(pct7d);

  const handleMouseEnter = () => {
    if (closeTimerRef.current) {
      clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
    setNowMs(Date.now());
    setIsHovered(true);
    refreshIfStaleOnHover();
  };

  const handleMouseLeave = () => {
    closeTimerRef.current = setTimeout(() => {
      setIsHovered(false);
    }, 140);
  };

  const rightLabel = context?.model || (activeGroup ? shortGroupLabel(activeGroup.name) : null);

  return (
    <div
      onMouseEnter={handleMouseEnter}
      onMouseLeave={handleMouseLeave}
      onMouseDown={(e) => e.stopPropagation()}
      onPointerDown={(e) => e.stopPropagation()}
      onClick={(e) => e.stopPropagation()}
      className={`relative h-6 px-3 flex items-center justify-between gap-2.5 select-none border-t font-mono text-[10px] tabular-nums transition-colors duration-150 shrink-0 ${
        isActive
          ? 'bg-veron-cardHeader/70 border-veron-borderSubtle text-veron-muted'
          : 'bg-veron-cardHeader/35 border-veron-borderSubtle/70 text-veron-faint'
      }`}
    >
      {/* Inline 3-bar strip: CTX | 5h | 7d */}
      <div className="flex items-center gap-2.5 min-w-0 overflow-hidden">
        {context && ctxPct !== null && (
          <div className="flex items-center gap-1.5 shrink-0">
            <span className="uppercase tracking-wider text-[9px] text-veron-faint">
              {t.terminal.quotaContextShort}
            </span>
            <div className="w-12 h-1.5 rounded-full bg-veron-bg overflow-hidden shrink-0">
              <div
                className={`h-full rounded-full transition-[width] duration-300 ease-apple ${toneFillClass(ctxTone)}`}
                style={{ width: `${Math.max(2, ctxPct)}%` }}
              />
            </div>
            <span className={`font-medium ${toneTextClass(ctxTone)}`}>{ctxPct}%</span>
            {context.is_thinking && (
              <span
                className="w-1.5 h-1.5 rounded-full bg-accent animate-pulse shrink-0"
                title={t.terminal.statusBusy}
              />
            )}
          </div>
        )}

        {pct5h !== null && (
          <div className="flex items-center gap-1.5 shrink-0">
            {context && <span className="text-veron-borderStrong">|</span>}
            <span className="text-[9px] text-veron-faint">{t.terminal.quota5hShort}</span>
            <div className="w-10 h-1.5 rounded-full bg-veron-bg overflow-hidden shrink-0">
              <div
                className={`h-full rounded-full transition-[width] duration-300 ease-apple ${toneFillClass(quota5hTone)}`}
                style={{ width: `${Math.max(2, pct5h)}%` }}
              />
            </div>
            <span className={`font-medium ${toneTextClass(quota5hTone)}`}>{pct5h}%</span>
          </div>
        )}

        {pct7d !== null && (
          <div className="flex items-center gap-1.5 shrink-0">
            {(context || pct5h !== null) && <span className="text-veron-borderStrong">|</span>}
            <span className="text-[9px] text-veron-faint">{t.terminal.quota7dShort}</span>
            <div className="w-10 h-1.5 rounded-full bg-veron-bg overflow-hidden shrink-0">
              <div
                className={`h-full rounded-full transition-[width] duration-300 ease-apple ${toneFillClass(quota7dTone)}`}
                style={{ width: `${Math.max(2, pct7d)}%` }}
              />
            </div>
            <span className={`font-medium ${toneTextClass(quota7dTone)}`}>{pct7d}%</span>
          </div>
        )}
      </div>

      {rightLabel && (
        <span className="hidden md:inline truncate text-[9px] text-veron-faint max-w-[140px] shrink-0">
          {rightLabel}
        </span>
      )}

      {/* Hover Popover opening upward inside the pane */}
      {isHovered && (
        <div
          role="tooltip"
          className="absolute bottom-full left-2 mb-1.5 z-40 w-72 max-w-[calc(100%-1rem)] rounded-xl bg-veron-elevated border border-veron-border shadow-pop p-3 text-[11px] font-sans text-veron-text animate-fade-in"
        >
          <div className="flex items-center justify-between gap-2 pb-2 mb-2 border-b border-veron-borderSubtle">
            <div className="min-w-0">
              <div className="text-[11px] font-semibold text-veron-text truncate">
                {t.terminal.quotaPopoverTitle}
              </div>
              <div className="flex items-center gap-1.5 text-[10px] font-mono text-veron-faint truncate">
                {context?.model && <span className="truncate">{context.model}</span>}
                {context?.title && (
                  <>
                    {context.model && <span>·</span>}
                    <span className="truncate text-veron-muted">{context.title}</span>
                  </>
                )}
              </div>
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
              <div className="w-full h-1.5 rounded-full bg-veron-control overflow-hidden mb-1">
                <div
                  className={`h-full rounded-full transition-[width] duration-300 ease-apple ${toneFillClass(ctxTone)}`}
                  style={{ width: `${Math.max(2, ctxPct)}%` }}
                />
              </div>
              <div className="flex items-center justify-between text-[9px] font-mono text-veron-faint">
                <span>in {formatCompactTokens(context.input_tokens)}</span>
                <span>cache {formatCompactTokens(context.cache_read_tokens)}</span>
                <span>out {formatCompactTokens(context.output_tokens)}</span>
              </div>
            </div>
          )}

          {conversations.length > 1 && onSelectConversation && (
            <div className="mb-2.5 pt-2 border-t border-veron-borderSubtle">
              <div className="flex items-center justify-between text-[10px] font-medium text-veron-muted mb-1">
                <span>{t.terminal.quotaSessionsLabel}</span>
                {conversationId && (
                  <button
                    type="button"
                    onClick={() => onSelectConversation(null)}
                    className="text-[9px] text-accent hover:underline cursor-pointer"
                  >
                    {t.terminal.quotaAutoBind}
                  </button>
                )}
              </div>
              <div className="space-y-1 max-h-32 overflow-y-auto custom-scrollbar">
                {conversations.map((conv) => {
                  const isCurrent = conv.conversation_id === context?.conversation_id;
                  const convTone = getMeterTone(conv.remaining_percent);
                  const wsLabel = shortWorkspaceName(conv.workspace);
                  const displayTitle = conv.title || wsLabel || conv.conversation_id.slice(0, 8);
                  return (
                    <button
                      key={conv.conversation_id}
                      type="button"
                      onClick={() => onSelectConversation(conv.conversation_id)}
                      className={`w-full px-2 py-1 rounded-lg flex items-center justify-between gap-2 text-left text-[10px] transition-colors cursor-pointer ${
                        isCurrent
                          ? 'bg-accent/15 border border-accent/35 text-veron-text'
                          : 'hover:bg-veron-control text-veron-muted hover:text-veron-text border border-transparent'
                      }`}
                    >
                      <span className="flex items-center gap-1.5 min-w-0">
                        <span
                          className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                            conv.is_thinking || conv.is_active ? 'bg-accent' : 'bg-veron-faint'
                          }`}
                        />
                        <span className="truncate">{displayTitle}</span>
                      </span>
                      <span className={`font-mono tabular-nums shrink-0 ${toneTextClass(convTone)}`}>
                        {conv.remaining_percent}%
                      </span>
                    </button>
                  );
                })}
              </div>
            </div>
          )}

          {groups.length > 0 && (
            <div className="space-y-2.5 pt-2 border-t border-veron-borderSubtle">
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
