import React, { useState } from 'react';
import { Check, Save } from 'lucide-react';
import { SettingRow } from '../ui/SettingRow';
import { CapturePathFormat } from '../../../types';
import { useI18n } from '../../../i18n';

interface GeneralSectionProps {
  defaultCwd?: string;
  onSaveDefaultCwd?: (newCwd: string) => Promise<void>;
  capturePathFormat: CapturePathFormat;
  onSetCapturePathFormat?: (format: CapturePathFormat) => void;
}

export const GeneralSection: React.FC<GeneralSectionProps> = ({
  defaultCwd = '',
  onSaveDefaultCwd,
  capturePathFormat,
  onSetCapturePathFormat,
}) => {
  const { t, language, setLanguage } = useI18n();
  const [cwdDraft, setCwdDraft] = useState<string | null>(null);
  const cwdInput = cwdDraft ?? defaultCwd;
  const [isSavingCwd, setIsSavingCwd] = useState(false);
  const [cwdSaved, setCwdSaved] = useState(false);

  const handleSaveCwd = async () => {
    const val = cwdInput.trim();
    if (!val || !onSaveDefaultCwd) return;
    setIsSavingCwd(true);
    try {
      await onSaveDefaultCwd(val);
      setCwdDraft(null);
      setCwdSaved(true);
      setTimeout(() => setCwdSaved(false), 2000);
    } finally {
      setIsSavingCwd(false);
    }
  };

  return (
    <div className="flex flex-col gap-6 animate-fade-in">
      {/* 1. Рабочая среда и локализация */}
      <div>
        <div className="text-xs font-semibold uppercase tracking-wider text-veron-muted mb-2 px-1">
          {language === 'ru' ? 'Рабочая среда и локализация' : 'Workspace & Localization'}
        </div>
        <div className="rounded-2xl bg-veron-card border border-veron-border px-4 sm:px-5 divide-y divide-veron-borderSubtle shadow-sm">
          {/* Язык интерфейса */}
          <SettingRow
            label={t.settings.general.languageTitle}
            description={t.settings.general.languageDesc}
          >
            <div className="inline-flex rounded-xl p-0.5 bg-veron-elevated border border-veron-borderSubtle">
              <button
                type="button"
                onClick={() => setLanguage('en')}
                className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-medium transition-all ${
                  language === 'en'
                    ? 'bg-accent text-accent-fg font-semibold shadow-sm'
                    : 'text-veron-muted hover:text-veron-text'
                }`}
              >
                <span className="font-mono text-[10px] uppercase font-bold tracking-wider opacity-80">EN</span>
                <span>English</span>
              </button>
              <button
                type="button"
                onClick={() => setLanguage('ru')}
                className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-medium transition-all ${
                  language === 'ru'
                    ? 'bg-accent text-accent-fg font-semibold shadow-sm'
                    : 'text-veron-muted hover:text-veron-text'
                }`}
              >
                <span className="font-mono text-[10px] uppercase font-bold tracking-wider opacity-80">RU</span>
                <span>Русский</span>
              </button>
            </div>
          </SettingRow>

          {/* Рабочая папка по умолчанию */}
          <SettingRow
            label={t.settings.general.defaultCwdTitle}
            description={t.settings.general.defaultCwdDesc}
          >
            <div className="flex items-center gap-2 w-full sm:w-80">
              <input
                type="text"
                value={cwdInput}
                onChange={(e) => setCwdDraft(e.target.value)}
                placeholder={t.settings.general.defaultCwdPlaceholder}
                className="flex-1 px-3 py-1.5 rounded-xl bg-veron-elevated border border-veron-border text-veron-text text-xs focus:outline-none focus:border-accent font-mono transition-colors"
              />
              <button
                type="button"
                onClick={handleSaveCwd}
                disabled={isSavingCwd || !cwdInput.trim() || cwdInput === defaultCwd}
                className="flex items-center gap-1.5 px-3 py-1.5 rounded-xl bg-accent hover:bg-accent-hover text-accent-fg text-xs font-semibold shadow-sm transition-all disabled:opacity-40 disabled:cursor-not-allowed press-scale shrink-0"
              >
                {cwdSaved ? (
                  <>
                    <Check className="w-3.5 h-3.5 stroke-[2.5]" />
                    <span>{t.common.saved || 'Saved'}</span>
                  </>
                ) : (
                  <>
                    <Save className="w-3.5 h-3.5" />
                    <span>{t.settings.general.saveCwd}</span>
                  </>
                )}
              </button>
            </div>
          </SettingRow>
        </div>
      </div>

      {/* 2. Снимки экрана и буфер */}
      <div>
        <div className="text-xs font-semibold uppercase tracking-wider text-veron-muted mb-2 px-1">
          {language === 'ru' ? 'Снимки экрана и буфер' : 'Captures & Clipboard'}
        </div>
        <div className="rounded-2xl bg-veron-card border border-veron-border p-4 sm:p-5 shadow-sm">
          <div className="text-sm font-medium text-veron-text mb-1">
            {t.settings.general.captureFormatTitle}
          </div>
          <div className="text-xs text-veron-muted mb-3 leading-relaxed">
            {t.settings.general.captureFormatDesc}
          </div>
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
            {[
              { format: 'absolute' as CapturePathFormat, label: t.settings.general.formatAbsolute, example: 'C:/.../shot.png' },
              { format: 'relative' as CapturePathFormat, label: t.settings.general.formatRelative, example: '.veron/.../shot.png' },
              { format: 'markdown' as CapturePathFormat, label: t.settings.general.formatMarkdown, example: '![alt](path)' },
            ].map(({ format, label, example }) => {
              const isSelected = capturePathFormat === format;
              return (
                <button
                  key={format}
                  type="button"
                  onClick={() => onSetCapturePathFormat?.(format)}
                  className={`p-3 rounded-xl border text-left transition-all duration-150 press-scale ${
                    isSelected
                      ? 'bg-accent/10 border-accent text-veron-text shadow-sm'
                      : 'bg-veron-elevated border-veron-border text-veron-muted hover:border-veron-borderHover hover:text-veron-text'
                  }`}
                >
                  <div className="flex items-center justify-between mb-1">
                    <span className="text-xs font-semibold capitalize text-veron-text">{format}</span>
                    {isSelected && <Check className="w-3.5 h-3.5 text-accent" />}
                  </div>
                  <div className="text-[10px] text-veron-muted line-clamp-2 leading-relaxed">{label}</div>
                  <div className="mt-2 text-[10px] font-mono text-accent/80 truncate">{example}</div>
                </button>
              );
            })}
          </div>
        </div>
      </div>
    </div>
  );
};
