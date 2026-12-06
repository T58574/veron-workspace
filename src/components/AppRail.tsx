import React from 'react';
import {
  Home,
  Settings,
  Globe,
  Image as ImageIcon,
  Smartphone,
  FileCode2,
} from 'lucide-react';

export type AppView = 'terminals' | 'settings' | 'captures' | 'configs';

export interface AppRailProps {
  activeView: AppView;
  onSelectView: (view: AppView) => void;
  isBrowserOpen: boolean;
  onToggleBrowser: () => void;
  isRemoteModalOpen: boolean;
  onToggleRemoteModal: () => void;
}

interface RailButtonProps {
  title: string;
  active: boolean;
  onClick: () => void;
  children: React.ReactNode;
}

const RailButton: React.FC<RailButtonProps> = ({ title, active, onClick, children }) => (
  <button
    type="button"
    onClick={onClick}
    title={title}
    aria-label={title}
    aria-pressed={active}
    className={`w-9 h-9 rounded-2xl flex items-center justify-center transition-all press-scale ${
      active
        ? 'bg-veron-controlHover text-accent shadow-sm'
        : 'text-veron-muted hover:text-veron-text hover:bg-veron-control'
    }`}
  >
    {children}
  </button>
);

export const AppRail: React.FC<AppRailProps> = ({
  activeView,
  onSelectView,
  isBrowserOpen,
  onToggleBrowser,
  isRemoteModalOpen,
  onToggleRemoteModal,
}) => {
  return (
    <aside className="w-[52px] h-full flex flex-col items-center justify-between py-3 border-r border-veron-border bg-veron-sidebar shrink-0 z-30 select-none">
      {/* Top Group: Main Workspace Views */}
      <div className="flex flex-col items-center gap-2">
        {/* 1. Главная (Сессии и терминалы) */}
        <RailButton
          title="Главная: терминалы и воркспейсы (Ctrl+`)"
          active={activeView === 'terminals'}
          onClick={() => onSelectView('terminals')}
        >
          <Home className="w-[19px] h-[19px] stroke-[1.85]" />
        </RailButton>

        {/* 2. Изображения (.veron/captures галерея) */}
        <RailButton
          title="Галерея снимков экрана (.veron/captures)"
          active={activeView === 'captures'}
          onClick={() => onSelectView(activeView === 'captures' ? 'terminals' : 'captures')}
        >
          <ImageIcon className="w-[19px] h-[19px] stroke-[1.85]" />
        </RailButton>

        {/* 3. Именованные конфиги и редактор */}
        <RailButton
          title="Конфиги и встроенный редактор"
          active={activeView === 'configs'}
          onClick={() => onSelectView(activeView === 'configs' ? 'terminals' : 'configs')}
        >
          <FileCode2 className="w-[19px] h-[19px] stroke-[1.85]" />
        </RailButton>
      </div>

      {/* Bottom Group: Tools & Settings */}
      <div className="flex flex-col items-center gap-2">
        {/* Встроенный браузер */}
        <RailButton
          title="Встроенный браузер (Ctrl+Shift+B)"
          active={isBrowserOpen}
          onClick={onToggleBrowser}
        >
          <Globe className="w-[19px] h-[19px] stroke-[1.85]" />
        </RailButton>

        {/* Мобильный пульт (Wi-Fi LAN) */}
        <RailButton
          title="Мобильный доступ по Wi-Fi (QR-код)"
          active={isRemoteModalOpen}
          onClick={onToggleRemoteModal}
        >
          <Smartphone className="w-[19px] h-[19px] stroke-[1.85]" />
        </RailButton>

        <div className="w-5 h-[1px] bg-veron-borderSubtle my-0.5" />

        {/* Настройки */}
        <RailButton
          title="Настройки (Esc)"
          active={activeView === 'settings'}
          onClick={() => onSelectView(activeView === 'settings' ? 'terminals' : 'settings')}
        >
          <Settings className="w-[19px] h-[19px] stroke-[1.85]" />
        </RailButton>
      </div>
    </aside>
  );
};
