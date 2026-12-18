import React, { useState, useEffect, useRef, useCallback } from 'react';
import {
  openNativeBrowser,
  copyToGlobalClipboard,
  openBrowserDownloadsFolder,
  sendNativeBrowserAction,
  sendSessionInput,
  getAgyHubStatus,
  startAgyHub,
  stopAgyHub,
} from '../services/api';
import { loadServers } from '../services/serverRegistry';
import { useServers, useUniqueServers } from '../hooks/useServers';
import { useI18n } from '../i18n';
import { useBrowserPreferences } from '../hooks/useBrowserPreferences';
import { useLatest } from '../hooks/useLatest';
import { resolveRoute } from '../services/browserRouting';
import { getDomainFromUrl } from './browser/utils';
import { BrowserTabsBar } from './browser/BrowserTabsBar';
import { BrowserToolbar } from './browser/BrowserToolbar';
import { BrowserMenu } from './browser/BrowserMenu';
import { BrowserEmptyState } from './browser/BrowserEmptyState';
import { useBrowserTabs } from './browser/useBrowserTabs';
import { useNativeBrowserSync } from './browser/useNativeBrowserSync';

export interface BrowserPaneProps {
  url: string;
  serverId: string | null;
  onClose: () => void;
  onUpdateUrl: (url: string) => void;
  onUpdateServerId: (serverId: string | null) => void;
  onToast?: (msg: string) => void;
  isResizing?: boolean;
  isOccluded?: boolean;
  onToggleFullscreen?: () => void;
  isFullscreen?: boolean;
  onOpenSettings?: (tab?: string) => void;
  activeSessionId?: string | null;
}

