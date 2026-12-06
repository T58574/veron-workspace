import { useState, useCallback, useRef } from 'react';
import {
  PREFERENCE_KEYS,
  readString,
  removePreference,
  writeString,
} from '../services/preferences';

export function useBrowserPanel() {
  const [isBrowserOpen, setIsBrowserOpen] = useState(false);
  const [browserWidth, setBrowserWidth] = useState<number>(() => {
    const saved = readString(PREFERENCE_KEYS.browserWidth);
    return saved ? Math.max(320, Math.min(window.innerWidth * 0.85, Number(saved))) : 620;
  });
  // The width during a drag: the state is not updated on every pointer move,
  // so the handler that ends the drag needs the value it reached.
  const widthRef = useRef(browserWidth);
  const [browserUrl, setBrowserUrl] = useState<string>(() => {
    return readString(PREFERENCE_KEYS.browserUrl);
  });
  const [browserServerId, setBrowserServerId] = useState<string | null>(() => {
    return readString(PREFERENCE_KEYS.browserServerId) || null;
  });
  const [isResizingBrowser, setIsResizingBrowser] = useState(false);

  // Every handler is memoised: they are dependencies of the native browser
  // poll effect, and a new identity on each render tore that effect down and
  // restarted it, which multiplied the number of status requests.
  const handleToggleBrowser = useCallback((url?: string, serverId?: string | null) => {
    if (url !== undefined) {
      setBrowserUrl(url);
      writeString(PREFERENCE_KEYS.browserUrl, url);
    }
    if (serverId !== undefined) {
      setBrowserServerId(serverId);
      if (serverId) writeString(PREFERENCE_KEYS.browserServerId, serverId);
      else removePreference(PREFERENCE_KEYS.browserServerId);
    }
    setIsBrowserOpen((prev) => {
      return url !== undefined ? true : !prev;
    });
    removePreference(PREFERENCE_KEYS.browserOpen);
  }, []);

  const handleStartResizeBrowser = useCallback((e: React.PointerEvent) => {
    e.preventDefault();
    const target = e.currentTarget as HTMLElement;
    target.setPointerCapture?.(e.pointerId);
    setIsResizingBrowser(true);
    const startX = e.clientX;
    const startWidth = browserWidth;

    const handlePointerMove = (ev: PointerEvent) => {
      const delta = startX - ev.clientX;
      const newWidth = Math.max(320, Math.min(window.innerWidth * 0.85, startWidth + delta));
      widthRef.current = newWidth;
      setBrowserWidth(newWidth);
    };

    const handlePointerUp = (ev: PointerEvent) => {
      target.releasePointerCapture?.(ev.pointerId);
      setIsResizingBrowser(false);
      window.removeEventListener('pointermove', handlePointerMove);
      window.removeEventListener('pointerup', handlePointerUp);
      // The side effect lives next to the state change, not inside the
      // updater: React may re-run an updater.
      writeString(PREFERENCE_KEYS.browserWidth, String(widthRef.current));
    };

    window.addEventListener('pointermove', handlePointerMove);
    window.addEventListener('pointerup', handlePointerUp);
  }, [browserWidth]);

  /** Resize the panel by a delta (px) — used by the keyboard-operable splitter. */
  const handleResizeBrowser = useCallback((delta: number) => {
    const next = Math.max(320, Math.min(window.innerWidth * 0.85, widthRef.current + delta));
    widthRef.current = next;
    setBrowserWidth(next);
    writeString(PREFERENCE_KEYS.browserWidth, String(next));
  }, []);

  const handleUpdateUrl = useCallback((newUrl: string) => {
    setBrowserUrl(newUrl);
    writeString(PREFERENCE_KEYS.browserUrl, newUrl);
  }, []);

  const handleUpdateServerId = useCallback((newServerId: string | null) => {
    setBrowserServerId(newServerId);
    if (newServerId) writeString(PREFERENCE_KEYS.browserServerId, newServerId);
    else removePreference(PREFERENCE_KEYS.browserServerId);
  }, []);

  return {
    isBrowserOpen,
    browserWidth,
    browserUrl,
    browserServerId,
    isResizingBrowser,
    handleToggleBrowser,
    handleStartResizeBrowser,
    handleResizeBrowser,
    handleUpdateUrl,
    handleUpdateServerId,
  };
}
