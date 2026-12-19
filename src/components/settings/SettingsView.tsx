import React, { useState, useEffect } from 'react';
import { SettingsNav, SettingsTabId } from './SettingsNav';
import { GeneralSection } from './sections/GeneralSection';
import { AppearanceSection } from './sections/AppearanceSection';
import { TerminalSection } from './sections/TerminalSection';
import { CapturesSection } from './sections/CapturesSection';
import { ShortcutsSection } from './sections/ShortcutsSection';
import { BrowserSection } from './sections/BrowserSection';
import { BridgeSection } from './sections/BridgeSection';
import { ControlSection } from './sections/ControlSection';
import { CapturesInfo, CapturePathFormat, SystemInfo, VeronSettings } from '../../types';
import { VeronTheme, ThemeSettings, SavedCustomTheme } from '../../services/theme';
import { PREFERENCE_KEYS, readString, writeString } from '../../services/preferences';
import { VeronLogo } from '../VeronLogo';
import { useI18n } from '../../i18n';
import { SidePanel } from '../ui/SidePanel';
import { SearchField } from '../ui/SearchField';
import { BackButton } from '../ui/BackButton';
import { WindowControls, WindowDragArea } from '../ui/WindowControls';

export interface SettingsViewProps {
  onBackToTerminal: () => void;
  activeTheme?: VeronTheme;
  themeSettings?: ThemeSettings;
  onSelectTheme?: (themeId: string) => void;
  onSaveCustomTheme?: (theme: Omit<SavedCustomTheme, 'id'> & { id?: string }) => void;
  onDeleteCustomTheme?: (themeId: string) => void;
  onSetFontSize?: (fontSize: number) => void;
  onSetLineHeight?: (lineHeight: number) => void;
  onResetTypography?: () => void;
  capturesInfo: CapturesInfo | null;
  onClearCaptures: () => void;
  onCleanupCaptures?: (olderThanDays?: number, maxTotalMb?: number) => Promise<void>;
  onOpenCapturesFolder: () => void;
  onOpenGallery?: () => void;
  onClearVpsCaptures?: () => Promise<void>;
  capturePathFormat?: CapturePathFormat;
  onSetCapturePathFormat?: (format: CapturePathFormat) => void;
  defaultCwd?: string;
  onSaveDefaultCwd?: (newCwd: string) => Promise<void>;
  systemInfo?: SystemInfo | null;
  appSettings?: VeronSettings;
  onUpdateSettings?: (patch: Partial<VeronSettings>) => Promise<void>;
  onToast?: (message: string) => void;
  initialTab?: SettingsTabId | null;
  initialBridgeServerId?: string | null;
  onOpenConfigs?: () => void;
}

const VALID_TABS = new Set<SettingsTabId>([
  'general',
  'appearance',
  'terminal',
  'captures',
  'shortcuts',
  'browser',
  'bridge',
  'control',
]);

const SEARCH_KEYWORD_MAP: { tab: SettingsTabId; terms: string[] }[] = [
  { tab: 'general', terms: ['lang', 'язык', 'cwd', 'папк'] },
  { tab: 'appearance', terms: ['theme', 'тем', 'color', 'цвет', 'font', 'шрифт', 'accent'] },
  { tab: 'terminal', terms: ['sound', 'звук', 'bell', 'колокол', 'аудио'] },
  { tab: 'captures', terms: ['captur', 'screen', 'скрин', 'сним', 'clean', 'очист'] },
  { tab: 'shortcuts', terms: ['short', 'key', 'клавиш', 'горяч', 'alt', 'ctrl'] },
  { tab: 'browser', terms: ['browser', 'браузер', 'url', 'ссылк', 'веб', 'web', 'socks', 'proxy', 'прокси', 'cookie', 'кэш'] },
  { tab: 'bridge', terms: ['telegram', 'телеграм', 'тг', 'bot', 'бот', 'bridge', 'бридж', 'tunnel', 'туннель', 'vps', 'groq', 'mind'] },
  { tab: 'control', terms: ['control', 'управлен', 'mcp', 'playwright', 'cdp', 'клик', 'мышь', 'agent', 'агент'] },
];

const SectionHeader: React.FC<{ title: string; subtitle?: string }> = ({ title, subtitle }) => (
  <div>
    <h2 className="text-2xl font-bold tracking-tight text-veron-text mb-1">{title}</h2>
    {subtitle && <p className="text-sm text-veron-muted">{subtitle}</p>}
  </div>
);

