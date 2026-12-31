import React, { useState } from 'react';
import { Volume2, VolumeX, Play, Zap } from 'lucide-react';
import { SettingCard } from '../ui/SettingCard';
import { SettingRow } from '../ui/SettingRow';
import { SettingToggle } from '../ui/SettingToggle';
import {
  loadLocalEchoMode,
  saveLocalEchoMode,
  LocalEchoMode,
} from '../../../services/preferences';
import {
  isSoundEnabled,
  setSoundEnabled,
  getSoundVolume,
  setSoundVolume,
  isStatusSoundEnabled,
  setStatusSoundEnabled,
  testStatusSound,
  SoundStatus,
} from '../../../services/sound';
import { useI18n } from '../../../i18n';

interface SoundEventItem {
  id: SoundStatus;
  label: string;
  description: string;
}

export const TerminalSection: React.FC = () => {
  const { t } = useI18n();
  const [soundActive, setSoundActive] = useState(isSoundEnabled());
  const [volume, setVolume] = useState(getSoundVolume());
  const [localEchoMode, setLocalEchoMode] = useState<LocalEchoMode>(() => loadLocalEchoMode());
  const [eventStates, setEventStates] = useState<Record<SoundStatus, boolean>>({
    success: isStatusSoundEnabled('success'),
    error: isStatusSoundEnabled('error'),
    prompt: isStatusSoundEnabled('prompt'),
    bell: isStatusSoundEnabled('bell'),
  });

  const handleToggleSound = (enabled: boolean) => {
    setSoundActive(enabled);
    setSoundEnabled(enabled);
  };

  const handleVolumeChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const val = parseFloat(e.target.value);
    setVolume(val);
    setSoundVolume(val);
  };

  const handleToggleEvent = (status: SoundStatus, enabled: boolean) => {
    setEventStates((prev) => ({ ...prev, [status]: enabled }));
    setStatusSoundEnabled(status, enabled);
  };

  const soundEvents: SoundEventItem[] = [
    {
      id: 'success',
      label: t.settings.terminal.soundSuccess,
      description: t.settings.terminal.soundSuccessDesc,
    },
    {
      id: 'error',
      label: t.settings.terminal.soundError,
      description: t.settings.terminal.soundErrorDesc,
    },
    {
      id: 'prompt',
      label: t.settings.terminal.soundPrompt,
      description: t.settings.terminal.soundPromptDesc,
    },
    {
      id: 'bell',
      label: t.settings.terminal.soundBell,
      description: t.settings.terminal.soundBellDesc,
    },
  ];

  const handleLocalEchoChange = (mode: LocalEchoMode) => {
    setLocalEchoMode(mode);
    saveLocalEchoMode(mode);
  };

  return (
    <div className="flex flex-col gap-4 animate-fade-in">
      <SettingCard
        icon={<Zap className="w-4 h-4" />}
        title={t.settings.terminal.localEchoTitle}
      >
        <SettingRow
          label={t.settings.terminal.localEchoLabel}
          description={t.settings.terminal.localEchoDesc}
        >
          <div className="inline-flex rounded-xl bg-veron-control p-1 border border-veron-borderSubtle">
            {(['auto', 'always', 'off'] as LocalEchoMode[]).map((mode) => {
              const active = localEchoMode === mode;
              const label =
                mode === 'auto'
                  ? t.settings.terminal.localEchoAuto
                  : mode === 'always'
                    ? t.settings.terminal.localEchoAlways
                    : t.settings.terminal.localEchoOff;
              return (
                <button
                  key={mode}
                  type="button"
                  onClick={() => handleLocalEchoChange(mode)}
                  className={`px-2.5 py-1 rounded-lg text-xs font-medium transition-colors press-scale cursor-pointer ${
                    active
                      ? 'bg-accent text-accent-fg shadow-sm'
                      : 'text-veron-muted hover:text-veron-text'
                  }`}
                >
                  {label}
                </button>
              );
            })}
          </div>
        </SettingRow>
      </SettingCard>

      <SettingCard
        icon={<Volume2 className="w-4 h-4" />}
        title={t.settings.terminal.soundTitle}
      >
        <SettingRow
          label={t.settings.terminal.soundMasterLabel}
          description={t.settings.terminal.soundMasterDesc}
        >
          <SettingToggle checked={soundActive} onChange={handleToggleSound} />
        </SettingRow>

        {soundActive && (
          <>
            <SettingRow
              label={t.settings.terminal.soundVolume}
              description={`${Math.round(volume * 100)}%`}
            >
              <div className="flex items-center gap-3 w-48">
                <VolumeX className="w-3.5 h-3.5 text-veron-muted shrink-0" />
                <input
                  type="range"
                  min="0"
                  max="1"
                  step="0.05"
                  value={volume}
                  onChange={handleVolumeChange}
                  className="w-full accent-accent cursor-pointer"
                />
                <Volume2 className="w-3.5 h-3.5 text-accent shrink-0" />
              </div>
            </SettingRow>

            <div className="pt-2 pb-1 border-t border-veron-borderSubtle">
              <div className="text-[11px] font-medium tracking-wide uppercase text-veron-muted mb-1">
                {t.settings.terminal.soundEvents}
              </div>
            </div>

            {soundEvents.map((item) => (
              <SettingRow
                key={item.id}
                label={item.label}
                description={item.description}
              >
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => testStatusSound(item.id)}
                    title={t.settings.terminal.testSound}
                    className="flex items-center gap-1.5 px-2.5 py-1 rounded-md bg-veron-elevated border border-veron-border hover:border-accent text-veron-text text-xs font-medium transition-all press-scale cursor-pointer"
                  >
                    <Play className="w-2.5 h-2.5 text-accent fill-accent" />
                    <span>{t.settings.terminal.testSound}</span>
                  </button>
                  <SettingToggle
                    checked={eventStates[item.id]}
                    onChange={(val) => handleToggleEvent(item.id, val)}
                  />
                </div>
              </SettingRow>
            ))}
          </>
        )}
      </SettingCard>
    </div>
  );
};
