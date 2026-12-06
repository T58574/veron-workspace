import React, { useState } from 'react';
import { Shield, Cpu, Dices } from 'lucide-react';
import { SettingToggle } from '../ui/SettingToggle';
import { useI18n } from '../../../i18n';
import {
  CPU_POOL,
  GPU_POOL,
  BrowserFingerprintConfig,
  getSavedFingerprintConfig,
  saveFingerprintConfig,
  getRandomHardwareSetup,
} from '../../browser/hardwarePool';

interface BrowserAntiDetectCardProps {
  onToast?: (message: string) => void;
}

export const BrowserAntiDetectCard: React.FC<BrowserAntiDetectCardProps> = ({ onToast }) => {
  const { t, interpolate } = useI18n();
  const [config, setConfig] = useState<BrowserFingerprintConfig>(() => getSavedFingerprintConfig());

  const updateConfig = (newCfg: BrowserFingerprintConfig, toastMsg?: string) => {
    setConfig(newCfg);
    saveFingerprintConfig(newCfg);
    window.dispatchEvent(new Event('veron-fingerprint-changed'));
    if (toastMsg && onToast) {
      onToast(toastMsg);
    }
  };

  const handleToggleEnabled = (val: boolean) => {
    const updated = { ...config, enabled: val };
    updateConfig(
      updated,
      val ? t.settings.browser.spoofingEnabledToast : t.settings.browser.spoofingDisabledToast
    );
  };

  const handleToggleWebRtc = (val: boolean) => {
    const updated = { ...config, webrtcShield: val };
    updateConfig(
      updated,
      val
        ? t.settings.browser.webrtcShieldEnabledToast
        : t.settings.browser.webrtcShieldDisabledToast
    );
  };

  const handleRandomize = () => {
    const setup = getRandomHardwareSetup();
    const updated: BrowserFingerprintConfig = {
      ...config,
      enabled: true,
      cpu: setup.cpu.name,
      threads: setup.cpu.threads,
      ram: setup.cpu.ram,
      gpu: setup.gpu.name,
      gpuVendor: setup.gpu.vendor,
      gpuRenderer: setup.gpu.renderer,
    };
    updateConfig(
      updated,
      interpolate(t.settings.browser.setupUpdatedToast, {
        cpu: setup.cpu.name,
        gpu: setup.gpu.name,
      })
    );
  };

  const handleSelectCpu = (cpuName: string) => {
    const found = CPU_POOL.find((c) => c.name === cpuName);
    if (!found) return;
    const updated = {
      ...config,
      cpu: found.name,
      threads: found.threads,
      ram: found.ram,
    };
    updateConfig(updated);
  };

  const handleSelectGpu = (gpuName: string) => {
    const found = GPU_POOL.find((g) => g.name === gpuName);
    if (!found) return;
    const updated = {
      ...config,
      gpu: found.name,
      gpuVendor: found.vendor,
      gpuRenderer: found.renderer,
    };
    updateConfig(updated);
  };

  return (
    <div className="mt-6 flex flex-col gap-3">
      <div className="flex items-center justify-between px-0.5">
        <div>
          <h3 className="text-sm font-semibold text-veron-text flex items-center gap-2">
            <Shield className="w-4 h-4 text-veron-success" />
            <span>{t.settings.browser.antiDetectTitle}</span>
          </h3>
          <p className="text-xs text-veron-muted mt-0.5">{t.settings.browser.antiDetectSubtitle}</p>
        </div>
        <button
          type="button"
          onClick={handleRandomize}
          title={t.settings.browser.randomizeSetup}
          className="flex items-center gap-1.5 px-3 py-1.5 rounded-xl bg-veron-control hover:bg-veron-controlHover active:bg-veron-controlHover border border-veron-border text-xs font-medium text-veron-text hover:text-veron-text transition-all press-scale shrink-0"
        >
          <Dices className="w-3.5 h-3.5 text-accent" />
          <span>{t.settings.browser.randomizeSetup}</span>
        </button>
      </div>

      <div className="rounded-2xl border border-veron-border bg-veron-card divide-y divide-veron-borderSubtle overflow-hidden shadow-sm">
        {/* Toggle Hardware Fingerprint */}
        <div className="p-4 sm:p-5 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
          <div className="min-w-0 pr-2">
            <div className="text-sm font-medium text-veron-text">
              {t.settings.browser.spoofingTitle}
            </div>
            <div className="text-xs text-veron-muted mt-0.5 leading-relaxed">
              {t.settings.browser.spoofingDesc}
            </div>
          </div>
          <div className="shrink-0">
            <SettingToggle
              checked={config.enabled}
              onChange={handleToggleEnabled}
              color="accent"
            />
          </div>
        </div>

        {/* Hardware Selectors (when enabled) */}
        {config.enabled && (
          <div className="p-4 sm:p-5 flex flex-col gap-4 bg-veron-elevated/40">
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3.5">
              {/* CPU Selection */}
              <div className="flex flex-col gap-1.5">
                <label className="text-xs font-medium text-veron-text flex items-center gap-1.5">
                  <Cpu className="w-3.5 h-3.5 text-accent" />
                  <span>{t.settings.browser.cpuModel}</span>
                </label>
                <select
                  value={config.cpu}
                  onChange={(e) => handleSelectCpu(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-veron-elevated border border-veron-border text-xs text-veron-text focus:outline-none focus:border-accent transition-colors"
                >
                  {CPU_POOL.map((c) => (
                    <option key={c.name} value={c.name} className="bg-veron-card text-veron-text">
                      {c.name} ({c.threads} {t.settings.browser.threadsBadge}, {c.ram} {t.settings.browser.ramBadge})
                    </option>
                  ))}
                </select>
              </div>

              {/* GPU Selection */}
              <div className="flex flex-col gap-1.5">
                <label className="text-xs font-medium text-veron-text">
                  {t.settings.browser.gpuModel}
                </label>
                <select
                  value={config.gpu}
                  onChange={(e) => handleSelectGpu(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl bg-veron-elevated border border-veron-border text-xs text-veron-text focus:outline-none focus:border-accent transition-colors"
                >
                  {GPU_POOL.map((g) => (
                    <option key={g.name} value={g.name} className="bg-veron-card text-veron-text">
                      {g.name}
                    </option>
                  ))}
                </select>
              </div>
            </div>

            {/* Active Specs Overview */}
            <div className="rounded-xl bg-veron-control border border-veron-borderSubtle p-3 text-xs flex flex-wrap items-center gap-2">
              <span className="px-2 py-0.5 rounded-lg bg-emerald-500/10 border border-emerald-500/20 text-veron-success font-mono text-[11px]">
                {config.threads} {t.settings.browser.threadsBadge}
              </span>
              <span className="px-2 py-0.5 rounded-lg bg-blue-500/10 border border-blue-500/20 text-blue-400 font-mono text-[11px]">
                {config.ram} {t.settings.browser.ramBadge}
              </span>
              <span className="px-2 py-0.5 rounded-lg bg-purple-500/10 border border-purple-500/20 text-purple-300 font-mono text-[11px] truncate max-w-full" title={config.gpuRenderer}>
                {config.gpuRenderer}
              </span>
            </div>
          </div>
        )}

        {/* Toggle WebRTC Leak Shield */}
        <div className="p-4 sm:p-5 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
          <div className="min-w-0 pr-2">
            <div className="text-sm font-medium text-veron-text">
              {t.settings.browser.webrtcShieldTitle}
            </div>
            <div className="text-xs text-veron-muted mt-0.5 leading-relaxed">
              {t.settings.browser.webrtcShieldDesc}
            </div>
          </div>
          <div className="shrink-0">
            <SettingToggle
              checked={config.webrtcShield}
              onChange={handleToggleWebRtc}
              color="accent"
            />
          </div>
        </div>
      </div>
    </div>
  );
};
