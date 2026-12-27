import React, { useEffect, useState } from 'react';
import QRCode from 'qrcode';
import { X, Smartphone, Copy, Check, Wifi, ShieldAlert } from 'lucide-react';
import { SystemInfo } from '../types';
import {
  copyToGlobalClipboard,
  fetchLanState,
  toggleLanState,
  getAuthToken,
  DEFAULT_PORT,
} from '../services/api';
import { useI18n } from '../i18n';

interface RemoteModalProps {
  isOpen: boolean;
  onClose: () => void;
  systemInfo: SystemInfo | null;
}

function toggleActionButtonClass(isActive: boolean, isDisabled: boolean): string {
  const base = 'px-3.5 py-1.5 rounded-xl text-xs font-semibold transition-all shrink-0';
  if (isDisabled) {
    return `${base} bg-veron-control border border-veron-borderSubtle text-veron-faint cursor-not-allowed`;
  }
  if (isActive) {
    return `${base} bg-veron-control hover:bg-veron-controlHover border border-veron-border text-veron-text press-scale cursor-pointer`;
  }
  return `${base} bg-accent hover:bg-accent-hover text-accent-fg shadow-sm press-scale cursor-pointer`;
}

export const RemoteModal: React.FC<RemoteModalProps> = ({ isOpen, onClose, systemInfo }) => {
  const { t } = useI18n();
  const [qrDataUrl, setQrDataUrl] = useState<string>('');
  const [copied, setCopied] = useState(false);
  const [lanEnabled, setLanEnabled] = useState(false);
  const [lanCapable, setLanCapable] = useState(true);
  const [liveIp, setLiveIp] = useState<string>('');
  const [livePort, setLivePort] = useState<number>(DEFAULT_PORT);
  const [isTogglingLan, setIsTogglingLan] = useState(false);
  const [lanError, setLanError] = useState('');

  useEffect(() => {
    if (!isOpen) return;
    fetchLanState()
      .then((res) => {
        setLanEnabled(res.enabled);
        setLanCapable(res.lan_capable);
        if (res.ip) setLiveIp(res.ip);
        if (res.port) setLivePort(res.port);
      })
      .catch(() => {});
  }, [isOpen]);

  const handleToggleLan = async () => {
    setIsTogglingLan(true);
    setLanError('');
    try {
      const res = await toggleLanState();
      setLanEnabled(res.enabled);
      setLanCapable(res.lan_capable);
      if (res.ip) setLiveIp(res.ip);
      if (res.port) setLivePort(res.port);
    } catch (err) {
      setLanError(err instanceof Error ? err.message : t.remoteModal.lanToggleFailed);
    } finally {
      setIsTogglingLan(false);
    }
  };

  const effectiveIp = liveIp || systemInfo?.local_ip || '127.0.0.1';
  const effectivePort = livePort || systemInfo?.port || DEFAULT_PORT;
  const displayUrl = `http://${effectiveIp}:${effectivePort}`;
  const authToken = getAuthToken();
  const pairingUrl = authToken
    ? `${displayUrl}?token=${encodeURIComponent(authToken)}`
    : displayUrl;

  useEffect(() => {
    if (!isOpen || !lanEnabled || !lanCapable) return;
    QRCode.toDataURL(pairingUrl, {
      width: 240,
      margin: 1,
      color: {
        dark: '#000000',
        light: '#ffffff',
      },
    })
      .then((url: string) => setQrDataUrl(url))
      .catch((err: unknown) => console.error('QR generation error:', err));
  }, [isOpen, lanEnabled, lanCapable, pairingUrl]);

  useEffect(() => {
    if (!isOpen) return;
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [isOpen, onClose]);

  if (!isOpen) return null;

  const handleCopy = () => {
    copyToGlobalClipboard(pairingUrl);
    setCopied(true);
    setTimeout(() => setCopied(false), 2000);
  };

  const isLanDisabled = isTogglingLan || !lanCapable;

  return (
    <div
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      role="dialog"
      aria-modal="true"
      aria-label={t.remoteModal.title}
      className="fixed inset-0 z-50 flex items-center justify-center bg-veron-overlay backdrop-blur-md p-4 animate-overlay-in select-none"
    >
      <div className="relative w-full max-w-sm bg-veron-elevated border border-veron-borderStrong rounded-2xl p-5 shadow-pop text-veron-text animate-dialog-in will-change-transform">
        {/* Header */}
        <div className="flex items-center justify-between mb-4">
          <div className="flex items-center gap-2.5">
            <div className="w-9 h-9 rounded-xl bg-veron-control border border-veron-border flex items-center justify-center text-veron-text">
              <Smartphone className="w-4.5 h-4.5" />
            </div>
            <div>
              <h3 className="text-sm font-semibold text-veron-text tracking-tight">
                {t.remoteModal.title}
              </h3>
              <p className="text-[11px] text-veron-muted flex items-center gap-1 mt-0.5">
                <Wifi className="w-3 h-3" />
                <span>{t.remoteModal.subtitle}</span>
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="p-1 rounded-lg text-veron-muted hover:text-veron-text hover:bg-veron-control transition-colors press-scale cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Single LAN Switch */}
        <div className="rounded-xl border border-veron-border bg-veron-card p-3 flex items-center justify-between mb-4">
          <div className="flex items-center gap-2.5 min-w-0 pr-3">
            <div
              className={`w-2.5 h-2.5 rounded-full shrink-0 ${
                lanEnabled && lanCapable
                  ? 'bg-veron-success shadow-[0_0_8px_var(--veron-success)]'
                  : 'bg-veron-faint'
              }`}
            />
            <div className="min-w-0">
              <div className="text-xs font-semibold text-veron-text truncate">
                {lanEnabled ? t.remoteModal.lanStatusEnabled : t.remoteModal.lanStatusDisabled}
              </div>
              <div className="text-[11px] text-veron-muted font-mono truncate">
                {lanEnabled ? displayUrl : '127.0.0.1'}
              </div>
            </div>
          </div>
          <button
            type="button"
            onClick={handleToggleLan}
            disabled={isLanDisabled}
            className={toggleActionButtonClass(lanEnabled, isLanDisabled)}
          >
            {isTogglingLan
              ? '...'
              : lanEnabled
                ? t.remoteModal.lanDisableBtn
                : t.remoteModal.lanEnableBtn}
          </button>
        </div>

        {lanError && (
          <div className="rounded-xl border border-veron-danger/30 bg-veron-dangerSoft px-3 py-2 mb-4 text-[11px] text-veron-danger break-words">
            {lanError}
          </div>
        )}

        {/* QR Code */}
        <div className="flex flex-col items-center justify-center p-4 bg-veron-card border border-veron-border rounded-xl mb-3 min-h-[210px]">
          {!lanEnabled || !lanCapable ? (
            <div className="flex flex-col items-center justify-center text-center p-3">
              <div className="w-10 h-10 rounded-xl bg-veron-control border border-veron-borderSubtle flex items-center justify-center mb-2.5 text-veron-faint">
                <ShieldAlert className="w-5 h-5" />
              </div>
              <span className="text-xs text-veron-muted max-w-[240px] leading-relaxed">
                {!lanCapable ? t.remoteModal.lanNotCapableDesc : t.remoteModal.lanDisabledNotice}
              </span>
            </div>
          ) : qrDataUrl ? (
            <div className="flex flex-col items-center">
              <div className="p-2.5 bg-white rounded-xl shadow-card">
                <img src={qrDataUrl} alt="Mobile Remote QR Code" className="w-40 h-40 block" />
              </div>
              <p className="text-[11px] text-veron-muted mt-2.5 text-center">
                {t.remoteModal.scanHint}
              </p>
            </div>
          ) : (
            <div className="text-xs text-veron-muted">{t.remoteModal.generatingQr}</div>
          )}
        </div>

        {/* Single Auto Address + Copy Pairing Link */}
        {lanEnabled && lanCapable && (
          <div className="flex items-center gap-2">
            <div className="flex-1 px-3 py-2 rounded-xl bg-veron-card border border-veron-border font-mono text-xs text-veron-text truncate select-all">
              {displayUrl}
            </div>
            <button
              type="button"
              onClick={handleCopy}
              title={t.common.copied}
              className="px-3 py-2 rounded-xl bg-veron-control hover:bg-veron-controlHover border border-veron-border text-xs font-medium text-veron-text flex items-center gap-1.5 transition-all press-scale cursor-pointer shrink-0"
            >
              {copied ? (
                <>
                  <Check className="w-3.5 h-3.5 text-veron-success" />
                  <span>{t.common.copied}</span>
                </>
              ) : (
                <>
                  <Copy className="w-3.5 h-3.5" />
                  <span>Copy</span>
                </>
              )}
            </button>
          </div>
        )}
      </div>
    </div>
  );
};
