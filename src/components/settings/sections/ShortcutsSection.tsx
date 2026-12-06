import React from 'react';
import { Keyboard } from 'lucide-react';
import { SettingCard } from '../ui/SettingCard';
import { useI18n } from '../../../i18n';

export const ShortcutsSection: React.FC = () => {
  const { t } = useI18n();

  const shortcuts = [
    { label: t.settings.shortcuts.newSession, keys: ['Ctrl', 'Shift', 'T'] },
    { label: t.settings.shortcuts.closeSession, keys: ['Ctrl', 'Shift', 'W'] },
    { label: t.settings.shortcuts.switchPane, keys: ['Alt', '1..6'] },
    { label: t.settings.shortcuts.maximizePane, keys: ['Ctrl', 'Shift', 'M'] },
    { label: t.settings.shortcuts.searchBuffer, keys: ['Ctrl', 'F'] },
    { label: t.settings.shortcuts.openSettings, keys: ['Ctrl', ','] },
    { label: t.settings.shortcuts.phoneRemote, keys: ['Ctrl', 'Shift', 'R'] },
    { label: t.settings.shortcuts.pasteImage, keys: ['Ctrl', 'V'] },
  ];

  return (
    <div className="flex flex-col gap-4 animate-fade-in">
      <SettingCard
        icon={<Keyboard className="w-4 h-4" />}
        title={t.settings.shortcuts.title}
        description={t.settings.shortcuts.desc}
      >
        <div className="divide-y divide-veron-borderSubtle">
          {shortcuts.map((sc) => (
            <div
              key={sc.label}
              className="flex items-center justify-between py-2.5 text-xs"
            >
              <span className="text-veron-text font-medium">{sc.label}</span>
              <div className="flex items-center gap-1">
                {sc.keys.map((k) => (
                  <kbd
                    key={k}
                    className="px-2 py-0.5 rounded bg-veron-elevated border border-veron-border text-[11px] font-mono text-accent shadow-sm"
                  >
                    {k}
                  </kbd>
                ))}
              </div>
            </div>
          ))}
        </div>
      </SettingCard>
    </div>
  );
};
