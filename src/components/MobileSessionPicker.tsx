import React from 'react';
import { Plus, Terminal as TermIcon, X } from 'lucide-react';
import { SessionInfo } from '../types';
import { AntigravityIcon } from './AntigravityIcon';
import { useI18n } from '../i18n';

interface MobileSessionPickerProps {
  isOpen: boolean;
  onClose: () => void;
  activeWorkspaceId: string;
  sessions: SessionInfo[];
  activeSessionId: string | null;
  onSelectSession: (id: string, wsId?: string) => void;
  onCreateSession: (shell?: string, wsId?: string) => void;
}

export const MobileSessionPicker: React.FC<MobileSessionPickerProps> = ({
  isOpen,
  onClose,
  activeWorkspaceId,
  sessions,
  activeSessionId,
  onSelectSession,
  onCreateSession,
}) => {
  const { t, interpolate } = useI18n();

  if (!isOpen) return null;

  return (
    <div className="fixed inset-x-3 top-13 bg-veron-elevated border border-veron-border rounded-xl shadow-pop p-3 z-50 text-xs">
      <div className="flex items-center justify-between pb-2 border-b border-veron-border font-semibold text-veron-muted">
        <span className="text-veron-text">{t.mobile.sessionTitle}</span>
        <div className="flex items-center gap-2">
          <span className="text-[10px] font-mono text-veron-muted">
            {interpolate(t.mobile.activeCount, { count: sessions.length })}
          </span>
          <button
            onClick={onClose}
            className="p-1 text-veron-muted hover:text-veron-text"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
      </div>

      {/* Sessions List */}
      <div className="pt-1.5">
        <div className="max-h-60 overflow-y-auto py-1 space-y-1">
          {sessions.length === 0 ? (
            <div className="py-4 text-center text-veron-muted text-xs">
              {t.mobile.noActiveSessions}
            </div>
          ) : (
            sessions.map((s) => {
              const isSessAgy =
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
          <span>{t.mobile.newShellInstance}</span>
        </button>
      </div>
    </div>
  );
};
