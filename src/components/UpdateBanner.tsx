import React, { useEffect, useState, useCallback } from 'react';
import { Download, RefreshCw, Sparkles, X, AlertTriangle, ChevronDown, ChevronUp } from 'lucide-react';
import { UpdateStateSnapshot } from '../types';
import { applyUpdate, checkForUpdates, downloadUpdate, fetchUpdaterStatus } from '../services/api';
import { useI18n } from '../i18n';

interface UpdateBannerProps {
  onToast?: (msg: string) => void;
}

function formatBytesMb(bytes: number): string {
  if (!bytes || bytes <= 0) return '0 MB';
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export const UpdateBanner: React.FC<UpdateBannerProps> = ({ onToast }) => {
  const { t, language } = useI18n();
  const isRu = language === 'ru';
  const [snapshot, setSnapshot] = useState<UpdateStateSnapshot | null>(null);
  const [dismissedVersion, setDismissedVersion] = useState<string | null>(null);
  const [dismissedReadyVersion, setDismissedReadyVersion] = useState<string | null>(null);
  const [showNotes, setShowNotes] = useState(false);
  const [busy, setBusy] = useState(false);

  const pollStatus = useCallback(async () => {
    try {
      const next = await fetchUpdaterStatus();
      setSnapshot(next);
    } catch {
      // ignore transient errors while server restarts
    }
  }, []);

  useEffect(() => {
    let active = true;
    fetchUpdaterStatus()
      .then((next) => {
        if (active) setSnapshot(next);
      })
      .catch(() => {
        // ignore transient errors while server restarts
      });
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    const active =
      snapshot?.status === 'downloading' ||
      snapshot?.status === 'verifying' ||
      snapshot?.status === 'installing' ||
      snapshot?.status === 'checking';
    const intervalMs = active ? 450 : 60000;
    const timer = setInterval(pollStatus, intervalMs);
    return () => clearInterval(timer);
  }, [snapshot?.status, pollStatus]);

  if (!snapshot) return null;

  const visibleStatuses = new Set([
    'available',
    'downloading',
    'verifying',
    'ready',
    'installing',
    'error',
  ]);
  if (!visibleStatuses.has(snapshot.status)) return null;

  if (
    snapshot.status === 'available' &&
    snapshot.latest_version &&
    dismissedVersion === snapshot.latest_version
  ) {
    return null;
  }

  const handleDownload = async () => {
    setBusy(true);
    try {
      const next = await downloadUpdate();
      setSnapshot(next);
    } catch {
      onToast?.('Failed to start update download');
    } finally {
      setBusy(false);
    }
  };

  const handleApply = async () => {
    setBusy(true);
    try {
      await applyUpdate();
      setSnapshot((prev) => (prev ? { ...prev, status: 'installing' } : prev));
    } catch {
      setBusy(false);
      onToast?.('Failed to launch update installer');
    }
  };

  const handleRetry = async () => {
    setBusy(true);
    try {
      const next = await checkForUpdates();
      setSnapshot(next);
    } finally {
      setBusy(false);
    }
  };

  const handleDismiss = () => {
    if (snapshot.latest_version) {
      setDismissedVersion(snapshot.latest_version);
    } else {
      setSnapshot((prev) => (prev ? { ...prev, status: 'idle' } : prev));
    }
  };

  const isProgress = snapshot.status === 'downloading' || snapshot.status === 'verifying';
  const showReadyModal =
    snapshot.status === 'ready' &&
    (!snapshot.latest_version || dismissedReadyVersion !== snapshot.latest_version);

  return (
    <>
    {showReadyModal && (
      <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 backdrop-blur-sm p-4">
        <div
          role="dialog"
          aria-modal="true"
          className="w-full max-w-sm rounded-xl border border-accent/30 bg-veron-elevated shadow-2xl p-5 text-veron-text"
        >
          <div className="flex items-start gap-3">
            <div className="p-2 rounded-lg bg-accent/15 text-accent shrink-0">
              <Sparkles className="w-5 h-5" />
            </div>
            <div className="min-w-0">
              <h3 className="text-sm font-semibold text-veron-text">
                {isRu ? 'Обновление готово' : 'Update ready'}
              </h3>
              <p className="mt-1 text-xs text-veron-muted leading-relaxed">
                {isRu
                  ? `Новая версия v${snapshot.latest_version} загружена и проверена. Перезапустить Veron сейчас?`
                  : `Version v${snapshot.latest_version} has been downloaded and verified. Restart Veron now?`}
              </p>
              <p className="mt-1.5 text-[11px] text-veron-muted/80">
                {t.updater.sessionsSafeHint}
              </p>
            </div>
          </div>
          <div className="mt-4 flex items-center justify-end gap-2">
            <button
              type="button"
              disabled={busy}
              onClick={() => {
                if (snapshot.latest_version) {
                  setDismissedReadyVersion(snapshot.latest_version);
                }
              }}
              className="px-3 py-1.5 rounded-lg bg-veron-control hover:bg-veron-controlHover text-veron-text text-xs font-medium transition-colors"
            >
              {isRu ? 'Позже' : 'Later'}
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={handleApply}
              className="flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg bg-accent hover:bg-accent-hover text-accent-fg text-xs font-semibold transition-all press-scale disabled:opacity-50"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${busy ? 'animate-spin' : ''}`} />
              <span>{isRu ? 'Да, перезапустить' : 'Yes, restart'}</span>
            </button>
          </div>
        </div>
      </div>
    )}
    <div className="shrink-0 border-b border-accent/25 bg-veron-elevated px-3 py-2 text-xs text-veron-text select-none z-20">
      <div className="flex items-center justify-between gap-3 flex-wrap">
        <div className="flex items-center gap-2.5 min-w-0">
          {snapshot.status === 'error' ? (
            <AlertTriangle className="w-4 h-4 text-veron-danger shrink-0" />
          ) : isProgress || snapshot.status === 'installing' ? (
            <RefreshCw className="w-4 h-4 text-accent animate-spin shrink-0" />
          ) : (
            <Sparkles className="w-4 h-4 text-accent shrink-0" />
          )}

          <div className="flex items-center gap-2 min-w-0 flex-wrap">
            {snapshot.status === 'available' && (
              <>
                <span className="font-semibold text-veron-text">{t.updater.availableTitle}</span>
                <span className="font-mono text-[11px] px-1.5 py-0.5 rounded bg-accent/15 text-accent border border-accent/30">
                  v{snapshot.current_version} → v{snapshot.latest_version}
                </span>
              </>
            )}
            {snapshot.status === 'downloading' && (
              <>
                <span className="font-semibold text-veron-text">{t.updater.downloading}</span>
                <span className="font-mono text-[11px] text-veron-muted">
                  {formatBytesMb(snapshot.downloaded_bytes)}
                  {snapshot.total_bytes > 0 ? ` / ${formatBytesMb(snapshot.total_bytes)}` : ''} ({snapshot.percent}%)
                </span>
              </>
            )}
            {snapshot.status === 'verifying' && (
              <span className="font-semibold text-veron-text">{t.updater.verifying}</span>
            )}
            {snapshot.status === 'ready' && (
              <>
                <span className="font-semibold text-veron-text">
                  {t.updater.readyTitle} (v{snapshot.latest_version})
                </span>
                <span className="text-[11px] text-veron-muted hidden sm:inline">
                  {t.updater.sessionsSafeHint}
                </span>
              </>
            )}
            {snapshot.status === 'installing' && (
              <span className="font-semibold text-accent">{t.updater.restarting}</span>
            )}
            {snapshot.status === 'error' && (
              <span className="text-veron-danger truncate max-w-lg">
                {snapshot.error || 'Update error'}
              </span>
            )}
          </div>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          {snapshot.release_notes && snapshot.status === 'available' && (
            <button
              type="button"
              onClick={() => setShowNotes((v) => !v)}
              className="flex items-center gap-1 px-2 py-1 rounded-lg text-[11px] text-veron-muted hover:text-veron-text hover:bg-veron-control transition-colors"
            >
              <span>{t.updater.notesToggle}</span>
              {showNotes ? <ChevronUp className="w-3 h-3" /> : <ChevronDown className="w-3 h-3" />}
            </button>
          )}

          {snapshot.status === 'available' && (
            <button
              type="button"
              disabled={busy}
              onClick={handleDownload}
              className="flex items-center gap-1.5 px-3 py-1 rounded-lg bg-accent hover:bg-accent-hover text-accent-fg font-semibold text-xs transition-all press-scale disabled:opacity-50"
            >
              <Download className="w-3.5 h-3.5" />
              <span>{t.updater.downloadBtn}</span>
            </button>
          )}

          {snapshot.status === 'ready' && (
            <button
              type="button"
              disabled={busy}
              onClick={handleApply}
              className="flex items-center gap-1.5 px-3 py-1 rounded-lg bg-accent hover:bg-accent-hover text-accent-fg font-semibold text-xs transition-all press-scale disabled:opacity-50"
            >
              <RefreshCw className="w-3.5 h-3.5" />
              <span>{t.updater.updateRestartBtn}</span>
            </button>
          )}

          {snapshot.status === 'error' && (
            <button
              type="button"
              disabled={busy}
              onClick={handleRetry}
              className="flex items-center gap-1 px-2.5 py-1 rounded-lg bg-veron-control hover:bg-veron-controlHover text-veron-text font-medium text-xs transition-colors"
            >
              <span>{t.updater.retryBtn}</span>
            </button>
          )}

          {(snapshot.status === 'available' || snapshot.status === 'error') && (
            <button
              type="button"
              onClick={handleDismiss}
              title={t.updater.dismiss}
              aria-label={t.updater.dismiss}
              className="p-1 rounded-lg text-veron-muted hover:text-veron-text hover:bg-veron-control transition-colors"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          )}
        </div>
      </div>

      {/* Live download progress bar */}
      {isProgress && (
        <div className="mt-2 h-1.5 w-full rounded-full bg-veron-bg overflow-hidden border border-veron-borderSubtle">
          <div
            className="h-full bg-accent transition-all duration-300 rounded-full"
            style={{ width: `${Math.max(4, Math.min(100, snapshot.percent))}%` }}
          />
        </div>
      )}

      {/* Optional compact release notes drawer */}
      {showNotes && snapshot.release_notes && (
        <div className="mt-2 p-2.5 rounded-lg bg-veron-bg border border-veron-borderSubtle text-[11px] text-veron-muted whitespace-pre-wrap max-h-36 overflow-y-auto custom-scrollbar font-mono">
          {snapshot.release_notes}
        </div>
      )}
    </div>
    </>
  );
};
