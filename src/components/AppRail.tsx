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
    className={`relative w-9 h-9 rounded-xl flex items-center justify-center transition-all duration-150 press-scale cursor-pointer ${
      active
        ? 'bg-accent/12 text-accent'
        : 'text-veron-faint hover:text-veron-text hover:bg-veron-control'
    }`}
  >
    {active && (
      <span
        aria-hidden="true"
        className="absolute -left-1.5 top-2 bottom-2 w-0.5 rounded-r-full bg-accent"
      />
    )}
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
    <aside className="w-12 h-full flex flex-col items-center justify-between py-2.5 border-r border-veron-borderSubtle bg-veron-sidebar shrink-0 z-30 select-none">
      {/* Top Group: Main Views */}
      <div className="flex flex-col items-center gap-1.5">
        <RailButton
          title="Терминалы"
          active={activeView === 'terminals'}
          onClick={() => onSelectView('terminals')}
        >
          <Home className="w-[18px] h-[18px] stroke-[1.75]" />
        </RailButton>

        <RailButton
          title="Галерея снимков экрана (.veron/captures)"
          active={activeView === 'captures'}
          onClick={() => onSelectView(activeView === 'captures' ? 'terminals' : 'captures')}
        >
          <ImageIcon className="w-[18px] h-[18px] stroke-[1.75]" />
        </RailButton>

        <RailButton
          title="Конфиги и редактор"
          active={activeView === 'configs'}
          onClick={() => onSelectView(activeView === 'configs' ? 'terminals' : 'configs')}
        >
          <FileCode2 className="w-[18px] h-[18px] stroke-[1.75]" />
        </RailButton>
      </div>

      {/* Bottom Group: Phone Remote & Settings */}
      <div className="flex flex-col items-center gap-1.5">
        <RailButton
          title="Доступ с телефона (Wi-Fi QR)"
          active={isRemoteModalOpen}
          onClick={onToggleRemoteModal}
        >
          <Smartphone className="w-[18px] h-[18px] stroke-[1.75]" />
        </RailButton>

        <div className="w-4 h-px bg-veron-borderSubtle my-0.5" />

        <RailButton
          title="Настройки"
          active={activeView === 'settings'}
          onClick={() => onSelectView(activeView === 'settings' ? 'terminals' : 'settings')}
        >
          <Settings className="w-[18px] h-[18px] stroke-[1.75]" />
        </RailButton>
      </div>
    </aside>
  );
};
