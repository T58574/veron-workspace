import React from 'react';
import { Download, Maximize2, Minimize2, Play, Plus, RefreshCw, X } from 'lucide-react';
import { SessionInfo } from '../../types';
import { VeronStatusIndicator, IndicatorStatus } from '../VeronStatusIndicator';
import { useI18n } from '../../i18n';

interface TerminalHeaderProps {
  isActive: boolean;
  slotIndex?: number;
  session: SessionInfo;
  onStartDrag?: (slotIdx: number, session: SessionInfo, e: React.PointerEvent) => void;
  sessionStatus: IndicatorStatus;
  isStatusFading: boolean;
  onDismissStatus: () => void;
  isEditingName: boolean;
  setIsEditingName: (val: boolean) => void;
  newName: string;
  setNewName: (val: string) => void;
  onRename?: (newName: string) => void;
  displayedProcess: string | null;
  currentCwd: string;
  isAntigravity?: boolean;
  isAwaitingInput: boolean;
  onReconnect?: () => void;
  restoredCommand?: string | null;
  onRunRestoredCommand?: (cmd: string) => void;
  onDismissRestoredCommand?: () => void;
  isExporting: boolean;
  onExportSession: (e: React.MouseEvent) => void;
  onSplit: () => void;
  isMaximized: boolean;
  onMaximize: () => void;
  onClose: () => void;
  centerSlot?: React.ReactNode;
}

