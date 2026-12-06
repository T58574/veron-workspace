import React, { useState } from 'react';
import { FolderOpen, Trash2, Clock, HardDrive, RefreshCw, Image as ImageIcon } from 'lucide-react';
import { SettingCard } from '../ui/SettingCard';
import { CapturesInfo } from '../../../types';
import { useI18n } from '../../../i18n';

interface CapturesSectionProps {
  capturesInfo: CapturesInfo | null;
  onClearCaptures: () => void;
  onCleanupCaptures?: (olderThanDays?: number, maxTotalMb?: number) => Promise<void>;
  onOpenCapturesFolder: () => void;
  onOpenGallery?: () => void;
  onClearVpsCaptures?: () => Promise<void>;
}

export const CapturesSection: React.FC<CapturesSectionProps> = ({
  capturesInfo,
  onClearCaptures,
  onCleanupCaptures,
  onOpenCapturesFolder,
  onOpenGallery,
  onClearVpsCaptures,
}) => {
  const { t } = useI18n();
  const [isCleaning, setIsCleaning] = useState<number | null>(null);
  const [isConfirmingClear, setIsConfirmingClear] = useState(false);
  const [isClearingVps, setIsClearingVps] = useState(false);
  const [isConfirmingVpsClear, setIsConfirmingVpsClear] = useState(false);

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
    } finally {
      setIsClearingVps(false);
    }
  };

  const handleCleanup = async (days: number) => {
    if (!onCleanupCaptures) return;
    setIsCleaning(days);
    try {
      await onCleanupCaptures(days);
    } finally {
      setIsCleaning(null);
    }
  };

  const handleClearAll = () => {
    if (!isConfirmingClear) {
      setIsConfirmingClear(true);
      return;
    }
    onClearCaptures();
    setIsConfirmingClear(false);
  };

  return (
    <div className="flex flex-col gap-4 animate-fade-in">
      {/* Storage Metrics */}
      <SettingCard
        icon={<HardDrive className="w-4 h-4" />}
        title={t.settings.captures.statsTitle}
        description={t.settings.captures.statsDesc}
      >
        <div className="grid grid-cols-2 sm:grid-cols-3 gap-3 pt-1">
          <div className="p-3.5 rounded-lg bg-veron-elevated border border-veron-border">
            <div className="text-[11px] text-veron-muted font-medium">
              {t.settings.captures.totalFiles}
            </div>
            <div className="text-xl font-bold font-mono text-veron-text mt-1">
              {capturesInfo ? capturesInfo.count : '—'}
            </div>
          </div>

          <div className="p-3.5 rounded-lg bg-veron-elevated border border-veron-border">
            <div className="text-[11px] text-veron-muted font-medium">
              {t.settings.captures.totalSize}
            </div>
            <div className="text-xl font-bold font-mono text-veron-text mt-1">
              {capturesInfo ? capturesInfo.size_formatted : '—'}
            </div>
          </div>

          <div className="col-span-2 sm:col-span-1 p-3.5 rounded-lg bg-veron-elevated border border-veron-border flex flex-col justify-between">
            <div className="text-[11px] text-veron-muted font-medium">
              {t.settings.captures.viewLabel}
            </div>
            <div className="flex items-center gap-1.5 mt-2">
              <button
                type="button"
                onClick={onOpenCapturesFolder}
                className="flex-1 flex items-center justify-center gap-1 px-2 py-1.5 rounded-md bg-accent/10 hover:bg-accent/20 border border-accent/30 text-accent text-xs font-semibold transition-all press-scale"
                title={t.settings.captures.openFolderTitle}
              >
                <FolderOpen className="w-3.5 h-3.5" />
                <span>{t.settings.captures.openFolderBtn}</span>
              </button>
              {onOpenGallery && (
                <button
                  type="button"
                  onClick={onOpenGallery}
                  className="flex-1 flex items-center justify-center gap-1 px-2 py-1.5 rounded-md bg-accent hover:bg-accent/90 text-accent-fg text-xs font-semibold transition-all press-scale"
                  title={t.settings.captures.openGalleryTitle}
                >
                  <ImageIcon className="w-3.5 h-3.5" />
                  <span>{t.settings.captures.openGalleryBtn}</span>
                </button>
              )}
            </div>
          </div>
        </div>
      </SettingCard>

      {/* Retention & Pruning */}
      <SettingCard
        icon={<Clock className="w-4 h-4" />}
        title={t.settings.captures.retentionTitle}
        description={t.settings.captures.retentionDesc}
      >
        <div className="flex flex-wrap items-center gap-2 pt-1">
          <button
            type="button"
            disabled={isCleaning !== null}
            onClick={() => handleCleanup(7)}
            className="flex items-center gap-1.5 px-3 py-2 rounded-lg bg-veron-elevated border border-veron-border hover:border-veron-borderHover text-veron-text text-xs font-medium transition-all disabled:opacity-50 press-scale"
          >
            {isCleaning === 7 ? (
              <RefreshCw className="w-3.5 h-3.5 animate-spin text-accent" />
            ) : (
              <Clock className="w-3.5 h-3.5 text-accent" />
            )}
            <span>{t.settings.captures.prune7Days}</span>
          </button>

          <button
            type="button"
            disabled={isCleaning !== null}
            onClick={() => handleCleanup(30)}
            className="flex items-center gap-1.5 px-3 py-2 rounded-lg bg-veron-elevated border border-veron-border hover:border-veron-borderHover text-veron-text text-xs font-medium transition-all disabled:opacity-50 press-scale"
          >
            {isCleaning === 30 ? (
              <RefreshCw className="w-3.5 h-3.5 animate-spin text-accent" />
            ) : (
              <Clock className="w-3.5 h-3.5 text-accent" />
            )}
            <span>{t.settings.captures.prune30Days}</span>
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
              {isConfirmingClear
                ? t.common.confirm
                : t.settings.captures.clearAll}
            </span>
          </button>
        </div>
      </SettingCard>
    </div>
  );
};
