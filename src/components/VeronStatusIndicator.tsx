import React from 'react';

export type IndicatorStatus = 'idle' | 'busy' | 'completed' | 'failed';

interface VeronStatusIndicatorProps {
  status: IndicatorStatus;
  isFading?: boolean;
  isAlive?: boolean;
  size?: number;
  className?: string;
  title?: string;
  onClick?: (e: React.MouseEvent) => void;
}

export const VeronStatusIndicator: React.FC<VeronStatusIndicatorProps> = ({
  status,
  isFading = false,
  isAlive = true,
  size = 14,
  className = '',
  title,
  onClick,
}) => {
  let colorClass = 'text-veron-faint hover:text-veron-muted';
  let isAnimated = false;

  if (!isAlive) {
    colorClass = 'text-veron-faint opacity-40';
  } else if (status === 'busy') {
    // Solid Cybran Amber orange without whole-element pulsing
    colorClass = 'text-accent drop-shadow-[0_0_4px_var(--veron-accent-glow)]';
    isAnimated = true;
  } else if (status === 'completed') {
    if (isFading) {
      colorClass = 'text-veron-faint opacity-50 transition-all duration-1000 ease-apple';
    } else {
      colorClass = 'text-veron-success drop-shadow-[0_0_6px_rgba(74,222,128,0.45)] transition-all duration-200';
    }
  } else if (status === 'failed') {
    if (isFading) {
      colorClass = 'text-veron-faint opacity-50 transition-all duration-1000 ease-apple';
    } else {
      colorClass = 'text-veron-danger drop-shadow-[0_0_6px_rgba(248,113,113,0.45)] transition-all duration-200';
    }
  }

  return (
    <span
      className={`inline-flex items-center justify-center shrink-0 select-none ${className} ${colorClass}`}
      title={title}
      onClick={onClick}
    >
      <svg
        width={size}
        height={size}
        viewBox="0 0 256 260"
        fill="none"
        xmlns="http://www.w3.org/2000/svg"
        className="overflow-visible"
      >
        {/* Upper Command Chevron */}
        <g className={isAnimated ? 'animate-chevron-upper' : undefined}>
          <polygon
            points="16,18 72,18 128,74 184,18 240,18 128,130"
            fill="currentColor"
          />
        </g>
        {/* Lower Command Chevron */}
        <g className={isAnimated ? 'animate-chevron-lower' : undefined}>
          <polygon
            points="32,146 80,146 128,194 176,146 224,146 128,242"
            fill="currentColor"
          />
        </g>
      </svg>
    </span>
  );
};
