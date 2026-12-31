import React from 'react';
import {
  Sliders,
  Palette,
  Terminal,
  HardDrive,
  Send,
  MousePointerClick,
  Mic,
} from 'lucide-react';
import { useI18n } from '../../i18n';

export type SettingsTabId =
  | 'general'
  | 'appearance'
  | 'terminal'
  | 'captures'
  | 'voice'
  | 'bridge'
  | 'control';

interface SettingsNavProps {
  activeTab: SettingsTabId;
  onSelectTab: (tab: SettingsTabId) => void;
  searchQuery?: string;
}

interface NavItemDef {
  id: SettingsTabId;
  label: string;
  icon: React.ReactNode;
  keywords: string[];
}

export const SettingsNav: React.FC<SettingsNavProps> = ({
  activeTab,
  onSelectTab,
  searchQuery = '',
}) => {
  const { t } = useI18n();

  const navItems: NavItemDef[] = [
    {
      id: 'general',
      label: t.settings.nav.general,
      icon: <Sliders className="w-4 h-4" />,
      keywords: ['general', 'общие', 'lang', 'язык', 'cwd', 'папка', 'logs', 'логи', 'tunnel', 'туннель'],
    },
    {
      id: 'appearance',
      label: t.settings.nav.appearance,
      icon: <Palette className="w-4 h-4" />,
      keywords: ['appearance', 'внешний', 'вид', 'theme', 'тема', 'color', 'цвет', 'font', 'шрифт', 'accent', 'акцент'],
    },
    {
      id: 'terminal',
      label: t.settings.nav.terminal,
      icon: <Terminal className="w-4 h-4" />,
      keywords: ['terminal', 'терминал', 'sound', 'звук', 'bell', 'колокол', 'аудио'],
    },
    {
      id: 'captures',
      label: t.settings.nav.captures,
      icon: <HardDrive className="w-4 h-4" />,
      keywords: ['captures', 'снимки', 'экрана', 'скриншоты', 'screen', 'очистка', 'storage', 'файлы'],
    },
    {
      id: 'voice',
      label: t.settings.nav.voice,
      icon: <Mic className="w-4 h-4" />,
      keywords: ['voice', 'голос', 'mic', 'микрофон', 'asr', 'tinyasr', 'транскрибация', 'диктовка', 'hotkey'],
    },
    {
      id: 'bridge',
      label: t.settings.nav.bridge,
      icon: <Send className="w-4 h-4" />,
      keywords: ['telegram', 'телеграм', 'тг', 'bot', 'бот', 'bridge', 'бридж', 'tunnel', 'туннель', 'vps', 'mind'],
    },
    {
      id: 'control',
      label: t.settings.nav.control,
      icon: <MousePointerClick className="w-4 h-4" />,
      keywords: ['control', 'управление', 'pc', 'пк', 'agent', 'агент', 'mcp', 'playwright', 'cdp', 'screen', 'экран', 'click', 'клик', 'mouse', 'мышь', 'apps', 'overlay'],
    },
  ];

  const q = searchQuery.toLowerCase().trim();
  const visibleItems = q
    ? navItems.filter(
        (item) =>
          item.label.toLowerCase().includes(q) ||
          item.keywords.some((kw) => kw.toLowerCase().includes(q))
      )
    : navItems;

  return (
    <nav className="flex flex-col gap-1 w-full">
      <div className="px-3 pt-1 pb-1.5 text-xs font-semibold text-veron-muted select-none">
        {t.settings.nav.personalSettings || 'Персональные настройки'}
      </div>

      {visibleItems.length === 0 ? (
        <div className="px-3 py-4 text-xs text-veron-muted text-center select-none">
          {t.common?.search ? `${t.common.search}: 0` : 'Ничего не найдено'}
        </div>
      ) : (
        visibleItems.map((item) => {
          const isActive = activeTab === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => onSelectTab(item.id)}
              className={`w-full flex items-center gap-3 px-3 py-2 rounded-xl text-xs font-medium transition-all duration-150 press-scale text-left ${
                isActive
                  ? 'bg-veron-controlHover text-veron-text font-semibold shadow-sm'
                  : 'text-veron-muted hover:text-veron-text hover:bg-veron-control'
              }`}
            >
              <span
                className={`shrink-0 transition-colors ${
                  isActive ? 'text-accent' : 'text-veron-muted'
                }`}
              >
                {item.icon}
              </span>
              <span className="truncate">{item.label}</span>
            </button>
          );
        })
      )}
    </nav>
  );
};
