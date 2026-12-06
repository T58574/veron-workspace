import React, { useEffect, useRef, useState } from 'react';
import { ChevronDown, Plus, Trash2, Check, Folder } from 'lucide-react';
import { Workspace, SessionInfo } from '../types';
import { useI18n } from '../i18n';
import { VeronLogo } from './VeronLogo';

interface WorkspaceSwitcherProps {
  workspaces: Workspace[];
  sessions: SessionInfo[];
  activeWorkspaceId: string;
  onSelect: (workspaceId: string) => void;
  onCreate: (name: string, path: string) => Promise<void>;
  onDelete: (workspaceId: string) => Promise<void>;
}

/**
 * Workspace switcher for the desktop shell.
 *
 * The backend has supported workspaces from the start — every session, slot
 * map and layout belongs to one — but the desktop UI could neither reach
 * them nor create them. Only the mobile picker could switch.
 */
export const WorkspaceSwitcher: React.FC<WorkspaceSwitcherProps> = ({
  workspaces,
  sessions,
  activeWorkspaceId,
  onSelect,
  onCreate,
  onDelete,
}) => {
  const { t } = useI18n();
  const [isOpen, setIsOpen] = useState(false);
  const [isCreating, setIsCreating] = useState(false);
  const [newName, setNewName] = useState('');
  const [newPath, setNewPath] = useState('');
  const [busy, setBusy] = useState(false);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const containerRef = useRef<HTMLDivElement>(null);

  const active = workspaces.find((w) => w.id === activeWorkspaceId) || workspaces[0];

  const sessionCount = (workspaceId: string) =>
    sessions.filter(
      (s) => s.workspace_id === workspaceId || (!s.workspace_id && workspaceId === 'default')
    ).length;

  useEffect(() => {
    if (!isOpen) return;
    const handlePointerDown = (e: PointerEvent) => {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        setIsOpen(false);
        setIsCreating(false);
        setConfirmDeleteId(null);
      }
    };
    const handleKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setIsOpen(false);
        setIsCreating(false);
        setConfirmDeleteId(null);
      }
    };
    document.addEventListener('pointerdown', handlePointerDown);
    document.addEventListener('keydown', handleKey);
    return () => {
      document.removeEventListener('pointerdown', handlePointerDown);
      document.removeEventListener('keydown', handleKey);
    };
  }, [isOpen]);

  const handleCreate = async () => {
    const name = newName.trim();
    if (!name || busy) return;
    setBusy(true);
    try {
      await onCreate(name, newPath.trim());
      setNewName('');
      setNewPath('');
      setIsCreating(false);
      setIsOpen(false);
    } finally {
      setBusy(false);
    }
  };

  const handleDelete = async (workspaceId: string) => {
    if (busy) return;
    setBusy(true);
    try {
      await onDelete(workspaceId);
      setConfirmDeleteId(null);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="relative" ref={containerRef}>
      <button
        type="button"
        onClick={() => setIsOpen((prev) => !prev)}
        title={t.workspace.switcher}
        aria-expanded={isOpen}
        aria-haspopup="menu"
        className={`h-7 px-2.5 rounded-lg flex items-center gap-1.5 text-xs font-semibold transition-all press-scale max-w-[200px] border ${
          isOpen
            ? 'bg-accent/20 text-accent border-accent/40 shadow-sm'
            : 'bg-veron-control/60 border-veron-borderSubtle text-veron-text hover:bg-veron-control hover:border-veron-border'
        }`}
      >
        <VeronLogo className="w-3.5 h-3.5 shrink-0" fill="currentColor" />
        <span className="truncate uppercase tracking-wider text-[11px]">
          {active?.name || t.workspace.defaultName}
        </span>
        <ChevronDown
          className={`w-3 h-3 shrink-0 text-veron-muted transition-transform ${isOpen ? 'rotate-180' : ''}`}
        />
      </button>

      {isOpen && (
        <div
          role="menu"
          className="absolute top-8 left-0 z-50 w-72 rounded-2xl bg-veron-elevated border border-veron-border shadow-pop p-1.5"
        >
          <div className="px-2 py-1.5 text-[10px] uppercase tracking-wider text-veron-muted font-semibold">
            {t.workspace.switcher}
          </div>

          <div className="max-h-64 overflow-y-auto">
            {workspaces.map((ws) => {
              const isActive = ws.id === activeWorkspaceId;
              const count = sessionCount(ws.id);
              return (
                <div
                  key={ws.id}
                  className={`flex items-center gap-1.5 rounded-xl px-2 py-1.5 transition-colors ${
                    isActive ? 'bg-accent/15' : 'hover:bg-veron-control'
                  }`}
                >
                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => {
                      onSelect(ws.id);
                      setIsOpen(false);
                    }}
                    className="flex items-center gap-2 flex-1 min-w-0 text-left"
                  >
                    <Check
                      className={`w-3.5 h-3.5 shrink-0 ${isActive ? 'text-accent' : 'text-transparent'}`}
                    />
                    <span className="flex-1 min-w-0">
                      <span className="block truncate text-xs font-medium text-veron-text">
                        {ws.name}
                      </span>
                      {ws.path && (
                        <span className="block truncate text-[10px] text-veron-muted font-mono">
                          {ws.path}
                        </span>
                      )}
                    </span>
                    <span className="text-[10px] text-veron-muted font-mono shrink-0">{count}</span>
                  </button>

                  {ws.id !== 'default' && (
                    confirmDeleteId === ws.id ? (
                      <button
                        type="button"
                        onClick={() => handleDelete(ws.id)}
                        disabled={busy}
                        className="shrink-0 px-1.5 py-1 rounded-lg text-[10px] font-semibold bg-veron-danger/20 text-veron-danger border border-veron-danger/40 hover:bg-veron-danger/30 transition-colors"
                      >
                        {t.workspace.confirmDelete}
                      </button>
                    ) : (
                      <button
                        type="button"
                        title={t.workspace.delete}
                        aria-label={`${t.workspace.delete} ${ws.name}`}
                        onClick={() => setConfirmDeleteId(ws.id)}
                        className="shrink-0 p-1 rounded-lg text-veron-muted hover:text-veron-danger hover:bg-veron-control transition-colors"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    )
                  )}
                </div>
              );
            })}
          </div>

          <div className="h-px my-1.5 bg-veron-border" />

          {isCreating ? (
            <div className="px-1.5 pb-1">
              <input
                type="text"
                value={newName}
                autoFocus
                onChange={(e) => setNewName(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') handleCreate();
                  if (e.key === 'Escape') setIsCreating(false);
                }}
                placeholder={t.workspace.namePlaceholder}
                className="v-input w-full text-xs mb-1.5"
              />
              <div className="relative mb-2">
                <Folder className="w-3.5 h-3.5 absolute left-2 top-1/2 -translate-y-1/2 text-veron-muted pointer-events-none" />
                <input
                  type="text"
                  value={newPath}
                  onChange={(e) => setNewPath(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') handleCreate();
                    if (e.key === 'Escape') setIsCreating(false);
                  }}
                  placeholder={t.workspace.pathPlaceholder}
                  className="v-input w-full pl-7 text-xs"
                />
              </div>
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={handleCreate}
                  disabled={busy || !newName.trim()}
                  className="px-2.5 py-1 rounded-lg text-xs font-semibold bg-accent text-accent-fg hover:bg-accent-hover transition-colors disabled:opacity-40 disabled:cursor-not-allowed"
                >
                  {t.workspace.create}
                </button>
                <button
                  type="button"
                  onClick={() => setIsCreating(false)}
                  className="px-2.5 py-1 rounded-lg text-xs text-veron-muted hover:text-veron-text hover:bg-veron-control transition-colors"
                >
                  {t.common.close}
                </button>
              </div>
            </div>
          ) : (
            <button
              type="button"
              onClick={() => setIsCreating(true)}
              className="w-full flex items-center gap-2 rounded-xl px-2 py-1.5 text-xs font-medium text-veron-muted hover:text-veron-text hover:bg-veron-control transition-colors"
            >
              <Plus className="w-3.5 h-3.5" />
              <span>{t.workspace.create}</span>
            </button>
          )}
        </div>
      )}
    </div>
  );
};