export const SettingsView: React.FC<SettingsViewProps> = ({
  onBackToTerminal,
  activeTheme,
  themeSettings,
  onSelectTheme,
  onSaveCustomTheme,
  onDeleteCustomTheme,
  onSetFontSize,
  onSetLineHeight,
  onResetTypography,
  capturesInfo,
  onClearCaptures,
  onCleanupCaptures,
  onOpenCapturesFolder,
  onOpenGallery,
  onClearVpsCaptures,
  capturePathFormat = 'absolute',
  onSetCapturePathFormat,
  defaultCwd,
  onSaveDefaultCwd,
  systemInfo,
  appSettings,
  onUpdateSettings,
  onToast,
  initialTab,
  initialBridgeServerId,
  onOpenConfigs,
}) => {
  const { t } = useI18n();
  const [activeTab, setActiveTab] = useState<SettingsTabId>(() => {
    if (initialTab && VALID_TABS.has(initialTab)) return initialTab;
    const saved = readString(PREFERENCE_KEYS.settingsTab) as SettingsTabId;
    if (saved && VALID_TABS.has(saved)) return saved;
    return 'general';
  });

  useEffect(() => {
    if (initialTab && VALID_TABS.has(initialTab)) {
      writeString(PREFERENCE_KEYS.settingsTab, initialTab);
    }
  }, [initialTab]);

  const [searchQuery, setSearchQuery] = useState('');

  const handleSearchChange = (value: string) => {
    setSearchQuery(value);
    const q = value.toLowerCase().trim();
    if (!q) return;
    const match = SEARCH_KEYWORD_MAP.find((m) => m.terms.some((term) => q.includes(term)));
    if (match) setActiveTab(match.tab);
  };

  const handleSelectTab = (tab: SettingsTabId) => {
    setActiveTab(tab);
    writeString(PREFERENCE_KEYS.settingsTab, tab);
  };

  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        onBackToTerminal();
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [onBackToTerminal]);

  return (
    <div className="flex-1 flex flex-col h-full w-full bg-veron-bg text-veron-text overflow-hidden select-none animate-fade-in">
      {/* Shared Top Bar matching main workspace chrome: draggable titlebar + native window controls */}
      <header className="h-10 px-3 flex items-center justify-between border-b border-veron-border bg-veron-sidebar text-veron-text select-none z-20 w-full shrink-0">
        <div className="flex items-center gap-2.5 min-w-0">
          <BackButton onClick={onBackToTerminal} label={t.topbar.backToTerminals} />
          <div className="w-px h-4 bg-veron-border shrink-0" />
          <h1 className="text-xs font-semibold text-veron-text tracking-tight truncate">
            {t.topbar.settings}
          </h1>
        </div>

        <WindowDragArea />

        <WindowControls showDivider={false} />
      </header>

      <div className="flex-1 flex min-h-0 overflow-hidden">
        {/* Left Column: Sidebar with Search and Category Nav */}
        <SidePanel
          search={
            <SearchField
              value={searchQuery}
              onChange={handleSearchChange}
              placeholder={t.common.search}
            />
          }
          footer={
            <div className="flex items-center justify-between text-[11px] text-veron-muted font-mono">
              <div className="flex items-center gap-1.5">
                <VeronLogo className="w-3.5 h-3.5 opacity-60" fill="currentColor" />
                <span className="font-semibold tracking-wider uppercase text-veron-muted">Veron</span>
              </div>
              <span className="text-veron-faint text-[10px]">Desktop</span>
            </div>
          }
        >
          <div className="p-2">
            <SettingsNav
              activeTab={activeTab}
              onSelectTab={handleSelectTab}
              searchQuery={searchQuery}
            />
          </div>
        </SidePanel>

        {/* Right Column: Main Content Area */}
        <div className="flex-1 flex flex-col min-w-0 min-h-0 bg-veron-bg overflow-hidden">
          <main className="flex-1 p-6 md:p-10 overflow-y-auto custom-scrollbar">
            <div className="max-w-3xl mx-auto pb-16">
            {activeTab === 'general' && (
              <div className="space-y-6">
                <SectionHeader title={t.settings.nav.general} subtitle={t.settings.general.languageDesc} />
                <GeneralSection
                  defaultCwd={defaultCwd}
                  onSaveDefaultCwd={onSaveDefaultCwd}
                  capturePathFormat={capturePathFormat}
                  onSetCapturePathFormat={onSetCapturePathFormat}
                  systemInfo={systemInfo}
                  appSettings={appSettings}
                  onUpdateSettings={onUpdateSettings}
                  onToast={onToast}
                />
              </div>
            )}

            {activeTab === 'appearance' && (
              <div className="space-y-6">
                <SectionHeader title={t.settings.nav.appearance} subtitle={t.settings.appearance.modeDesc} />
                <AppearanceSection
                  activeTheme={activeTheme}
                  themeSettings={themeSettings}
                  onSelectTheme={onSelectTheme}
                  onSaveCustomTheme={onSaveCustomTheme}
                  onDeleteCustomTheme={onDeleteCustomTheme}
                  onSetFontSize={onSetFontSize}
                  onSetLineHeight={onSetLineHeight}
                  onResetTypography={onResetTypography}
                />
              </div>
            )}

            {activeTab === 'terminal' && (
              <div className="space-y-6">
                <SectionHeader title={t.settings.nav.terminal} subtitle={t.settings.terminal.soundDesc} />
                <TerminalSection />
              </div>
            )}

            {activeTab === 'captures' && (
              <div className="space-y-6">
                <SectionHeader title={t.settings.nav.captures} subtitle={t.settings.captures.statsDesc} />
                <CapturesSection
                  capturesInfo={capturesInfo}
                  appSettings={appSettings}
                  onUpdateSettings={onUpdateSettings}
                  onClearCaptures={onClearCaptures}
                  onCleanupCaptures={onCleanupCaptures}
                  onOpenCapturesFolder={onOpenCapturesFolder}
                  onOpenGallery={onOpenGallery}
                  onClearVpsCaptures={onClearVpsCaptures}
                  onToast={onToast}
                />
              </div>
            )}

            {activeTab === 'shortcuts' && (
              <div className="space-y-6">
                <SectionHeader title={t.settings.nav.shortcuts} subtitle={t.settings.shortcuts.desc} />
                <ShortcutsSection />
              </div>
            )}

            {activeTab === 'browser' && <BrowserSection onToast={onToast} />}

            {activeTab === 'bridge' && (
              <div className="space-y-6">
                <SectionHeader title={t.settings.bridge.title} subtitle={t.settings.bridge.subtitle} />
                <BridgeSection
                  initialServerId={initialBridgeServerId}
                  onOpenConfigs={onOpenConfigs}
                  onToast={onToast}
                />
              </div>
            )}

            {activeTab === 'control' && (
              <div className="space-y-6">
                <SectionHeader title={t.settings.control.title} subtitle={t.settings.control.subtitle} />
                <ControlSection onToast={onToast} />
              </div>
            )}
            </div>
          </main>
        </div>
      </div>
    </div>
  );
};
