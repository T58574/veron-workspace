import { useState, useEffect } from 'react';
import { BrowserTab } from './types';
import { getDomainFromUrl, normalizeUrl } from './utils';
import { navigateNativeBrowser, sendNativeBrowserAction } from '../../services/api';
import { BrowserTrafficRouting } from '../../services/preferences';
import { resolveRoute } from '../../services/browserRouting';

interface UseBrowserTabsProps {
  initialUrl: string;
  initialServerId: string | null;
  onClose: () => void;
  onUpdateUrl: (url: string) => void;
  onUpdateServerId: (serverId: string | null) => void;
  setIsLoading: (loading: boolean) => void;
  /** The route the traffic takes when the tab has no profile of its own. */
  trafficRouting: BrowserTrafficRouting;
  /** The servers that may carry the traffic. */
  serverIds: string[];
}

export function useBrowserTabs({
  initialUrl,
  initialServerId,
  onClose,
  onUpdateUrl,
  onUpdateServerId,
  setIsLoading,
  trafficRouting,
  serverIds,
}: UseBrowserTabsProps) {
  const [tabs, setTabs] = useState<BrowserTab[]>(() => {
    const startUrl = initialUrl || 'https://github.com';
    return [
      {
        id: 'tab-1',
        url: startUrl,
        title: getDomainFromUrl(startUrl),
        serverId: initialServerId ?? null,
      },
    ];
  });
  const [activeTabId, setActiveTabId] = useState<string>('tab-1');
  const activeTab = tabs.find((t) => t.id === activeTabId) || tabs[0];

  const [inputUrl, setInputUrl] = useState<string>(activeTab.url);
  const [isEditingUrl, setIsEditingUrl] = useState<boolean>(false);

  /**
   * The route of a tab.
   *
   * A profile picked by hand wins over the setting: the setting is the
   * default route of the browser, not an override of the user's choice.
   */
  const routeFor = (serverId: string | null) =>
    resolveRoute(trafficRouting, { serverIds, explicitServerId: serverId });

  // Sync external url changes
  useEffect(() => {
    if (initialUrl && initialUrl !== activeTab.url) {
      setTabs((prev) =>
        prev.map((t) => (t.id === activeTabId ? { ...t, url: initialUrl, title: getDomainFromUrl(initialUrl) } : t))
      );
      setInputUrl(initialUrl);
    }
  }, [initialUrl, activeTabId, activeTab.url]);

  const navigateTo = (target: string) => {
    const valid = normalizeUrl(target);
    if (!valid) return;
    setInputUrl(valid);
    setIsLoading(true);
    setTabs((prev) =>
      prev.map((t) => (t.id === activeTabId ? { ...t, url: valid, title: getDomainFromUrl(valid) } : t))
    );
    onUpdateUrl(valid);
    navigateNativeBrowser(valid, routeFor(activeTab.serverId)).catch(() => {});
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter') {
      navigateTo(inputUrl);
      setIsEditingUrl(false);
    } else if (e.key === 'Escape') {
      setIsEditingUrl(false);
      setInputUrl(activeTab.url);
    }
  };

  const handleBack = () => {
    sendNativeBrowserAction('back').catch(() => {});
  };

  const handleForward = () => {
    sendNativeBrowserAction('forward').catch(() => {});
  };

  const handleReload = () => {
    setIsLoading(true);
    sendNativeBrowserAction('reload').catch(() => {});
  };

  const handleSelectTab = (tabId: string) => {
    if (tabId === activeTabId) return;
    setActiveTabId(tabId);
    const target = tabs.find((t) => t.id === tabId);
    if (target) {
      setInputUrl(target.url);
      onUpdateUrl(target.url);
      onUpdateServerId(target.serverId);
      if (target.url) {
        setIsLoading(true);
        navigateNativeBrowser(target.url, routeFor(target.serverId)).catch(() => {});
      }
    }
  };

  const handleCloseTab = (tabId: string, e: React.MouseEvent) => {
    e.stopPropagation();
    if (tabs.length === 1) {
      onClose();
      return;
    }
    const idx = tabs.findIndex((t) => t.id === tabId);
    const nextTabs = tabs.filter((t) => t.id !== tabId);
    setTabs(nextTabs);
    if (activeTabId === tabId) {
      const nextActive = nextTabs[Math.max(0, idx - 1)] || nextTabs[0];
      setActiveTabId(nextActive.id);
      setInputUrl(nextActive.url);
      onUpdateUrl(nextActive.url);
      onUpdateServerId(nextActive.serverId);
      navigateNativeBrowser(nextActive.url, routeFor(nextActive.serverId)).catch(() => {});
    }
  };

  const handleNewTab = () => {
    const newTab: BrowserTab = {
      id: `tab-${Date.now()}`,
      url: 'https://github.com',
      title: 'GitHub',
      serverId: initialServerId ?? null,
    };
    setTabs((prev) => [...prev, newTab]);
    setActiveTabId(newTab.id);
    setInputUrl(newTab.url);
    onUpdateUrl(newTab.url);
    navigateNativeBrowser(newTab.url, routeFor(newTab.serverId)).catch(() => {});
  };

  const handleSelectProfile = (sid: string | null) => {
    setTabs((prev) =>
      prev.map((t) => (t.id === activeTabId ? { ...t, serverId: sid } : t))
    );
    onUpdateServerId(sid);
    if (activeTab.url) {
      setIsLoading(true);
      navigateNativeBrowser(activeTab.url, routeFor(sid)).catch(() => {});
    }
  };

  return {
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
  };
}
