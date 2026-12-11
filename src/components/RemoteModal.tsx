import React, { useEffect, useState } from 'react';
import QRCode from 'qrcode';
import { X, Smartphone, Copy, Check, Wifi, Edit3, ShieldAlert } from 'lucide-react';
import { SystemInfo } from '../types';
import {
  copyToGlobalClipboard,
  fetchLanState,
  toggleLanState,
  fetchReverseTunnelState,
  toggleReverseTunnelState,
  getAuthToken,
  DEFAULT_PORT,
} from '../services/api';
import { PREFERENCE_KEYS, readString, writeString } from '../services/preferences';
import { useI18n } from '../i18n';

interface RemoteModalProps {
  isOpen: boolean;
  onClose: () => void;
  systemInfo: SystemInfo | null;
}

function toggleActionButtonClass(isActive: boolean, isDisabled: boolean): string {
  const base = 'px-3 py-1.5 rounded-xl text-xs font-semibold transition-all shrink-0';
  if (isDisabled) {
    return `${base} bg-veron-control border border-veron-borderSubtle text-veron-faint cursor-not-allowed`;
  }
  if (isActive) {
    return `${base} bg-veron-control hover:bg-veron-controlHover border border-veron-border text-veron-text press-scale`;
  }
  return `${base} bg-accent hover:bg-accent-hover text-accent-fg shadow-sm press-scale`;
}

