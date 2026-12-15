import React, { useEffect, useState, useCallback } from 'react';
import {
  FolderOpen,
  Trash2,
  Clock,
  RefreshCw,
  Image as ImageIcon,
  BarChart3,
  Sparkles,
  ShieldCheck,
  HardDrive,
} from 'lucide-react';
import { SettingCard } from '../ui/SettingCard';
import { SettingToggle } from '../ui/SettingToggle';
import { CapturesInfo, CaptureStatsResponse, VeronSettings } from '../../../types';
import { fetchCaptureStats, pruneCapturesTtl } from '../../../services/api';
import { useI18n } from '../../../i18n';

interface CapturesSectionProps {
  capturesInfo: CapturesInfo | null;
  appSettings?: VeronSettings;
  onUpdateSettings?: (patch: Partial<VeronSettings>) => Promise<void>;
  onClearCaptures: () => void;
  onCleanupCaptures?: (olderThanDays?: number, maxTotalMb?: number) => Promise<void>;
  onOpenCapturesFolder: () => void;
  onOpenGallery?: () => void;
  onClearVpsCaptures?: () => Promise<void>;
  onToast?: (msg: string) => void;
}

const TTL_OPTIONS = [
  { hours: 1, labelEn: '1h', labelRu: '1 ч' },
  { hours: 6, labelEn: '6h', labelRu: '6 ч' },
  { hours: 24, labelEn: '24h', labelRu: '24 ч' },
  { hours: 72, labelEn: '3d', labelRu: '3 дн' },
  { hours: 168, labelEn: '7d', labelRu: '7 дн' },
  { hours: 0, labelEn: 'Off', labelRu: 'Выкл' },
];

