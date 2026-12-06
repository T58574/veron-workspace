import React, { useState } from 'react';
import { Compass, Check } from 'lucide-react';
import { SettingToggle } from '../ui/SettingToggle';
import { SettingSelectRow } from '../ui/SettingSelectRow';
import { BrowserHistoryModal } from './BrowserHistoryModal';
import { BrowserAntiDetectCard } from './BrowserAntiDetectCard';
import { useI18n } from '../../../i18n';
import { useBrowserPreferences } from '../../../hooks/useBrowserPreferences';
import {
  BrowserPreferences,
  removePreference,
  saveBrowserPreferences,
  PREFERENCE_KEYS,
} from '../../../services/preferences';

export interface BrowserSectionProps {
  onToast?: (message: string) => void;
}

export const BrowserSection: React.FC<BrowserSectionProps> = ({ onToast }) => {
  const { t } = useI18n();

  /**
   * The preferences of the browser live in one place: the settings write them
   * through the preferences module and the browser reads them from there.
   */
  const preferences = useBrowserPreferences();

  const updatePreferences = (patch: Partial<BrowserPreferences>) => {
    saveBrowserPreferences({ ...preferences, ...patch });
  };

  const [isClearing, setIsClearing] = useState(false);
  const [clearedSuccess, setClearedSuccess] = useState(false);
  const [showHistoryModal, setShowHistoryModal] = useState(false);

  const handleToggleManage = (val: boolean) => {
    updatePreferences({ manageEnabled: val });
    onToast?.(val ? t.toasts.browserManageEnabled : t.toasts.browserManageDisabled);
  };

  const handleClearBrowserData = () => {
    setIsClearing(true);
    setTimeout(() => {
      removePreference(PREFERENCE_KEYS.browserUrl);
      setIsClearing(false);
      setClearedSuccess(true);
      onToast?.(t.settings.browser.browserDataCleared);
      setTimeout(() => setClearedSuccess(false), 2500);
    }, 400);
  };

  return (
    <div className="flex flex-col gap-6 animate-fade-in">
      <div>
        <h2 className="text-2xl font-bold tracking-tight text-veron-text mb-1">
          {t.settings.browser.title}
        </h2>
        <p className="text-sm text-veron-muted">{t.settings.browser.subtitle}</p>
      </div>

      {/* Top Highlight Card */}
      <div className="rounded-2xl border border-veron-border bg-veron-card p-5 flex items-center justify-between shadow-sm">
        <div className="flex items-center gap-3.5 min-w-0 pr-4">
          <div className="w-10 h-10 rounded-xl bg-veron-control border border-veron-borderSubtle flex items-center justify-center text-veron-text shrink-0">
            <Compass className="w-5 h-5" />
          </div>
          <div className="min-w-0">
            <div className="text-sm font-semibold text-veron-text">
              {t.settings.browser.manageTitle}
            </div>
            <div className="text-xs text-veron-muted mt-0.5 truncate sm:text-clip">
              {t.settings.browser.manageDesc}
            </div>
          </div>
        </div>
        <SettingToggle checked={preferences.manageEnabled} onChange={handleToggleManage} color="accent" />
      </div>

      {/* Main Settings Group */}
      <div>
        <div className="flex items-center justify-between mb-2.5 px-0.5">
          <h3 className="text-xs font-semibold uppercase tracking-wider text-veron-muted">
            {t.settings.browser.sectionBasic}
          </h3>
        </div>

        <div className="rounded-2xl border border-veron-border bg-veron-card divide-y divide-veron-borderSubtle overflow-hidden shadow-sm">
          <SettingSelectRow
            label={t.settings.browser.openDefaultTitle}
            description={t.settings.browser.openDefaultDesc}
            value={preferences.defaultOpen}
            onChange={(val) => updatePreferences({ defaultOpen: val as BrowserPreferences['defaultOpen'] })}
            options={[
              { value: 'veron', label: t.settings.browser.openDefaultVeron },
              { value: 'chromium', label: t.settings.browser.openDefaultChromium },
            ]}
          />

          <SettingSelectRow
            label={t.settings.browser.openLocalTitle}
            description={t.settings.browser.openLocalDesc}
            value={preferences.localOpen}
            onChange={(val) => updatePreferences({ localOpen: val as BrowserPreferences['localOpen'] })}
            options={[
              { value: 'veron', label: t.settings.browser.openLocalVeron },
              { value: 'chromium', label: t.settings.browser.openLocalChromium },
            ]}
          />

          {/* Show Full URL */}
          <div className="p-4 sm:p-5 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
            <div className="min-w-0 pr-2">
              <div className="text-sm font-medium text-veron-text">
                {t.settings.browser.showFullUrlTitle}
              </div>
              <div className="text-xs text-veron-muted mt-0.5 leading-relaxed">
                {t.settings.browser.showFullUrlDesc}
              </div>
            </div>
            <div className="shrink-0">
              <SettingToggle
                checked={preferences.showFullUrl}
                onChange={(val) => updatePreferences({ showFullUrl: val })}
                color="blue"
              />
            </div>
          </div>

          {/* Clear Browser Data */}
          <div className="p-4 sm:p-5 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
            <div className="min-w-0 pr-2">
              <div className="text-sm font-medium text-veron-text">
                {t.settings.browser.browserDataTitle}
              </div>
              <div className="text-xs text-veron-muted mt-0.5 leading-relaxed">
                {t.settings.browser.browserDataDesc}
              </div>
            </div>
            <div className="shrink-0">
              <button
                type="button"
                onClick={handleClearBrowserData}
                disabled={isClearing}
                className={`flex items-center gap-2 px-3.5 py-1.5 rounded-xl text-xs font-medium border transition-all duration-150 press-scale ${
                  clearedSuccess
                    ? 'bg-emerald-500/15 border-emerald-500/30 text-veron-success'
                    : 'bg-veron-control hover:bg-veron-controlHover active:bg-veron-controlHover border-veron-border text-veron-text hover:text-veron-text'
                }`}
              >
                {clearedSuccess ? (
                  <>
                    <Check className="w-3.5 h-3.5 text-veron-success" />
                    <span>{t.settings.browser.browserDataCleared}</span>
                  </>
                ) : (
                  <span>
                    {isClearing ? t.settings.browser.clearingBrowserData : t.settings.browser.clearBrowserData}
                  </span>
                )}
              </button>
            </div>
          </div>

          {/* Browsing History */}
          <div className="p-4 sm:p-5 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
            <div className="min-w-0 pr-2">
              <div className="text-sm font-medium text-veron-text">
                {t.settings.browser.historyTitle}
              </div>
              <div className="text-xs text-veron-muted mt-0.5 leading-relaxed">
                {t.settings.browser.historyDesc}
              </div>
            </div>
            <div className="shrink-0">
              <button
                type="button"
                onClick={() => setShowHistoryModal(true)}
                className="px-3.5 py-1.5 rounded-xl bg-veron-control hover:bg-veron-controlHover active:bg-veron-controlHover border border-veron-border text-xs font-medium text-veron-text hover:text-veron-text transition-all press-scale"
              >
                {t.settings.browser.manageButton}
              </button>
            </div>
          </div>

          <SettingSelectRow
            label={t.settings.browser.annotationScreenshotsTitle}
            description={t.settings.browser.annotationScreenshotsDesc}
            value={preferences.annotationScreenshots}
            onChange={(val) =>
              updatePreferences({
                annotationScreenshots: val as BrowserPreferences['annotationScreenshots'],
              })
            }
            options={[
              { value: 'always', label: t.settings.browser.annotationAlways },
              { value: 'on_request', label: t.settings.browser.annotationOnRequest },
              { value: 'disabled', label: t.settings.browser.annotationDisabled },
            ]}
          />

          <SettingSelectRow
            label={t.settings.browser.trafficRoutingTitle}
            description={t.settings.browser.trafficRoutingDesc}
            value={preferences.trafficRouting}
            onChange={(val) =>
              updatePreferences({ trafficRouting: val as BrowserPreferences['trafficRouting'] })
            }
            options={[
              { value: 'direct', label: t.settings.browser.routingDirect },
              { value: 'socks5', label: t.settings.browser.routingSocks5 },
              { value: 'ssh', label: t.settings.browser.routingSsh },
            ]}
          />
        </div>
      </div>

      <BrowserAntiDetectCard onToast={onToast} />

      <BrowserHistoryModal
        isOpen={showHistoryModal}
        onClose={() => setShowHistoryModal(false)}
        title={t.settings.browser.historyTitle}
        onClear={() => {
          removePreference(PREFERENCE_KEYS.browserUrl);
          setShowHistoryModal(false);
          onToast?.(t.toasts.browserHistoryCleared);
        }}
      />
    </div>
  );
};
