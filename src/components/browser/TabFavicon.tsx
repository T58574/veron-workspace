import React, { useState } from 'react';
import { Globe } from 'lucide-react';
import { getFaviconUrl } from './utils';

export const TabFavicon: React.FC<{ url: string }> = ({ url }) => {
  const [hasError, setHasError] = useState(false);
  const faviconSrc = getFaviconUrl(url);

  if (!url || hasError || !faviconSrc) {
    return <Globe className="w-3.5 h-3.5 text-veron-muted shrink-0" />;
  }

  return (
    <img
      src={faviconSrc}
      alt=""
      className="w-3.5 h-3.5 rounded-sm object-contain shrink-0"
      onError={() => setHasError(true)}
    />
  );
};
