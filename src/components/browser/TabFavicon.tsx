import React from 'react';
import { Globe } from 'lucide-react';

export const TabFavicon: React.FC<{ url: string }> = () => {
  return <Globe className="w-3.5 h-3.5 text-veron-muted shrink-0" />;
};
