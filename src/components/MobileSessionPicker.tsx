import React from 'react';
import { Layers, Plus, Terminal as TermIcon, X } from 'lucide-react';
import { SessionInfo, Workspace } from '../types';
import { AntigravityIcon } from './AntigravityIcon';
import { useI18n } from '../i18n';

interface MobileSessionPickerProps {
  isOpen: boolean;
  onClose: () => void;
  workspaces: Workspace[];
  activeWorkspaceId: string;
  onSelectWorkspace: (id: string) => void;
  sessions: SessionInfo[];
  allSessions: SessionInfo[];
  activeSessionId: string | null;
  onSelectSession: (id: string, wsId?: string) => void;
  onCreateSession: (shell?: string, wsId?: string) => void;
  activeWorkspace?: Workspace;
  isAgyWorkspace: boolean;
}

export const MobileSessionPicker: React.FC<MobileSessionPickerProps> = ({
  isOpen,
  onClose,
  workspaces,
  activeWorkspaceId,
  onSelectWorkspace,
  sessions,
  allSessions,
  activeSessionId,
  onSelectSession,
  onCreateSession,
  activeWorkspace,
  isAgyWorkspace,
}) => {
  const { t, interpolate } = useI18n();

  if (!isOpen) return null;

  return (
    <div className="fixed inset-x-3 top-13 bg-veron-elevated border border-veron-border rounded-xl shadow-pop p-3 z-50 text-xs">
      <div className="flex items-center justify-between pb-2 border-b border-veron-border font-semibold text-veron-muted">
        <span className="text-veron-text">{t.mobile.workspacesAndSessions}</span>
        <button
          onClick={onClose}
          className="p-1 text-veron-muted hover:text-veron-text"
        >
          <X className="w-4 h-4" />
        </button>
      </div>

      {/* Workspace Selector Horizontal Bar */}
      {workspaces.length > 0 && (
        <div className="pt-2 pb-2">
          <div className="text-[10px] uppercase font-semibold tracking-wider text-veron-muted mb-1.5 px-0.5">
            {t.mobile.workspaceGroups}
          </div>
          <div className="flex items-center gap-1.5 overflow-x-auto pb-1 no-scrollbar">
            {workspaces.map((w) => {
              const isSelected = w.id === activeWorkspaceId;
              const count = allSessions.filter(
                (s) => s.workspace_id === w.id || (!s.workspace_id && w.id === 'default')
              ).length;
              const isWsAgy =
                w.kind === 'antigravity' ||
                w.name.toLowerCase().includes('antigravity') ||
                w.name.toLowerCase().includes('agy');

              return (
                <button
                  key={w.id}
                  onClick={() => onSelectWorkspace(w.id)}
                  className={`flex items-center gap-1.5 px-2.5 py-1.5 rounded-xl text-xs shrink-0 transition-all ${
                    isSelected
                      ? 'bg-accent text-accent-fg font-semibold shadow'
                      : 'bg-veron-control hover:bg-veron-controlHover text-veron-text'
                  }`}
                >
                  {isWsAgy ? (
                    <AntigravityIcon size={12} mode={isSelected ? 'monochrome' : 'gradient'} />
                  ) : (
                    <Layers className="w-3 h-3" />
                  )}
                  <span className="truncate max-w-[110px]">{w.name}</span>
                  <span
                    className={`text-[9px] px-1 py-0.5 rounded-full font-mono ${
                      isSelected ? 'bg-accent-fg/25 text-accent-fg font-bold' : 'bg-veron-control text-veron-muted'
                    }`}
                  >
                    {count}
                  </span>
                </button>
              );
            })}
          </div>
        </div>
      )}

      {/* Sessions List */}
      <div className="pt-1">
        <div className="flex items-center justify-between text-[10px] uppercase font-semibold tracking-wider text-veron-muted mb-1 px-0.5">
          <span>{interpolate(t.mobile.sessionsInWorkspace, { name: activeWorkspace?.name || 'Workspace' })}</span>
          <span>{interpolate(t.mobile.activeCount, { count: sessions.length })}</span>
        </div>

        <div className="max-h-52 overflow-y-auto py-1 space-y-1">
          {sessions.length === 0 ? (
            <div className="py-4 text-center text-veron-muted text-xs">
              {t.mobile.noActiveSessions}
            </div>
          ) : (
            sessions.map((s) => {
              const isSessAgy =
                isAgyWorkspace ||
                s.name.toLowerCase().includes('antigravity') ||
                s.name.toLowerCase().includes('agy');
              const isSelected = s.id === activeSessionId;

              return (
                <button
                  key={s.id}
                  onClick={() => {
                    onSelectSession(s.id, s.workspace_id);
                    onClose();
                  }}
                  className={`w-full flex items-center justify-between px-3 py-2 rounded-xl text-left transition-colors ${
                    isSelected
                      ? 'bg-accent/15 text-accent font-medium border border-accent/30'
                      : 'hover:bg-veron-hover text-veron-text border border-transparent'
                  }`}
                >
                  <div className="flex items-center gap-2 truncate">
                    {isSessAgy ? (
                      <AntigravityIcon size={14} mode="gradient" className="shrink-0" />
                    ) : (
                      <TermIcon className="w-3.5 h-3.5 text-accent shrink-0" />
                    )}
                    <span className="truncate">{s.name}</span>
                    {isSessAgy && (
                      <span className="text-[9px] px-1.5 py-0.5 rounded font-mono font-semibold bg-gradient-to-r from-blue-500/20 via-emerald-500/20 to-accent/20 text-accent border border-accent/30">
                        AGY
                      </span>
                    )}
                  </div>
                  <div className="flex items-center gap-2 shrink-0">
                    <span className="text-[10px] text-veron-muted font-mono">
                      {s.cwd.split('\\').pop() || s.cwd}
                    </span>
                    <span
                      className={`w-1.5 h-1.5 rounded-full ${
                        s.is_alive
                          ? 'bg-accent shadow-[0_0_5px_var(--veron-accent)]'
                          : 'bg-veron-faint'
                      }`}
                    />
                  </div>
                </button>
              );
            })
          )}
        </div>
      </div>

      {/* Create Session Button */}
      <div className="pt-2 mt-1 border-t border-veron-border">
        <button
          onClick={() => {
            onCreateSession(undefined, activeWorkspaceId);
            onClose();
          }}
          className="w-full flex items-center justify-center gap-1.5 py-2 bg-accent hover:bg-accent-hover text-accent-fg font-semibold rounded-xl shadow transition-all"
        >
          <Plus className="w-4 h-4" />
          <span>{isAgyWorkspace ? t.mobile.newAgySession : t.mobile.newShellInstance}</span>
        </button>
      </div>
    </div>
  );
};