export const BrowserPane: React.FC<BrowserPaneProps> = ({
  url,
  serverId,
  onClose,
  onUpdateUrl,
  onUpdateServerId,
  onToast,
  isResizing = false,
  isOccluded = false,
  onToggleFullscreen,
  isFullscreen: externalIsFullscreen,
  onOpenSettings,
  activeSessionId,
}) => {
  const { t, interpolate } = useI18n();

  // The preferences of the browser are live: a change in the settings takes
  // effect at once, not the next time the browser is opened.
  const browserPreferences = useBrowserPreferences();

  // Address bar & utility states
  const [isCopied, setIsCopied] = useState<boolean>(false);
  const allServers = useServers();
  const servers = useUniqueServers();
  const [isMenuOpen, setIsMenuOpen] = useState<boolean>(false);
  const [menuSubView, setMenuSubView] = useState<'main' | 'proxy'>('main');
  const [isDeviceMode, setIsDeviceMode] = useState<boolean>(false);
  const [isAgyHubLoading, setIsAgyHubLoading] = useState<boolean>(false);
  const [isAgyHubRunning, setIsAgyHubRunning] = useState<boolean>(false);

  // Fullscreen state
  const [internalFullscreen, setInternalFullscreen] = useState<boolean>(false);
  const isFullscreen = externalIsFullscreen ?? internalFullscreen;

  const menuRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  // Multi-tab and navigation state
  const [localLoading, setLocalLoading] = useState(false);
  const {
    tabs,
    setTabs,
    activeTabId,
    activeTab,
    inputUrl,
    setInputUrl,
    isEditingUrl,
    setIsEditingUrl,
    navigateTo,
    handleKeyDown,
    handleBack,
    handleForward,
    handleReload,
    handleSelectTab,
    handleCloseTab,
    handleNewTab,
    handleSelectProfile,
  } = useBrowserTabs({
    initialUrl: url,
    initialServerId: serverId,
    onClose,
    onUpdateUrl,
    onUpdateServerId,
    setIsLoading: setLocalLoading,
    trafficRouting: browserPreferences.trafficRouting,
    serverIds: servers.map((s) => s.id),
  });

  /**
   * The route of the traffic of the browser.
   *
   * A profile picked by hand wins over the setting: the setting is the
   * default route, not an override of the user's choice.
   */
  const route = resolveRoute(browserPreferences.trafficRouting, {
    serverIds: servers.map((s) => s.id),
    explicitServerId: activeTab?.serverId ?? null,
  });

  /**
   * Tells the agent which page is open.
   *
   * The clipboard is only touched when the user asks for it: an automatic
   * annotation must not overwrite what the user copied.
   */
  const sanitizeForTerminal = (raw: string): string =>
    // Strip ASCII/C1 control chars (including \r, \n, ESC) so an untrusted
    // webpage title or URL can never inject terminal commands or escape codes.
    Array.from(raw, (ch) => {
      const code = ch.charCodeAt(0);
      return code <= 0x1f || (code >= 0x7f && code <= 0x9f) ? ' ' : ch;
    })
      .join('')
      .replace(/\s+/g, ' ')
      .trim();

  const shellSingleQuote = (raw: string): string => `'${raw.replace(/'/g, "'\\''")}'`;

  const attachPageToAgent = async (pageUrl: string, copyToClipboard: boolean) => {
    const title = sanitizeForTerminal(activeTab.title || getDomainFromUrl(pageUrl));
    const safeUrl = sanitizeForTerminal(pageUrl);
    const annotationText = `[${interpolate(t.browser.annotationPrompt, { title, url: safeUrl })}] `;
    try {
      if (copyToClipboard) {
        await copyToGlobalClipboard(safeUrl);
      }
      if (activeSessionId) {
        await sendSessionInput(activeSessionId, annotationText);
        onToast?.(interpolate(t.browser.annotationAttached, { title }));
      } else {
        onToast?.(interpolate(t.browser.pageLinkCopied, { title }));
      }
    } catch {
      onToast?.(t.browser.urlCopied);
    }
  };

  const handleAnnotate = async () => {
    const target = activeTab.url || inputUrl;
    if (!target) return;
    await attachPageToAgent(target, true);
  };

  /**
   * The page changed: in the mode "always" the agent learns about it at once.
   *
   * The handler is stable: the poll of the browser listens to it, and a new
   * identity on every render would tear the poll down and restart it.
   */
  const attachPageRef = useLatest(attachPageToAgent);
  const annotationModeRef = useLatest(browserPreferences.annotationScreenshots);
  const handlePageChanged = useCallback(
    (pageUrl: string) => {
      if (annotationModeRef.current !== 'always') return;
      attachPageRef.current(pageUrl, false).catch(() => {});
    },
    [annotationModeRef, attachPageRef]
  );

  // Synchronize native WebView2 child process and bounds
  const {
    containerRef,
    canGoBack,
    canGoForward,
    isLoading: nativeLoading,
    zoomLevel,
  } = useNativeBrowserSync({
    activeTab,
    isHidden: isOccluded,
    isMenuOpen,
    isFullscreen,
    isDeviceMode,
    isResizing,
    onUpdateUrl,
    setTabs,
    setInputUrl,
    route,
    onPageChanged: handlePageChanged,
  });

  useEffect(() => {
    if (!nativeLoading) {
      setLocalLoading(false);
    }
  }, [nativeLoading, activeTab.url]);

  const isLoading = localLoading || nativeLoading;

  // Ctrl+F opens the find bar inside the page. The terminal has its own
  // search and handles the shortcut itself, so the panes are skipped.
  useEffect(() => {
    const handleFindShortcut = (event: KeyboardEvent) => {
      if (!event.ctrlKey && !event.metaKey) return;
      if (event.altKey || event.shiftKey) return;
      if (event.key.toLowerCase() !== 'f' && event.code !== 'KeyF') return;

      const target = event.target as HTMLElement | null;
      if (target?.closest?.('.xterm')) return;

      event.preventDefault();
      sendNativeBrowserAction('find').catch(() => {});
    };

    window.addEventListener('keydown', handleFindShortcut);
    return () => window.removeEventListener('keydown', handleFindShortcut);
  }, []);

  // The servers for the proxy routing. The registry knows which of them are
  // the same machine: every machine has one browser profile.
  useEffect(() => {
    loadServers().catch(() => {});
  }, []);

  // Close dropdown on outside click
  useEffect(() => {
    if (!isMenuOpen) return;
    const handleOutsideClick = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        setIsMenuOpen(false);
        setMenuSubView('main');
      }
    };
    window.addEventListener('mousedown', handleOutsideClick);
    return () => window.removeEventListener('mousedown', handleOutsideClick);
  }, [isMenuOpen]);

  const handleCopy = async () => {
    const target = activeTab.url || inputUrl;
    if (!target) return;
    const ok = await copyToGlobalClipboard(target);
    if (ok) {
      setIsCopied(true);
      setTimeout(() => setIsCopied(false), 1500);
      onToast?.(t.common.copied);
    }
  };

  const handleOpenExternal = async () => {
    try {
      const target = activeTab.url || 'https://www.google.com';
      await openNativeBrowser(target, {
        serverId: route.serverId,
        proxyPort: route.proxyPort,
      });
      onToast?.(activeTab.serverId ? t.browser.externalChromiumSocks : t.browser.externalChromium);
    } catch (e: any) {
      onToast?.(interpolate(t.browser.launchFailed, { error: e?.message || String(e) }));
    }
  };

  const handleAgentShare = async () => {
    const target = activeTab.url || inputUrl;
    if (!target) return;
    const title = sanitizeForTerminal(activeTab.title || getDomainFromUrl(target));
    const safeUrl = sanitizeForTerminal(target);
    const promptBody = sanitizeForTerminal(interpolate(t.browser.agentPrompt, { title, url: safeUrl }));
    const prompt = `agy ${shellSingleQuote(promptBody)}\n`;
    try {
      await copyToGlobalClipboard(safeUrl);
      if (activeSessionId) {
        await sendSessionInput(activeSessionId, prompt);
        onToast?.(t.browser.taskSentToAgent);
      } else {
        onToast?.(interpolate(t.browser.commandCopied, { title }));
      }
    } catch {
      onToast?.(t.browser.urlCopied);
    }
  };

  const handleToggleFullscreen = () => {
    if (onToggleFullscreen) {
      onToggleFullscreen();
    } else {
      setInternalFullscreen((prev) => !prev);
    }
  };

  const activeServer =
    allServers.find((s) => s.id === activeTab.serverId) ??
    servers.find((s) => s.id === activeTab.serverId);
  const hubServer =
    activeServer ??
    allServers.find((s) => s.id === route.serverId) ??
    servers[0] ??
    null;
  const hubTargetLabel = hubServer
    ? `${hubServer.user}@${hubServer.name}`
    : '';

  const hubServerId = hubServer?.id ?? null;

  useEffect(() => {
    if (!hubServerId) {
      setIsAgyHubRunning(false);
      return;
    }
    let cancelled = false;
    getAgyHubStatus(hubServerId)
      .then((res) => {
        if (!cancelled) setIsAgyHubRunning(res.running);
      })
      .catch(() => {
        if (!cancelled) setIsAgyHubRunning(false);
      });
    return () => {
      cancelled = true;
    };
  }, [hubServerId]);

  const handleOpenAgyHub = async () => {
    if (!hubServer || isAgyHubLoading) return;
    setIsAgyHubLoading(true);
    onToast?.(interpolate(t.browser.agyHubStarting, { target: hubTargetLabel }));
    try {
      const res = await startAgyHub(hubServer.id);
      setIsAgyHubRunning(res.running);
      if (res.url) {
        navigateTo(res.url);
        onToast?.(
          interpolate(t.browser.agyHubOpened, {
            target: hubTargetLabel,
            port: String(res.local_port ?? res.remote_port ?? ''),
          })
        );
      }
    } catch (e: unknown) {
      const msg = e instanceof Error ? e.message : String(e);
      onToast?.(interpolate(t.browser.agyHubFailed, { error: msg }));
    } finally {
      setIsAgyHubLoading(false);
    }
  };

  const handleStopAgyHub = async () => {
    if (!hubServer || isAgyHubLoading) return;
    setIsAgyHubLoading(true);
    try {
      await stopAgyHub(hubServer.id);
      setIsAgyHubRunning(false);
      onToast?.(interpolate(t.browser.agyHubStopped, { target: hubTargetLabel }));
    } catch (e: unknown) {
      const msg = e instanceof Error ? e.message : String(e);
      onToast?.(interpolate(t.browser.agyHubFailed, { error: msg }));
    } finally {
      setIsAgyHubLoading(false);
    }
  };

  const isHttps = activeTab.url.toLowerCase().startsWith('https://');
  const currentDomain = getDomainFromUrl(activeTab.url || inputUrl);
  // The address bar shows the domain, or the whole URL when the preference
  // says so (redacting `#t=` AGY Hub sign-in tokens from visual display).
  const safeFullUrl = activeTab.url.replace(/#t=[^&\s]+/, '#t=••••');
  const displayUrl = browserPreferences.showFullUrl ? safeFullUrl : currentDomain;

  return (
    <div
      className={`flex flex-col flex-1 min-w-0 min-h-0 overflow-hidden select-none text-veron-text transition-all duration-200 ${
        isFullscreen
          ? 'fixed inset-0 z-50 rounded-none bg-veron-bg border-none shadow-pop'
          : 'relative rounded-2xl bg-veron-card shadow-card border border-veron-border hover:border-veron-borderStrong'
      }`}
    >
      {/* 1. Tabs Header */}
      <BrowserTabsBar
        tabs={tabs}
        activeTabId={activeTabId}
        onSelectTab={handleSelectTab}
        onCloseTab={handleCloseTab}
        onNewTab={handleNewTab}
        isFullscreen={isFullscreen}
        onToggleFullscreen={handleToggleFullscreen}
        onClose={onClose}
      />

      {/* 2. Navigation Toolbar */}
      <BrowserToolbar
        canGoBack={canGoBack}
        canGoForward={canGoForward}
        isLoading={isLoading}
        onBack={handleBack}
        onForward={handleForward}
        onReload={handleReload}
        onAnnotate={handleAnnotate}
        canAnnotate={browserPreferences.annotationScreenshots !== 'disabled'}
        isHttps={isHttps}
        isEditingUrl={isEditingUrl}
        setIsEditingUrl={setIsEditingUrl}
        inputUrl={inputUrl}
        setInputUrl={setInputUrl}
        onKeyDown={handleKeyDown}
        activeTabUrl={activeTab.url}
        displayUrl={displayUrl}
        isCopied={isCopied}
        onCopy={handleCopy}
        onAgentShare={handleAgentShare}
        canOpenAgyHub={hubServer !== null}
        agyHubTargetName={hubTargetLabel}
        isAgyHubLoading={isAgyHubLoading}
        isAgyHubRunning={isAgyHubRunning}
        onOpenAgyHub={handleOpenAgyHub}
        onStopAgyHub={handleStopAgyHub}
        isMenuOpen={isMenuOpen}
        onToggleMenu={() => setIsMenuOpen((prev) => !prev)}
        menuRef={menuRef}
        inputRef={inputRef}
      >
        <BrowserMenu
          isOpen={isMenuOpen}
          subView={menuSubView}
          onClose={() => {
            setIsMenuOpen(false);
            setMenuSubView('main');
          }}
          setSubView={setMenuSubView}
          onOpenSearch={() => {
            // The page is not part of the React DOM, so the find bar has to
            // be opened inside the webview.
            sendNativeBrowserAction('find').catch(() => {});
            setIsMenuOpen(false);
          }}
          zoomLevel={zoomLevel}
          onZoomIn={() => {
            const next = Math.min(200, zoomLevel + 10);
            sendNativeBrowserAction('set_zoom', next / 100).catch(() => {});
            onToast?.(interpolate(t.browser.zoomValue, { zoom: next }));
          }}
          onZoomOut={() => {
            const next = Math.max(50, zoomLevel - 10);
            sendNativeBrowserAction('set_zoom', next / 100).catch(() => {});
            onToast?.(interpolate(t.browser.zoomValue, { zoom: next }));
          }}
          onZoomReset={() => {
            sendNativeBrowserAction('set_zoom', 1).catch(() => {});
            onToast?.(t.browser.zoomResetDone);
          }}
          isDeviceMode={isDeviceMode}
          onToggleDeviceMode={() => setIsDeviceMode((prev) => !prev)}
          onPrint={() => {
            sendNativeBrowserAction('print').catch(() => {});
            onToast?.(t.browser.printRequested);
            setIsMenuOpen(false);
          }}
          onOpenDownloads={async () => {
            try {
              await openBrowserDownloadsFolder();
              onToast?.(t.browser.downloadsOpened);
            } catch {
              onToast?.(t.browser.openFolderFailed);
            }
            setIsMenuOpen(false);
          }}
          onClearBrowsingData={() => {
            sendNativeBrowserAction('clear_data').catch(() => {});
            onToast?.(t.browser.dataCleared);
            setIsMenuOpen(false);
          }}
          onOpenSettings={onOpenSettings}
          activeServer={activeServer}
          activeTabServerId={activeTab.serverId}
          servers={servers}
          onSelectProfile={(sid) => {
            handleSelectProfile(sid);
            setIsMenuOpen(false);
            setMenuSubView('main');
          }}
          onOpenExternal={handleOpenExternal}
          onToast={onToast}
        />
      </BrowserToolbar>

      {isLoading && (
        <div className="h-[2px] w-full bg-veron-border/40 overflow-hidden shrink-0">
          <div className="h-full bg-accent animate-pulse w-full" />
        </div>
      )}

      {/* 4. Native Child WebView Area */}
      <div
        ref={containerRef}
        style={{
          marginRight: isMenuOpen ? '272px' : '0px',
          maxWidth: isDeviceMode ? '390px' : '100%',
          transition: 'margin-right 120ms ease-out',
        }}
        className="flex-1 w-full min-h-0 relative bg-veron-bg rounded-b-2xl overflow-hidden mx-auto"
      >
        {!activeTab.url && (
          <BrowserEmptyState
            onNavigate={navigateTo}
            onOpenExternal={handleOpenExternal}
            agyHubTargetName={hubServer ? hubTargetLabel : undefined}
            isAgyHubLoading={isAgyHubLoading}
            onOpenAgyHub={hubServer ? handleOpenAgyHub : undefined}
          />
        )}
      </div>
    </div>
  );
};
