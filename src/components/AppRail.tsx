import React from 'react';
import {
  Home,
  Settings,
  Image as ImageIcon,
  Smartphone,
  FileCode2,
} from 'lucide-react';

export type AppView = 'terminals' | 'settings' | 'captures' | 'configs';

export interface AppRailProps {
  activeView: AppView;
  onSelectView: (view: AppView) => void;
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
  isRemoteModalOpen,
  onToggleRemoteModal,
}) => {
  return (
    <aside className="w-[52px] h-full flex flex-col items-center justify-between py-3 border-r border-veron-border bg-veron-sidebar shrink-0 z-30 select-none">
      {/* Top Group: Main Views */}
      <div className="flex flex-col items-center gap-2">
        <RailButton
          title="Терминалы"
          active={activeView === 'terminals'}
          onClick={() => onSelectView('terminals')}
        >
          <Home className="w-[19px] h-[19px] stroke-[1.85]" />
        </RailButton>

        <RailButton
          title="Галерея снимков экрана (.veron/captures)"
          active={activeView === 'captures'}
          onClick={() => onSelectView(activeView === 'captures' ? 'terminals' : 'captures')}
        >
          <ImageIcon className="w-[19px] h-[19px] stroke-[1.85]" />
        </RailButton>

        <RailButton
          title="Конфиги и редактор"
          active={activeView === 'configs'}
          onClick={() => onSelectView(activeView === 'configs' ? 'terminals' : 'configs')}
        >
          <FileCode2 className="w-[19px] h-[19px] stroke-[1.85]" />
        </RailButton>
      </div>

      {/* Bottom Group: Phone Remote & Settings */}
      <div className="flex flex-col items-center gap-2">
        <RailButton
          title="Доступ с телефона (Wi-Fi QR)"
          active={isRemoteModalOpen}
          onClick={onToggleRemoteModal}
        >
          <Smartphone className="w-[19px] h-[19px] stroke-[1.85]" />
        </RailButton>

        <div className="w-5 h-[1px] bg-veron-borderSubtle my-0.5" />

        <RailButton
          title="Настройки"
          active={activeView === 'settings'}
          onClick={() => onSelectView(activeView === 'settings' ? 'terminals' : 'settings')}
        >
          <Settings className="w-[19px] h-[19px] stroke-[1.85]" />
        </RailButton>
      </div>
    </aside>
  );
};