export const RemoteModal: React.FC<RemoteModalProps> = ({ isOpen, onClose, systemInfo }) => {
  const { t } = useI18n();
  const [selectedIp, setSelectedIp] = useState<string>(() => {
    return readString(PREFERENCE_KEYS.remoteIp) || '';
  });
  const [isCustomIp, setIsCustomIp] = useState(false);
  const [customIpInput, setCustomIpInput] = useState('');
  const [qrDataUrl, setQrDataUrl] = useState<string>('');
  const [copied, setCopied] = useState(false);
  const [lanEnabled, setLanEnabled] = useState(false);
  const [lanCapable, setLanCapable] = useState(true);
  const [isTogglingLan, setIsTogglingLan] = useState(false);
  const [lanError, setLanError] = useState('');
  const [tunnelEnabled, setTunnelEnabled] = useState(false);
  const [tunnelActiveCount, setTunnelActiveCount] = useState(0);
  const [tunnelConfiguredCount, setTunnelConfiguredCount] = useState(0);
  const [isTogglingTunnel, setIsTogglingTunnel] = useState(false);
  const [tunnelError, setTunnelError] = useState('');

  useEffect(() => {
    if (isOpen) {
      fetchLanState()
        .then((res) => {
          setLanEnabled(res.enabled);
          setLanCapable(res.lan_capable);
        })
        .catch(() => {});
      fetchReverseTunnelState()
        .then((res) => {
          setTunnelEnabled(res.enabled);
          setTunnelActiveCount(res.active_count);
          setTunnelConfiguredCount(res.configured_count);
        })
        .catch(() => {});
    }
  }, [isOpen]);

  const handleToggleTunnel = async () => {
    setIsTogglingTunnel(true);
    setTunnelError('');
    try {
      const res = await toggleReverseTunnelState();
      setTunnelEnabled(res.enabled);
      setTunnelActiveCount(res.active_count);
      setTunnelConfiguredCount(res.configured_count);
    } catch (err) {
      setTunnelError(err instanceof Error ? err.message : t.remoteModal.tunnelToggleFailed);
    } finally {
      setIsTogglingTunnel(false);
    }
  };

  const handleToggleLan = async () => {
    setIsTogglingLan(true);
    setLanError('');
    try {
      const res = await toggleLanState();
      setLanEnabled(res.enabled);
      setLanCapable(res.lan_capable);
    } catch (err) {
      setLanError(err instanceof Error ? err.message : t.remoteModal.lanToggleFailed);
    } finally {
      setIsTogglingLan(false);
    }
  };

  useEffect(() => {
    if (systemInfo?.local_ip) {
      const savedIp = readString(PREFERENCE_KEYS.remoteIp);
      if (!savedIp) {
        setSelectedIp(systemInfo.local_ip);
      }
    }
  }, [systemInfo?.local_ip]);

  const handleSelectIp = (ip: string) => {
    setSelectedIp(ip);
    writeString(PREFERENCE_KEYS.remoteIp, ip);
  };

  const handleApplyCustomIp = (e: React.FormEvent) => {
    e.preventDefault();
    if (customIpInput.trim()) {
      handleSelectIp(customIpInput.trim());
      setIsCustomIp(false);
    }
  };

  const effectiveIp = selectedIp || systemInfo?.local_ip || 'localhost';
  const effectivePort = systemInfo?.port || DEFAULT_PORT;
  const lanUrl = `http://${effectiveIp}:${effectivePort}`;
  const authToken = getAuthToken();
  const lanUrlWithToken = authToken
    ? `${lanUrl}?token=${encodeURIComponent(authToken)}`
    : lanUrl;

  useEffect(() => {
    if (isOpen && lanUrlWithToken) {
      QRCode.toDataURL(lanUrlWithToken, {
        width: 220,
        margin: 1,
        color: {
          dark: '#000000',
          light: '#ffffff',
        },
      })
        .then((url: string) => setQrDataUrl(url))
        .catch((err: unknown) => console.error('QR generation error:', err));
    }
  }, [isOpen, lanUrlWithToken]);

  useEffect(() => {
    if (!isOpen) return;
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        onClose();
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [isOpen, onClose]);

  if (!isOpen) return null;

  const handleCopy = () => {
    // Copy the exact URL displayed in the box (without silently embedding the
    // bearer token into the clipboard; the QR code carries the pairing token).
    copyToGlobalClipboard(lanUrl);
    setCopied(true);
    setTimeout(() => setCopied(false), 2000);
  };

  const isLanDisabled = isTogglingLan || !lanCapable;
  const isTunnelDisabled = isTogglingTunnel || (tunnelConfiguredCount === 0 && !tunnelEnabled);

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
      <div className="relative w-full max-w-md bg-veron-elevated border border-veron-borderStrong rounded-2xl p-6 shadow-pop text-veron-text animate-dialog-in will-change-transform">
        {/* Header */}
        <div className="flex items-center justify-between mb-5">
          <div className="flex items-center gap-3">
            <div className="w-10 h-10 rounded-xl bg-veron-control border border-veron-border flex items-center justify-center text-veron-text">
              <Smartphone className="w-5 h-5" />
            </div>
            <div>
              <h3 className="text-sm font-semibold text-veron-text tracking-tight">{t.remoteModal.title}</h3>
              <p className="text-xs text-veron-muted flex items-center gap-1.5 mt-0.5">
                <Wifi className="w-3 h-3" />
                <span>{t.remoteModal.subtitle}</span>
              </p>
            </div>
          </div>
          <button
            onClick={onClose}
            className="p-1 rounded-lg text-veron-muted hover:text-veron-text hover:bg-veron-control transition-colors press-scale"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* LAN Control Banner */}
        <div className="rounded-xl border border-veron-border bg-veron-card p-3.5 flex items-center justify-between mb-4">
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
                {!lanCapable
                  ? t.remoteModal.lanNotCapableTitle
                  : lanEnabled
                    ? t.remoteModal.lanStatusEnabled
                    : t.remoteModal.lanStatusDisabled}
              </div>
              <div className="text-[11px] text-veron-muted truncate mt-0.5">
                {!lanCapable
                  ? t.remoteModal.lanNotCapableDesc
                  : lanEnabled
                    ? t.remoteModal.lanSharingDesc
                    : t.remoteModal.lanDisabledNotice}
              </div>
            </div>
          </div>
          <button
            type="button"
            onClick={handleToggleLan}
            disabled={isLanDisabled}
            className={toggleActionButtonClass(lanEnabled, isLanDisabled)}
          >
            {isTogglingLan ? '...' : lanEnabled ? t.remoteModal.lanDisableBtn : t.remoteModal.lanEnableBtn}
          </button>
        </div>

        {lanError && (
          <div className="rounded-xl border border-veron-danger/30 bg-veron-dangerSoft px-3 py-2 mb-4 text-[11px] text-veron-danger break-words">
            {lanError}
          </div>
        )}

        {/* Reverse SSH Tunnel Control Banner */}
        <div className="rounded-xl border border-veron-border bg-veron-card p-3.5 flex items-center justify-between mb-4">
          <div className="flex items-center gap-2.5 min-w-0 pr-3">
            <div
              className={`w-2.5 h-2.5 rounded-full shrink-0 ${
                tunnelEnabled
                  ? 'bg-veron-success shadow-[0_0_8px_var(--veron-success)]'
                  : 'bg-veron-faint'
              }`}
            />
            <div className="min-w-0">
              <div className="text-xs font-semibold text-veron-text truncate">
                {tunnelEnabled
                  ? t.remoteModal.tunnelStatusEnabled
                  : t.remoteModal.tunnelStatusDisabled}
              </div>
              <div className="text-[11px] text-veron-muted truncate mt-0.5">
                {tunnelConfiguredCount === 0
                  ? t.remoteModal.tunnelNoServersDesc
                  : tunnelEnabled
                    ? t.remoteModal.tunnelActiveDesc
                        .replace('{active}', String(tunnelActiveCount))
                        .replace('{configured}', String(tunnelConfiguredCount))
                    : t.remoteModal.tunnelDisabledDesc}
              </div>
            </div>
          </div>
          <button
            type="button"
            onClick={handleToggleTunnel}
            disabled={isTunnelDisabled}
            className={toggleActionButtonClass(tunnelEnabled, isTunnelDisabled)}
          >
            {isTogglingTunnel
              ? '...'
              : tunnelEnabled
                ? t.remoteModal.tunnelDisableBtn
                : t.remoteModal.tunnelEnableBtn}
          </button>
        </div>

        {tunnelError && (
          <div className="rounded-xl border border-veron-danger/30 bg-veron-dangerSoft px-3 py-2 mb-4 text-[11px] text-veron-danger break-words">
            {tunnelError}
          </div>
        )}

        {/* QR Code Container */}
        <div className="flex flex-col items-center justify-center p-4 bg-veron-card border border-veron-border rounded-xl mb-4 min-h-[220px]">
          {!lanEnabled || !lanCapable ? (
            <div className="flex flex-col items-center justify-center text-center p-4">
              <div className="w-11 h-11 rounded-xl bg-veron-control border border-veron-borderSubtle flex items-center justify-center mb-2.5 text-veron-faint">
                <ShieldAlert className="w-5 h-5" />
              </div>
              <span className="text-xs font-mono font-medium text-veron-text">127.0.0.1</span>
              <span className="text-[11px] text-veron-muted mt-1 max-w-xs leading-relaxed">
                {!lanCapable ? t.remoteModal.lanNotCapableDesc : t.remoteModal.lanDisabledNotice}
              </span>
            </div>
          ) : qrDataUrl ? (
            <div className="flex flex-col items-center">
              <div className="p-3 bg-white rounded-xl shadow-card">
                <img src={qrDataUrl} alt="Mobile Remote QR Code" className="w-36 h-36 block" />
              </div>
              <p className="text-[11px] text-veron-muted mt-2.5 text-center">
                {t.remoteModal.scanHint}
              </p>
            </div>
          ) : (
            <div className="flex items-center justify-center text-veron-muted text-xs">
              {t.remoteModal.generatingQr}
            </div>
          )}
        </div>

        {/* Network Interface / IP Selector */}
        <div className="mb-3">
          <div className="flex items-center justify-between text-xs text-veron-muted mb-1.5 px-0.5">
            <span>{t.remoteModal.ipLabel}</span>
            <button
              type="button"
              onClick={() => {
                setIsCustomIp(!isCustomIp);
                setCustomIpInput(effectiveIp);
              }}
              className="text-[11px] text-veron-muted hover:text-veron-text flex items-center gap-1 transition-colors press-scale"
            >
              <Edit3 className="w-3 h-3" />
              <span>{isCustomIp ? t.remoteModal.selectFromList : t.remoteModal.specifyManually}</span>
            </button>
          </div>

          {isCustomIp ? (
            <form onSubmit={handleApplyCustomIp} className="flex gap-1.5">
              <input
                type="text"
                value={customIpInput}
                onChange={(e) => setCustomIpInput(e.target.value)}
                placeholder="192.168.x.x"
                className="flex-1 bg-veron-control border border-veron-border focus:border-accent/60 rounded-xl px-3 py-2 text-xs text-veron-text font-mono outline-none transition-colors"
                autoFocus
              />
              <button
                type="submit"
                className="px-3.5 py-2 bg-accent hover:bg-accent-hover text-accent-fg font-semibold rounded-xl text-xs transition-all press-scale shadow-sm"
              >
                {t.remoteModal.apply}
              </button>
            </form>
          ) : systemInfo?.interfaces && systemInfo.interfaces.length > 1 ? (
            <select
              value={effectiveIp}
              onChange={(e) => handleSelectIp(e.target.value)}
              className="w-full bg-veron-control border border-veron-border focus:border-accent/60 rounded-xl px-3 py-2 text-xs text-veron-text outline-none font-mono transition-colors cursor-pointer"
            >
              {systemInfo.interfaces.map((iface) => (
                <option key={`${iface.name}-${iface.ip}`} value={iface.ip} className="bg-veron-elevated text-veron-text">
                  {iface.ip} ({iface.name})
                </option>
              ))}
            </select>
          ) : (
            <div className="flex items-center justify-between px-3 py-2 rounded-xl bg-veron-control border border-veron-border text-xs font-mono text-veron-text">
              <span>{effectiveIp}</span>
              <span className="text-[10px] text-veron-faint font-sans">LAN IPv4</span>
            </div>
          )}
        </div>

        {/* URL Box */}
        <div className="flex items-center gap-2 p-1.5 bg-veron-card border border-veron-border rounded-xl text-xs font-mono mb-3">
          <span className="truncate flex-1 px-2.5 text-veron-text text-xs">{lanUrl}</span>
          <button
            onClick={handleCopy}
            className={`flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-xs font-semibold border transition-all press-scale shrink-0 ${
              copied
                ? 'bg-veron-success/15 border-veron-success/30 text-veron-success'
                : 'bg-veron-control hover:bg-veron-controlHover border-veron-border text-veron-text'
            }`}
          >
            {copied ? <Check className="w-3.5 h-3.5 stroke-[2.5]" /> : <Copy className="w-3.5 h-3.5" />}
            <span>{copied ? t.remoteModal.copied : t.remoteModal.copy}</span>
          </button>
        </div>

        {/* Quick Hint */}
        <div className="text-[11px] text-veron-muted leading-relaxed bg-veron-card/50 p-3 rounded-xl border border-veron-borderSubtle">
          <span className="font-medium text-veron-text block mb-0.5">{t.remoteModal.hintTitle}</span>
          <span>{t.remoteModal.hintDesc}</span>
        </div>
      </div>
    </div>
  );
};
