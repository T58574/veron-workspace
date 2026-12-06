import React from 'react';
import { AntigravityIcon } from '../AntigravityIcon';

export type AgentBrandId = 'antigravity' | 'claude' | 'codex' | 'gemini';
export type AgentIconMode = 'brand' | 'accent' | 'monochrome';

export interface AgentBrandMeta {
  id: AgentBrandId;
  label: string;
  shortLabel: string;
  defaultCommand: string;
  brandColor: string;
}

/**
 * Compact registry of supported CLI agent harnesses for one-click launchers.
 */
export const AGENT_BRANDS: readonly AgentBrandMeta[] = [
  {
    id: 'antigravity',
    label: 'Antigravity',
    shortLabel: 'AGY',
    defaultCommand: 'agy',
    brandColor: '#6799E2',
  },
  {
    id: 'claude',
    label: 'Claude Code',
    shortLabel: 'Claude',
    defaultCommand: 'claude',
    brandColor: '#D97757',
  },
  {
    id: 'codex',
    label: 'OpenAI Codex',
    shortLabel: 'Codex',
    defaultCommand: 'codex',
    brandColor: '#10A37F',
  },
  {
    id: 'gemini',
    label: 'Gemini CLI',
    shortLabel: 'Gemini',
    defaultCommand: 'gemini',
    brandColor: '#6799E2',
  },
] as const;

interface SingleIconProps {
  size?: number;
  className?: string;
  mode?: AgentIconMode;
}

function resolveFill(mode: AgentIconMode, brandHex: string): string {
  if (mode === 'monochrome') return 'currentColor';
  if (mode === 'accent') return 'var(--veron-accent, #d97757)';
  return brandHex;
}

/** Anthropic / Claude starburst mark (compact 24x24 vector). */
export const ClaudeIcon: React.FC<SingleIconProps> = ({
  size = 16,
  className = 'w-4 h-4',
  mode = 'brand',
}) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" className={className}>
    <path
      d="M12 2.2l1.25 6.45 4.95-4.35-2.6 6.02 6.4-.82-5.4 3.68 5.4 3.68-6.4-.82 2.6 6.02-4.95-4.35L12 21.8l-1.25-6.45-4.95 4.35 2.6-6.02-6.4.82 5.4-3.68-5.4-3.68 6.4.82-2.6-6.02 4.95 4.35L12 2.2z"
      fill={resolveFill(mode, '#D97757')}
    />
  </svg>
);

/** OpenAI / Codex geometric hexagonal knot (compact 24x24 vector). */
export const CodexIcon: React.FC<SingleIconProps> = ({
  size = 16,
  className = 'w-4 h-4',
  mode = 'brand',
}) => {
  const stroke = resolveFill(mode, '#10A37F');
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" className={className}>
      <path
        d="M12 3.2c2.1 0 3.9 1.3 4.6 3.2 1.9.3 3.5 1.8 3.9 3.8.4 1.9-.4 3.9-1.9 5.1.3 1.9-.5 3.9-2.2 4.9-1.7 1-3.8.9-5.4-.2-1.8 1.1-4.1 1-5.8-.3-1.6-1.3-2.3-3.4-1.8-5.4-1.5-1.3-2.1-3.4-1.5-5.3.6-1.9 2.3-3.3 4.3-3.5C7.1 4.4 9.4 3.2 12 3.2z"
        stroke={stroke}
        strokeWidth="1.65"
        strokeLinejoin="round"
      />
      <path
        d="M12 7.4l4 2.3v4.6l-4 2.3-4-2.3V9.7l4-2.3zM12 7.4V3.4M16 9.7l3.5-2M16 14.3l3.5 2M12 16.6v4M8 14.3l-3.5 2M8 9.7l-3.5-2"
        stroke={stroke}
        strokeWidth="1.45"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
};

/** Google Gemini four-point star (compact 24x24 vector). */
export const GeminiIcon: React.FC<SingleIconProps> = ({
  size = 16,
  className = 'w-4 h-4',
  mode = 'brand',
}) => {
  const gradientId = React.useId();
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" className={className}>
      {mode === 'brand' && (
        <defs>
          <linearGradient id={gradientId} x1="3" y1="3" x2="21" y2="21" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stopColor="#6799E2" />
            <stop offset="100%" stopColor="#A682E6" />
          </linearGradient>
        </defs>
      )}
      <path
        d="M12 2c.6 5.2 4.8 9.4 10 10-5.2.6-9.4 4.8-10 10-.6-5.2-4.8-9.4-10-10 5.2-.6 9.4-4.8 10-10z"
        fill={mode === 'brand' ? `url(#${gradientId})` : resolveFill(mode, '#6799E2')}
      />
    </svg>
  );
};

export interface AgentBrandIconProps extends SingleIconProps {
  name: AgentBrandId;
}

/** Unified entry point for rendering any supported agent harness icon. */
export const AgentBrandIcon: React.FC<AgentBrandIconProps> = ({
  name,
  size = 16,
  className = 'w-4 h-4',
  mode = 'brand',
}) => {
  switch (name) {
    case 'antigravity':
      return (
        <AntigravityIcon
          size={size}
          className={className}
          mode={mode === 'brand' ? 'gradient' : mode}
        />
      );
    case 'claude':
      return <ClaudeIcon size={size} className={className} mode={mode} />;
    case 'codex':
      return <CodexIcon size={size} className={className} mode={mode} />;
    case 'gemini':
      return <GeminiIcon size={size} className={className} mode={mode} />;
  }
};

export { AntigravityIcon };