export const TerminalHeader: React.FC<TerminalHeaderProps> = ({
  isActive,
  slotIndex,
  session,
  onStartDrag,
  sessionStatus,
  isStatusFading,
  onDismissStatus,
  isEditingName,
  setIsEditingName,
  newName,
  setNewName,
  onRename,
  displayedProcess,
  currentCwd,
  isAntigravity,
  isAwaitingInput,
  onReconnect,
  restoredCommand,
  onRunRestoredCommand,
  onDismissRestoredCommand,
  isExporting,
  onExportSession,
  onSplit,
  isMaximized,
  onMaximize,
  onClose,
  centerSlot,
}) => {
  const { t } = useI18n();
  const sshPrefixMatch = /^\[SSH\]\s+(.+)$/i.exec(session.name);
  const displayTitle = sshPrefixMatch ? sshPrefixMatch[1] : session.name;
  const isSshLabeled = Boolean(sshPrefixMatch);

  return (
    <div
      onPointerDown={(e) => {
        if ((e.target as HTMLElement).closest('button, input, [data-no-drag]')) return;
        if (slotIndex !== undefined && onStartDrag && session) {
          onStartDrag(slotIndex, session, e);
        }
      }}
      className={`@container relative z-30 h-10 px-3.5 grid grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] items-center gap-3 select-none border-b transition-colors duration-150 cursor-grab active:cursor-grabbing ${
        isActive
          ? 'bg-veron-cardHeader/90 border-veron-borderSubtle text-veron-text'
          : 'bg-veron-cardHeader/45 border-veron-borderSubtle/70 text-veron-muted'
      }`}
    >
      <div className="flex items-center gap-2 min-w-0">
        {/* Branded Veron Status Indicator (Cascade Flow) */}
        <VeronStatusIndicator
          status={sessionStatus}
          isFading={isStatusFading}
          isAlive={session.is_alive}
          size={14}
          title={
            sessionStatus === 'busy'
              ? t.terminal.statusBusy
              : sessionStatus === 'completed'
              ? t.terminal.statusCompleted
              : sessionStatus === 'failed'
              ? t.terminal.statusFailed
              : t.terminal.statusIdle
          }
          onClick={(e) => {
            e.stopPropagation();
            onDismissStatus();
          }}
        />
        {isEditingName ? (
          <input
            type="text"
            value={newName}
            onChange={(e) => setNewName(e.target.value)}
            onBlur={() => {
              setIsEditingName(false);
              if (newName.trim() && newName !== session.name) {
                onRename?.(newName.trim());
              }
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                setIsEditingName(false);
                if (newName.trim() && newName !== session.name) {
                  onRename?.(newName.trim());
                }
              } else if (e.key === 'Escape') {
                setIsEditingName(false);
                setNewName(session.name);
              }
            }}
            className="text-xs font-medium bg-veron-elevated border border-accent rounded px-1.5 py-0.5 text-veron-text outline-none w-28 shrink-0 font-mono"
            autoFocus
            onClick={(e) => e.stopPropagation()}
          />
        ) : (
          <div className="flex items-center gap-2 min-w-0 overflow-hidden">
            {isSshLabeled && (
              <span
                className={`px-1.5 py-0.5 rounded-md font-mono text-[9.5px] font-semibold tracking-wider border shrink-0 transition-colors ${
                  isActive
                    ? 'bg-veron-control text-veron-muted border-veron-border'
                    : 'bg-veron-control/60 text-veron-faint border-veron-borderSubtle'
                }`}
              >
                SSH
              </span>
            )}
            <span
              onDoubleClick={() => setIsEditingName(true)}
              title={
                displayedProcess
                  ? `${session.name} — ${displayedProcess} • ${currentCwd}\n${t.terminal.doubleClickRename}`
                  : currentCwd
                  ? `${session.name} • ${currentCwd}\n${t.terminal.doubleClickRename}`
                  : `${session.name}\n${t.terminal.doubleClickRename}`
              }
              className={`text-xs shrink-0 max-w-[260px] truncate tracking-tight cursor-pointer transition-colors ${
                isActive
                  ? 'text-veron-text font-semibold'
                  : 'text-veron-muted font-medium hover:text-veron-text'
              }`}
            >
              {displayTitle}
            </span>
            {displayedProcess && (
              <span
                className={`text-xs font-normal truncate min-w-0 shrink pointer-events-none select-none transition-opacity ${
                  isActive ? 'opacity-40 text-veron-text' : 'opacity-25 text-veron-muted'
                }`}
                title={displayedProcess}
              >
                — {displayedProcess}
              </span>
            )}
          </div>
        )}
        {isAntigravity && isAwaitingInput && (
          <span className="flex items-center gap-1 px-1.5 py-0.5 rounded text-[10px] font-medium bg-accent/15 text-accent border border-accent/30 animate-pulse shrink-0">
            <span className="w-1.5 h-1.5 rounded-full bg-accent shadow-[0_0_6px_var(--veron-accent-glow)]"></span>
            {t.terminal.needsInput}
          </span>
        )}
        {restoredCommand && session.is_alive && onRunRestoredCommand && (
          <div className="flex items-center gap-0.5 rounded-md bg-accent/10 border border-accent/30 text-accent shrink-0 max-w-[200px]">
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onRunRestoredCommand(restoredCommand);
              }}
              title={`${t.terminal.rerunRestored}: ${restoredCommand}`}
              className="flex items-center gap-1 px-1.5 py-0.5 text-[10px] font-mono font-semibold hover:bg-accent/15 rounded-l-md truncate transition-colors"
            >
              <Play className="w-2.5 h-2.5 shrink-0" />
              <span className="truncate">{restoredCommand}</span>
            </button>
            {onDismissRestoredCommand && (
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  onDismissRestoredCommand();
                }}
                title={t.terminal.dismissRestored}
                className="p-0.5 pr-1 hover:text-veron-text transition-colors"
              >
                <X className="w-2.5 h-2.5" />
              </button>
            )}
          </div>
        )}
      </div>

      {/* Center Slot (Per-pane Context & Quota Telemetry) */}
      <div className="justify-self-center min-w-0 flex items-center">
        {centerSlot}
      </div>

      {/* Action Controls */}
      <div className="justify-self-end flex items-center gap-0.5 shrink-0">
        {/* Manual Reconnect for remote sessions */}
        {session?.server_id && (!session.is_alive || session.status === 'failed') && (
          <button
            onClick={onReconnect}
            title={t.terminal.reconnectNow}
            className="p-1.5 rounded-md text-veron-warning hover:text-veron-text hover:bg-veron-control cursor-pointer transition-all duration-200 ease-apple press-scale"
          >
            <RefreshCw className="w-3.5 h-3.5" />
          </button>
        )}

        {/* Export Session Log */}
        <button
          onClick={onExportSession}
          disabled={isExporting}
          title={t.terminal.exportLog}
          className="p-1.5 rounded-md text-veron-faint hover:text-veron-text hover:bg-veron-control cursor-pointer transition-all duration-200 ease-apple press-scale disabled:opacity-50"
        >
          <Download className={`w-3.5 h-3.5 ${isExporting ? 'animate-bounce text-accent' : ''}`} />
        </button>

        <button
          onClick={(e) => {
            e.stopPropagation();
            onSplit();
          }}
          title={t.terminal.splitPane}
          className="p-1.5 rounded-md text-veron-faint hover:text-veron-text hover:bg-veron-control transition-all duration-200 ease-apple press-scale"
        >
          <Plus className="w-3.5 h-3.5" />
        </button>

        <button
          onClick={(e) => {
            e.stopPropagation();
            onMaximize();
          }}
          title={isMaximized ? t.terminal.restorePane : t.terminal.maximizePane}
          className="p-1.5 rounded-md text-veron-faint hover:text-veron-text hover:bg-veron-control transition-all duration-200 ease-apple press-scale"
        >
          {isMaximized ? <Minimize2 className="w-3.5 h-3.5" /> : <Maximize2 className="w-3.5 h-3.5" />}
        </button>

        <button
          onClick={(e) => {
            e.stopPropagation();
            onClose();
          }}
          title={t.terminal.closeSession}
          className="p-1.5 rounded-md text-veron-faint hover:text-veron-danger hover:bg-veron-dangerSoft transition-all duration-200 ease-apple press-scale"
        >
          <X className="w-3.5 h-3.5" />
        </button>
      </div>
    </div>
  );
};
