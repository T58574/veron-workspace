import React from 'react';
import { Check, Pencil, Trash2 } from 'lucide-react';
import { VeronTheme } from '../../../services/theme';

interface ThemePreviewCardProps {
  theme: VeronTheme;
  title: string;
  subtitle?: string;
  isSelected?: boolean;
  onSelect?: () => void;
  onEdit?: () => void;
  onDelete?: () => void;
  compact?: boolean;
  labels?: {
    primaryBtn: string;
    secondaryBtn: string;
    statusOk: string;
    inputPlaceholder: string;
    edit?: string;
    delete?: string;
  };
}

/**
 * Interactive component-block preview for a VeronTheme.
 *
 * Renders miniature buttons, typography, status chips, an input field and a
 * terminal line using the exact tokens of `theme` so users can evaluate
 * contrast and surface hierarchy before activating a palette.
 */
const DEFAULT_PREVIEW_LABELS: NonNullable<ThemePreviewCardProps['labels']> = {
  primaryBtn: 'Run',
  secondaryBtn: 'Cancel',
  statusOk: 'Ready',
  inputPlaceholder: 'Search...',
};

export const ThemePreviewCard: React.FC<ThemePreviewCardProps> = ({
  theme,
  title,
  subtitle,
  isSelected = false,
  onSelect,
  onEdit,
  onDelete,
  compact = false,
  labels = DEFAULT_PREVIEW_LABELS,
}) => {
  const interactive = Boolean(onSelect);
  const cardStyle: React.CSSProperties = {
    backgroundColor: theme.bgCanvas,
    borderColor: isSelected ? theme.accent : theme.borderSubtle,
    color: theme.textPrimary,
  };
  const cardClass = `rounded-2xl border p-3.5 transition-all duration-150 relative overflow-hidden flex flex-col gap-3 text-left ${
    interactive ? 'cursor-pointer hover:opacity-95' : ''
  } ${isSelected ? 'ring-1 ring-accent' : ''}`;

  const body = (
    <>
      {/* Header: theme title + color dots + active / actions */}
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <div className="flex items-center gap-2">
            <span
              className="text-xs font-semibold truncate"
              style={{ color: theme.textPrimary }}
            >
              {title}
            </span>
            {isSelected && (
              <span
                className="inline-flex items-center justify-center w-4 h-4 rounded-full shrink-0"
                style={{
                  backgroundColor: theme.accent,
                  color: theme.accentFg,
                }}
              >
                <Check className="w-2.5 h-2.5 stroke-[3]" />
              </span>
            )}
          </div>
          {subtitle && (
            <div
              className="text-[10px] truncate mt-0.5"
              style={{ color: theme.textMuted }}
            >
              {subtitle}
            </div>
          )}
        </div>

        <div className="flex items-center gap-1 shrink-0">
          {onEdit && (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onEdit();
              }}
              title={labels.edit || 'Edit'}
              style={{
                backgroundColor: theme.modeTokens.control,
                color: theme.textMuted,
              }}
              className="p-1 rounded-md hover:opacity-80 transition-opacity cursor-pointer"
            >
              <Pencil className="w-3 h-3" />
            </button>
          )}
          {onDelete && (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onDelete();
              }}
              title={labels.delete || 'Delete'}
              style={{
                backgroundColor: theme.modeTokens.dangerSoft,
                color: theme.modeTokens.danger,
              }}
              className="p-1 rounded-md hover:opacity-80 transition-opacity cursor-pointer"
            >
              <Trash2 className="w-3 h-3" />
            </button>
          )}
          {!onEdit && !onDelete && (
            <div className="flex items-center gap-1">
              {(
                [
                  { key: 'accent', hex: theme.accent },
                  { key: 'card', hex: theme.bgCard },
                  { key: 'text', hex: theme.textPrimary },
                ] as const
              ).map((dot) => (
                <span
                  key={dot.key}
                  className="w-2.5 h-2.5 rounded-full border"
                  style={{
                    backgroundColor: dot.hex,
                    borderColor: theme.modeTokens.borderStrong,
                  }}
                />
              ))}
            </div>
          )}
        </div>
      </div>

      {/* Mini UI surface block: typography + buttons + status + input + terminal */}
      <div
        className="rounded-xl border p-2.5 flex flex-col gap-2"
        style={{
          backgroundColor: theme.bgCard,
          borderColor: theme.borderSubtle,
        }}
      >
        {/* Typography & status pill */}
        <div className="flex items-center justify-between gap-2">
          <div className="min-w-0">
            <div
              className="text-[11px] font-semibold leading-tight truncate"
              style={{ color: theme.textPrimary }}
            >
              Workspace Title
            </div>
            {!compact && (
              <div
                className="text-[10px] leading-tight truncate mt-0.5"
                style={{ color: theme.textMuted }}
              >
                Secondary description text
              </div>
            )}
          </div>
          <span
            className="text-[9px] font-medium px-1.5 py-0.5 rounded-full shrink-0"
            style={{
              backgroundColor: theme.accentMuted,
              color: theme.accent,
              border: `1px solid ${theme.borderAccent}`,
            }}
          >
            {labels.statusOk}
          </span>
        </div>

        {/* Buttons & input row */}
        <div className="flex items-center gap-1.5 flex-wrap">
          <span
            className="px-2 py-1 rounded-md text-[10px] font-semibold leading-none"
            style={{
              backgroundColor: theme.accent,
              color: theme.accentFg,
            }}
          >
            {labels.primaryBtn}
          </span>
          <span
            className="px-2 py-1 rounded-md text-[10px] font-medium leading-none border"
            style={{
              backgroundColor: theme.modeTokens.control,
              borderColor: theme.borderSubtle,
              color: theme.textPrimary,
            }}
          >
            {labels.secondaryBtn}
          </span>
          <span
            className="flex-1 min-w-[68px] px-2 py-1 rounded-md text-[10px] leading-none border truncate"
            style={{
              backgroundColor: theme.bgElevated,
              borderColor: theme.borderSubtle,
              color: theme.textMuted,
            }}
          >
            {labels.inputPlaceholder}
          </span>
        </div>

        {/* Mini terminal strip */}
        <div
          className="rounded-lg px-2 py-1.5 font-mono text-[10px] flex items-center gap-1.5 border"
          style={{
            backgroundColor: theme.bgSidebar,
            borderColor: theme.borderSubtle,
          }}
        >
          <span style={{ color: theme.xterm.green }}>$</span>
          <span style={{ color: theme.xterm.foreground }}>veron</span>
          <span style={{ color: theme.xterm.blue }}>--status</span>
          <span
            className="ml-auto w-1.5 h-3 rounded-xs inline-block"
            style={{ backgroundColor: theme.xterm.cursor }}
          />
        </div>
      </div>
    </>
  );

  if (interactive) {
    return (
      <div
        role="button"
        tabIndex={0}
        onClick={onSelect}
        onKeyDown={(e) => {
          if (e.key === 'Enter' || e.key === ' ') {
            e.preventDefault();
            onSelect?.();
          }
        }}
        style={cardStyle}
        className={cardClass}
      >
        {body}
      </div>
    );
  }

  return (
    <div style={cardStyle} className={cardClass}>
      {body}
    </div>
  );
};
