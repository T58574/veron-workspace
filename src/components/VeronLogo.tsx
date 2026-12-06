import React from 'react';

interface VeronLogoProps {
  className?: string;
  size?: number;
  fill?: string;
}

export const VeronLogo: React.FC<VeronLogoProps> = ({
  className = 'w-5 h-5',
  size,
  fill = 'currentColor',
}) => {
  return (
    <svg
      width={size || 20}
      height={size || 20}
      viewBox="0 0 256 256"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      className={className}
    >
      {/* Upper Command Chevron */}
      <polygon fill={fill} points="16,18 72,18 128,74 184,18 240,18 128,130" />
      {/* Lower Command Chevron */}
      <polygon fill={fill} points="32,146 80,146 128,194 176,146 224,146 128,242" />
    </svg>
  );
};
