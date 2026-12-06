import React from 'react';
import { Minus, Square, X } from 'lucide-react';
import { useI18n } from '../../i18n';

export type WindowControlCommand = 'drag' | 'minimize' | 'toggle_maximize' | 'close';

export function hasNativeWindowControls(): boolean {
  return (
    typeof window !== 'undefined' &&
    typeof (window as Window & { ipc?: { postMessage?: (msg: string) => void } }).ipc?.postMessage === 'function'
  );
}

export function postWindowCommand(command: WindowControlCommand): void {
  const ipc = (window as Window & { ipc?: { postMessage?: (msg: string) => void } }).ipc;
  ipc?.postMessage?.(`window:${command}`);
}

export const WindowDragArea: React.FC<{ className?: string }> = ({ className = 'flex-1 h-full min-w-6' }) => {
  const nativeControls = hasNativeWindowControls();
  return (
    <div
      className={className}
      onMouseDown={
        nativeControls
          ? (e) => {
              if (e.button === 0) postWindowCommand('drag');
            }
          : undefined
      }
      onDoubleClick={nativeControls ? () => postWindowCommand('toggle_maximize') : undefined}
    />
  );
};

export const WindowControls: React.FC<{ showDivider?: boolean }> = ({ showDivider = true }) => {
  const { t } = useI18n();
  if (!hasNativeWindowControls()) return null;

  return (
    <div
      className={`flex items-center gap-0.5 shrink-0 ${
        showDivider ? 'pl-1.5 ml-1 border-l border-veron-border' : ''
      }`}
    >
      <button
        type="button"
        onClick={() => postWindowCommand('minimize')}
        title={t.topbar.minimizeWindow}
        aria-label={t.topbar.minimizeWindow}
        className="w-7 h-7 rounded-lg flex items-center justify-center text-veron-muted hover:text-veron-text hover:bg-veron-control transition-colors"
      >
        <Minus className="w-3.5 h-3.5" />
      </button>
      <button
        type="button"
        onClick={() => postWindowCommand('toggle_maximize')}
        title={t.topbar.maximizeWindow}
        aria-label={t.topbar.maximizeWindow}
        className="w-7 h-7 rounded-lg flex items-center justify-center text-veron-muted hover:text-veron-text hover:bg-veron-control transition-colors"
      >
        <Square className="w-3 h-3" />
      </button>
      <button
        type="button"
        onClick={() => postWindowCommand('close')}
        title={t.topbar.closeWindow}
        aria-label={t.topbar.closeWindow}
        className="w-7 h-7 rounded-lg flex items-center justify-center text-veron-muted hover:text-white hover:bg-red-500/80 transition-colors"
      >
        <X className="w-3.5 h-3.5" />
      </button>
    </div>
  );
};