function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export const CapturesSection: React.FC<CapturesSectionProps> = ({
  capturesInfo,
  appSettings,
  onUpdateSettings,
  onClearCaptures,
  onOpenCapturesFolder,
  onOpenGallery,
  onClearVpsCaptures,
  onToast,
}) => {
  const { t, language, interpolate } = useI18n();
  const [stats, setStats] = useState<CaptureStatsResponse | null>(null);
  const [isPruningTtl, setIsPruningTtl] = useState(false);
  const [isConfirmingClear, setIsConfirmingClear] = useState(false);
  const [isClearingVps, setIsClearingVps] = useState(false);
  const [isConfirmingVpsClear, setIsConfirmingVpsClear] = useState(false);

  const loadStats = useCallback(async () => {
    try {
      const data = await fetchCaptureStats();
      setStats(data);
    } catch {
      // keep previous stats if server is momentarily unavailable
    }
  }, []);

  useEffect(() => {
    let active = true;
    fetchCaptureStats()
      .then((data) => {
        if (active) setStats(data);
      })
      .catch(() => {
        // keep previous stats if server is momentarily unavailable
      });
    return () => {
      active = false;
    };
  }, [capturesInfo?.count]);

  const currentTtl = appSettings?.capture_ttl_hours ?? stats?.capture_ttl_hours ?? 24;
  const autoCleanRemote =
    appSettings?.capture_auto_clean_remote ?? stats?.capture_auto_clean_remote ?? true;

  const totalSent = stats?.total_sent ?? 0;
  const totalRemoteSent = stats?.total_remote_sent ?? 0;
  const totalOrig = stats?.total_original_bytes ?? 0;
  const totalOpt = stats?.total_optimized_bytes ?? 0;
  const totalSaved = stats?.total_saved_bytes ?? 0;
  const savedPct = totalOrig > 0 ? Math.round((totalSaved / totalOrig) * 100) : 0;
  const optPct = totalOrig > 0 ? Math.max(4, Math.min(100, Math.round((totalOpt / totalOrig) * 100))) : 0;

  const totalCleanedCount =
    (stats?.local_cleaned_count ?? 0) + (stats?.remote_cleaned_count ?? 0);
  const totalCleanedBytes =
    (stats?.local_cleaned_bytes ?? 0) + (stats?.remote_cleaned_bytes ?? 0);

  const daily7 = (stats?.daily ?? []).slice(-7);
  const maxDailySent = Math.max(1, ...daily7.map((d) => d.sent));

  const handleSelectTtl = async (hours: number) => {
    if (!onUpdateSettings) return;
    await onUpdateSettings({ capture_ttl_hours: hours });
    await loadStats();
  };

  const handleToggleRemoteClean = async (enabled: boolean) => {
    if (!onUpdateSettings) return;
    await onUpdateSettings({ capture_auto_clean_remote: enabled });
    await loadStats();
  };

  const handleRunTtlNow = async () => {
    setIsPruningTtl(true);
    try {
      const res = await pruneCapturesTtl();
      await loadStats();
      const totalDel = res.local_deleted + res.remote_deleted;
      const totalFreed = res.local_freed_bytes + res.remote_freed_bytes;
      if (totalDel > 0) {
        onToast?.(
          language === 'ru'
            ? `Очищено по TTL: ${res.local_deleted} локально, ${res.remote_deleted} на VPS (${formatBytes(totalFreed)})`
            : `TTL cleanup removed ${res.local_deleted} local & ${res.remote_deleted} VPS captures (${formatBytes(totalFreed)})`
        );
      } else {
        onToast?.(
          language === 'ru'
            ? 'Просроченных скриншотов не найдено'
            : 'No expired captures found'
        );
      }
    } catch {
      onToast?.(language === 'ru' ? 'Ошибка очистки по TTL' : 'TTL cleanup failed');
    } finally {
      setIsPruningTtl(false);
    }
  };

  const handleClearVps = async () => {
    if (!onClearVpsCaptures) return;
    if (!isConfirmingVpsClear) {
      setIsConfirmingVpsClear(true);
      setTimeout(() => setIsConfirmingVpsClear(false), 4000);
      return;
    }
    setIsClearingVps(true);
    setIsConfirmingVpsClear(false);
    try {
      await onClearVpsCaptures();
      await loadStats();
    } finally {
      setIsClearingVps(false);
    }
  };

  const handleClearAll = () => {
    if (!isConfirmingClear) {
      setIsConfirmingClear(true);
      return;
    }
    onClearCaptures();
    setIsConfirmingClear(false);
    setTimeout(loadStats, 300);
  };

  return (
    <div className="flex flex-col gap-4 animate-fade-in">
      {/* 1. Hero Infographic KPI Row */}
      <div className="grid grid-cols-2 sm:grid-cols-4 gap-3">
        <div className="p-4 rounded-2xl bg-veron-card border border-veron-border shadow-sm">
          <div className="flex items-center justify-between text-[11px] text-veron-muted font-medium">
            <span>{t.settings.captures.sentTotal}</span>
            <ImageIcon className="w-3.5 h-3.5 text-accent" />
          </div>
          <div className="text-2xl font-bold font-mono text-veron-text mt-1.5">
            {totalSent}
          </div>
          <div className="text-[11px] text-veron-muted mt-1 truncate">
            {interpolate(t.settings.captures.sentOnVps, { count: totalRemoteSent })}
          </div>
        </div>

        <div className="p-4 rounded-2xl bg-veron-card border border-veron-border shadow-sm">
          <div className="flex items-center justify-between text-[11px] text-veron-muted font-medium">
            <span>{t.settings.captures.weightSaved}</span>
            <Sparkles className="w-3.5 h-3.5 text-accent" />
          </div>
          <div className="flex items-baseline gap-1.5 mt-1.5">
            <span className="text-2xl font-bold font-mono text-veron-text">
              {formatBytes(totalSaved)}
            </span>
          </div>
          <div className="text-[11px] text-accent font-semibold mt-1">
            {savedPct > 0 ? `-${savedPct}% WebP` : 'WebP Ready'}
          </div>
        </div>

        <div className="p-4 rounded-2xl bg-veron-card border border-veron-border shadow-sm">
          <div className="flex items-center justify-between text-[11px] text-veron-muted font-medium">
            <span>{t.settings.captures.autoCleaned}</span>
            <ShieldCheck className="w-3.5 h-3.5 text-accent" />
          </div>
          <div className="text-2xl font-bold font-mono text-veron-text mt-1.5">
            {totalCleanedCount}
          </div>
          <div className="text-[11px] text-veron-muted mt-1 truncate">
            {formatBytes(totalCleanedBytes)} • {t.settings.captures.autoCleanedSub}
          </div>
        </div>

        <div className="p-4 rounded-2xl bg-veron-card border border-veron-border shadow-sm flex flex-col justify-between">
          <div>
            <div className="flex items-center justify-between text-[11px] text-veron-muted font-medium">
              <span>{t.settings.captures.totalSize}</span>
              <HardDrive className="w-3.5 h-3.5 text-veron-muted" />
            </div>
            <div className="text-xl font-bold font-mono text-veron-text mt-1.5">
              {capturesInfo ? capturesInfo.size_formatted : formatBytes(stats?.current_size_bytes ?? 0)}
            </div>
          </div>
          <div className="text-[11px] text-veron-muted mt-1">
            {capturesInfo ? capturesInfo.count : stats?.current_count ?? 0}{' '}
            {t.settings.captures.totalFiles.toLowerCase()}
          </div>
        </div>
      </div>

      {/* 2. Compression Ratio & 7-Day Activity Infographic */}
      <SettingCard
        icon={<BarChart3 className="w-4 h-4" />}
        title={t.settings.captures.compressionSavingsTitle}
        description={t.settings.captures.compressionSavingsDesc}
      >
        <div className="flex flex-col gap-4 pt-1">
          {/* Compression Bar */}
          <div className="space-y-1.5">
            <div className="flex items-center justify-between text-[11px]">
              <span className="text-veron-muted">
                {t.settings.captures.optimizedWeight}:{' '}
                <strong className="font-mono text-veron-text">{formatBytes(totalOpt)}</strong>
              </span>
              <span className="text-veron-muted">
                {t.settings.captures.originalWeight}:{' '}
                <strong className="font-mono text-veron-text">{formatBytes(totalOrig)}</strong>
              </span>
            </div>
            <div className="h-3 w-full rounded-full bg-veron-elevated border border-veron-border overflow-hidden flex">
              <div
                className="h-full bg-accent transition-all duration-300"
                style={{ width: `${totalOrig > 0 ? optPct : 0}%` }}
                title={`${t.settings.captures.optimizedWeight}: ${formatBytes(totalOpt)}`}
              />
              {savedPct > 0 && (
                <div
                  className="h-full bg-emerald-500/35 transition-all duration-300"
                  style={{ width: `${Math.max(0, 100 - optPct)}%` }}
                  title={`${t.settings.captures.weightSaved}: ${formatBytes(totalSaved)}`}
                />
              )}
            </div>
          </div>

          {/* 7-Day Activity Chart */}
          <div className="pt-2 border-t border-veron-borderSubtle">
            <div className="flex items-center justify-between mb-2">
              <span className="text-xs font-semibold text-veron-text">
                {t.settings.captures.activity7Days}
              </span>
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={onOpenCapturesFolder}
                  className="flex items-center gap-1 px-2.5 py-1 rounded-lg bg-veron-elevated hover:bg-veron-control border border-veron-border text-veron-text text-[11px] font-medium transition-colors"
                  title={t.settings.captures.openFolderTitle}
                >
                  <FolderOpen className="w-3 h-3 text-accent" />
                  <span>{t.settings.captures.openFolderBtn}</span>
                </button>
                {onOpenGallery && (
                  <button
                    type="button"
                    onClick={onOpenGallery}
                    className="flex items-center gap-1 px-2.5 py-1 rounded-lg bg-accent hover:bg-accent-hover text-accent-fg text-[11px] font-semibold transition-colors"
                    title={t.settings.captures.openGalleryTitle}
                  >
                    <ImageIcon className="w-3 h-3" />
                    <span>{t.settings.captures.openGalleryBtn}</span>
                  </button>
                )}
              </div>
            </div>

            {daily7.length === 0 ? (
              <div className="py-5 text-center text-xs text-veron-muted rounded-xl bg-veron-elevated/60 border border-veron-borderSubtle">
                {t.settings.captures.activityEmpty}
              </div>
            ) : (
              <div className="grid grid-cols-7 gap-2 items-end h-24 px-2 pt-3 pb-1 rounded-xl bg-veron-elevated/60 border border-veron-borderSubtle">
                {daily7.map((day) => {
                  const pct = Math.max(12, Math.round((day.sent / maxDailySent) * 100));
                  return (
                    <div
                      key={day.date}
                      className="flex flex-col items-center justify-end h-full gap-1"
                      title={`${day.date}: ${day.sent} captures (${formatBytes(day.saved_bytes)} saved)`}
                    >
                      <span className="text-[10px] font-mono text-veron-muted">{day.sent}</span>
                      <div className="w-full flex-1 flex items-end justify-center">
                        <div
                          className="w-6 max-w-full rounded-t-md bg-accent/80 hover:bg-accent transition-all"
                          style={{ height: `${pct}%` }}
                        />
                      </div>
                      <span className="text-[10px] font-mono text-veron-faint">
                        {day.date.slice(5)}
                      </span>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      </SettingCard>

      {/* 3. Auto-Cleanup TTL Policy (Local & Remote VPS) */}
      <SettingCard
        icon={<Clock className="w-4 h-4" />}
        title={t.settings.captures.ttlTitle}
        description={t.settings.captures.ttlDesc}
      >
        <div className="flex flex-col gap-4 pt-1">
          {/* TTL Pill Selector */}
          <div className="flex flex-wrap items-center gap-1.5">
            {TTL_OPTIONS.map((opt) => {
              const active = currentTtl === opt.hours;
              return (
                <button
                  key={opt.hours}
                  type="button"
                  onClick={() => handleSelectTtl(opt.hours)}
                  className={`px-3 py-1.5 rounded-lg text-xs font-semibold transition-all press-scale border ${
                    active
                      ? 'bg-accent text-accent-fg border-accent shadow-sm'
                      : 'bg-veron-elevated text-veron-muted border-veron-border hover:text-veron-text hover:border-veron-borderHover'
                  }`}
                >
                  {language === 'ru' ? opt.labelRu : opt.labelEn}
                </button>
              );
            })}
          </div>

          {/* Remote SSH Auto-Cleanup Toggle */}
          <div className="flex items-center justify-between gap-3 pt-2 border-t border-veron-borderSubtle">
            <div className="min-w-0">
              <div className="text-xs font-semibold text-veron-text">
                {t.settings.captures.ttlRemoteToggle}
              </div>
              <div className="text-[11px] text-veron-muted leading-relaxed">
                {t.settings.captures.ttlRemoteDesc}
              </div>
            </div>
            <SettingToggle
              checked={autoCleanRemote}
              onChange={handleToggleRemoteClean}
              label={t.settings.captures.ttlRemoteToggle}
            />
          </div>

          {/* Action Buttons */}
          <div className="flex flex-wrap items-center gap-2 pt-2 border-t border-veron-borderSubtle">
            <button
              type="button"
              disabled={isPruningTtl || currentTtl === 0}
              onClick={handleRunTtlNow}
              className="flex items-center gap-1.5 px-3 py-2 rounded-lg bg-veron-elevated border border-veron-border hover:border-veron-borderHover text-veron-text text-xs font-medium transition-all disabled:opacity-50 press-scale"
            >
              <RefreshCw
                className={`w-3.5 h-3.5 text-accent ${isPruningTtl ? 'animate-spin' : ''}`}
              />
              <span>
                {isPruningTtl ? t.settings.captures.runningTtl : t.settings.captures.runTtlNow}
              </span>
            </button>

            {onClearVpsCaptures && (
              <button
                type="button"
                disabled={isClearingVps}
                onClick={handleClearVps}
                className={`flex items-center gap-1.5 px-3 py-2 rounded-lg text-xs font-semibold transition-all press-scale ml-auto ${
                  isConfirmingVpsClear
                    ? 'bg-amber-500 text-veron-text animate-pulse'
                    : 'bg-amber-500/10 border border-amber-500/20 text-veron-warning hover:bg-amber-500/20'
                } disabled:opacity-50`}
              >
                {isClearingVps ? (
                  <RefreshCw className="w-3.5 h-3.5 animate-spin" />
                ) : (
                  <Trash2 className="w-3.5 h-3.5" />
                )}
                <span>
                  {isConfirmingVpsClear
                    ? t.settings.captures.clearVpsConfirm
                    : t.settings.captures.clearVps}
                </span>
              </button>
            )}

            <button
              type="button"
              onClick={handleClearAll}
              className={`flex items-center gap-1.5 px-3 py-2 rounded-lg text-xs font-semibold transition-all press-scale ${
                onClearVpsCaptures ? '' : 'ml-auto'
              } ${
                isConfirmingClear
                  ? 'bg-red-500 text-veron-text animate-pulse'
                  : 'bg-veron-dangerSoft border border-veron-danger/25 text-veron-danger hover:bg-veron-danger/20'
              }`}
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>
                {isConfirmingClear ? t.common.confirm : t.settings.captures.clearAll}
              </span>
            </button>
          </div>
        </div>
      </SettingCard>
    </div>
  );
};
