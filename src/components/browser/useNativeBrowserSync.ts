import { useState, useEffect, useRef, useCallback } from 'react';
import { BrowserTab } from './types';
import { calculateBounds, getDomainFromUrl } from './utils';
import { getSavedFingerprintConfig } from './hardwarePool';
import {
  showNativeBrowser,
  hideNativeBrowser,
  updateNativeBrowserBounds,
  fetchNativeBrowserState,
  NativeBrowserBounds,
} from '../../services/api';
import { BrowserRoute } from '../../services/browserRouting';

interface UseNativeBrowserSyncProps {
  activeTab: BrowserTab;
  isHidden: boolean;
  isMenuOpen: boolean;
  isFullscreen: boolean;
  isDeviceMode: boolean;
  isResizing: boolean;
  onUpdateUrl: (url: string) => void;
  setTabs: React.Dispatch<React.SetStateAction<BrowserTab[]>>;
  setInputUrl: (url: string) => void;
  /** The route the traffic of the page takes. */
  route: BrowserRoute;
  /** The page of the browser changed. */
  onPageChanged?: (url: string) => void;
}

export function useNativeBrowserSync({
  activeTab,
  isHidden,
  isMenuOpen,
  isFullscreen,
  isDeviceMode,
  isResizing,
  onUpdateUrl,
  setTabs,
  setInputUrl,
  route,
  onPageChanged,
}: UseNativeBrowserSyncProps) {
  const [canGoBack, setCanGoBack] = useState(false);
  const [canGoForward, setCanGoForward] = useState(false);
  const [isLoading, setIsLoading] = useState(false);
  // The zoom lives in the native browser: the page is not part of the React
  // DOM, so the backend is the only place that can keep it across a
  // navigation.
  const [zoomLevel, setZoomLevel] = useState(100);

  const containerRef = useRef<HTMLDivElement>(null);
  const currentUrlRef = useRef<string>(activeTab.url);
  const lastBoundsRef = useRef<NativeBrowserBounds | null>(null);
  const rafIdRef = useRef<number | null>(null);
  const lastSendTimeRef = useRef<number>(0);

  // Throttled bounds dispatch
  const dispatchBounds = useCallback((bounds: NativeBrowserBounds, immediate = false) => {
    const last = lastBoundsRef.current;
    if (
      last &&
      last.x === bounds.x &&
      last.y === bounds.y &&
      last.width === bounds.width &&
      last.height === bounds.height &&
      last.scale_factor === bounds.scale_factor
    ) {
      return;
    }

    const now = performance.now();
    if (immediate || now - lastSendTimeRef.current > 25) {
      lastSendTimeRef.current = now;
      lastBoundsRef.current = bounds;
      updateNativeBrowserBounds(bounds).catch(() => {});
    } else {
      if (rafIdRef.current) cancelAnimationFrame(rafIdRef.current);
      rafIdRef.current = requestAnimationFrame(() => {
        lastSendTimeRef.current = performance.now();
        lastBoundsRef.current = bounds;
        updateNativeBrowserBounds(bounds).catch(() => {});
      });
    }
  }, []);

  const [fpVersion, setFpVersion] = useState(0);

  useEffect(() => {
    const handleFpChange = () => setFpVersion((v) => v + 1);
    window.addEventListener('veron-fingerprint-changed', handleFpChange);
    return () => window.removeEventListener('veron-fingerprint-changed', handleFpChange);
  }, []);

  // Manage native child WebView bounds and visibility
  useEffect(() => {
    const el = containerRef.current;
    if (!el || !activeTab.url || isHidden) {
      hideNativeBrowser().catch(() => {});
      return;
    }

    const bounds = calculateBounds(el);
    lastBoundsRef.current = bounds;

    const fpCfg = getSavedFingerprintConfig();
    const fingerprint = fpCfg.enabled
      ? {
          enabled: true,
          cpu_threads: fpCfg.threads,
          device_memory: fpCfg.ram,
          gpu_vendor: fpCfg.gpuVendor,
          gpu_renderer: fpCfg.gpuRenderer,
          webrtc_shield: fpCfg.webrtcShield,
        }
      : undefined;

    showNativeBrowser({
      url: activeTab.url,
      serverId: route.serverId,
      proxyPort: route.proxyPort,
      bounds,
      fingerprint,
    }).catch(() => {});

    const observer = new ResizeObserver(() => {
      if (!containerRef.current || isHidden) return;
      const b = calculateBounds(containerRef.current);
      dispatchBounds(b, false);
    });
    observer.observe(el);

    const handleWindowResize = () => {
      if (!containerRef.current || isHidden) return;
      const b = calculateBounds(containerRef.current);
      dispatchBounds(b, false);
    };
    window.addEventListener('resize', handleWindowResize);

    return () => {
      observer.disconnect();
      window.removeEventListener('resize', handleWindowResize);
      if (rafIdRef.current) cancelAnimationFrame(rafIdRef.current);
      hideNativeBrowser().catch(() => {});
    };
  }, [activeTab.url, route.serverId, route.proxyPort, isHidden, dispatchBounds, fpVersion]);

  // Immediate bounds update when menu opens/closes (Win32 Airspace fix) or fullscreen toggles
  useEffect(() => {
    if (containerRef.current && activeTab.url && !isHidden) {
      const bounds = calculateBounds(containerRef.current);
      dispatchBounds(bounds, true);
    }
  }, [isMenuOpen, isFullscreen, isDeviceMode, isHidden, activeTab.url, dispatchBounds]);

  // Immediate update on resize splitter release
  useEffect(() => {
    if (!isResizing && containerRef.current && activeTab.url && !isHidden) {
      const bounds = calculateBounds(containerRef.current);
      dispatchBounds(bounds, true);
    }
  }, [isResizing, activeTab.url, isHidden, dispatchBounds]);

  // Poll native WebView2 state
  useEffect(() => {
    if (!activeTab.url || isHidden) return;
    let active = true;

    const poll = async () => {
      try {
        const state = await fetchNativeBrowserState();
        if (!active) return;
        if (state.current_url && state.current_url !== currentUrlRef.current) {
          currentUrlRef.current = state.current_url;
          setInputUrl(state.current_url);
          onUpdateUrl(state.current_url);
          onPageChanged?.(state.current_url);
          setTabs((prev) => {
            const current = prev.find((tab) => tab.id === activeTab.id);
            if (!current) return prev;
            const nextTitle = state.title || current.title || getDomainFromUrl(state.current_url);
            // Keep the previous array identity when nothing changed, so the
            // poll does not re-render the whole browser panel every 600 ms.
            if (current.url === state.current_url && current.title === nextTitle) {
              return prev;
            }
            return prev.map((tab) =>
              tab.id === activeTab.id
                ? { ...tab, url: state.current_url, title: nextTitle }
                : tab
            );
          });
        } else if (state.title) {
          setTabs((prev) => {
            const current = prev.find((tab) => tab.id === activeTab.id);
            if (!current || current.title === state.title) return prev;
            return prev.map((tab) =>
              tab.id === activeTab.id ? { ...tab, title: state.title! } : tab
            );
          });
        }
        setCanGoBack(state.can_go_back);
        setCanGoForward(state.can_go_forward);
        setIsLoading(state.is_loading);
        if (typeof state.zoom_level === 'number') {
          setZoomLevel(Math.round(state.zoom_level * 100));
        }
      } catch {
        // Silently ignore
      }
    };

    poll();
    const interval = setInterval(poll, 600);
    return () => {
      active = false;
      clearInterval(interval);
    };
  }, [activeTab.url, activeTab.id, isHidden, onUpdateUrl, setTabs, setInputUrl, onPageChanged]);

  return {
    containerRef,
    canGoBack,
    canGoForward,
    isLoading,
    zoomLevel,
  };
}
