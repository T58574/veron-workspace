import { useEffect, useRef, useState, useCallback } from 'react';
import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import { WebglAddon } from '@xterm/addon-webgl';
import { WebLinksAddon } from '@xterm/addon-web-links';
import { SearchAddon } from '@xterm/addon-search';
import { SessionInfo } from '../../types';
import { getWsUrl, copyToGlobalClipboard, openBrowserUrl, openNativeBrowser } from '../../services/api';
import { DEFAULT_FONT_FAMILY, VeronTheme } from '../../services/theme';
import { TypeaheadHandler } from '../../utils/typeahead';
import { extractActiveProcess } from '../../utils/sessionUtils';
import { useLatest } from '../../hooks/useLatest';
import { useBrowserPreferences } from '../../hooks/useBrowserPreferences';
import { resolveOpenTarget } from '../../services/browserRouting';
import { TerminalTransport } from './terminalTransport';
import { useTerminalAppearance } from './useTerminalAppearance';
import { isKey } from './terminalKeys';

interface UseTerminalSessionProps {
  session: SessionInfo | undefined;
  activeTheme: VeronTheme;
  fontSize?: number;
  fontFamily?: string;
  lineHeight?: number;
  containerRef: React.RefObject<HTMLDivElement | null>;
  onOpenBrowser?: (url?: string, serverId?: string | null) => void;
  onToast: (msg: string) => void;
  performPasteRef: React.MutableRefObject<() => Promise<void>>;
  openSearch: (initialQuery?: string) => void;
  searchAddonRef: React.MutableRefObject<SearchAddon | null>;
  setSearchMatchIndex: (idx: number) => void;
  setSearchMatchTotal: (count: number) => void;
  checkAwaitingInputOrCompletion: (term: Terminal) => void;
  setCurrentCwd: (cwd: string) => void;
  setIsBelling: (val: boolean) => void;
  activeProcessTitleRef: React.MutableRefObject<string | null>;
  setActiveProcessTitle: (val: string | null) => void;
  onActiveProcessChange?: (sessionId: string, activeProcess: string | null) => void;
  reconnectSignal?: number;
}

export function useTerminalSession({
  session,
  activeTheme,
  fontSize,
  fontFamily,
  lineHeight,
  containerRef,
  onOpenBrowser,
  onToast,
  performPasteRef,
  openSearch,
  searchAddonRef,
  setSearchMatchIndex,
  setSearchMatchTotal,
  checkAwaitingInputOrCompletion,
  setCurrentCwd,
  setIsBelling,
  activeProcessTitleRef,
  setActiveProcessTitle,
  onActiveProcessChange,
  reconnectSignal,
}: UseTerminalSessionProps) {
  const termRef = useRef<Terminal | null>(null);
  const fitAddonRef = useRef<FitAddon | null>(null);
  const transportRef = useRef<TerminalTransport | null>(null);
  const typeaheadRef = useRef<TypeaheadHandler | null>(null);

  const [isScrolledUp, setIsScrolledUp] = useState(false);
  const [linesScrolledUp, setLinesScrolledUp] = useState(0);

  const onOpenBrowserRef = useLatest(onOpenBrowser);
  const onToastRef = useLatest(onToast);
  const onActiveProcessChangeRef = useLatest(onActiveProcessChange);

  // The settings of the browser decide where a link opens. They are read
  // through a ref: the terminal effect must not restart when they change.
  const browserPreferences = useBrowserPreferences();
  const browserPreferencesRef = useLatest(browserPreferences);

  // The socket lifecycle effect only depends on the session id, so the
  // `session` object it closes over is frozen at mount time. A dead session
  // would therefore still trigger ten reconnect attempts. This ref always
  // holds the current liveness.
  const sessionAliveRef = useRef(true);
  useEffect(() => {
    sessionAliveRef.current = session?.is_alive !== false;
  }, [session?.is_alive]);

  // A successful auto-reconnect signals the transport to resurrect the socket
  // if it had closed while the SSH process was dead.
  useEffect(() => {
    if (!reconnectSignal) return;
    transportRef.current?.reconnect();
  }, [reconnectSignal]);

  // Whether the pane is currently on screen. Panes outside the active grid
  // layout stay mounted but hidden, and the screen analysis can be skipped
  // for them.
  const isVisibleRef = useRef(true);

  // The terminal effect below must only re-run when the session changes, but
  // it reads a lot of current values. They are read through refs so the
  // effect keeps its single, correct dependency.
  const sessionRef = useLatest(session);
  const fontSizeRef = useLatest(fontSize);
  const lineHeightRef = useLatest(lineHeight);
  const activeThemeRef = useLatest(activeTheme);
  const openSearchRef = useLatest(openSearch);
  const checkAwaitingInputOrCompletionRef = useLatest(checkAwaitingInputOrCompletion);

  const handleScrollToBottom = useCallback(() => {
    if (termRef.current) {
      termRef.current.scrollToBottom();
      termRef.current.focus();
      setIsScrolledUp(false);
      setLinesScrolledUp(0);
    }
  }, []);

  useEffect(() => {
    const currentSession = sessionRef.current;
    if (!containerRef.current || !currentSession) return;

    const handleLinkActivation = (_event: MouseEvent, uri: string) => {
      const display = uri.length > 40 ? `${uri.slice(0, 37)}...` : uri;
      // The settings of the browser decide where the link opens: inside the
      // built-in browser or outside it.
      const target = resolveOpenTarget(uri, browserPreferencesRef.current, {
        isRemoteSession: !!currentSession.server_id,
      });
      if (target === 'veron' && onOpenBrowserRef.current) {
        onOpenBrowserRef.current(uri, currentSession.server_id || null);
        onToastRef.current?.(`Opened in Veron Browser: ${display}`);
      } else {
        // Outside the built-in browser: the external Chromium, with the route
        // of the session. Without a Chromium on the machine the link still
        // opens, in the browser of the system.
        openNativeBrowser(uri, { serverId: currentSession.server_id || null }).catch(() => {
          openBrowserUrl(uri);
        });
        onToastRef.current?.(`Opened ${display}`);
      }
    };

    const term = new Terminal({
      cursorBlink: false,
      cursorStyle: 'bar',
      cursorWidth: 2,
      cursorInactiveStyle: 'none',
      fontSize: fontSizeRef.current ?? 13,
      fontFamily: DEFAULT_FONT_FAMILY,
      lineHeight: lineHeightRef.current ?? 1.25,
      allowProposedApi: true,
      linkHandler: {
        activate: (event: MouseEvent, uri: string) => {
          handleLinkActivation(event, uri);
        },
      },
      windowsPty: {
        backend: 'conpty',
      },
      scrollback: 10000,
      scrollOnUserInput: true,
      smoothScrollDuration: 0,
      theme: { ...activeThemeRef.current.xterm, cursor: 'rgba(0, 0, 0, 0)' },
    });

    const fitAddon = new FitAddon();
    term.loadAddon(fitAddon);

    const webLinksAddon = new WebLinksAddon((event: MouseEvent, uri: string) => {
      handleLinkActivation(event, uri);
    });
    term.loadAddon(webLinksAddon);

    const searchAddon = new SearchAddon();
    term.loadAddon(searchAddon);
    searchAddonRef.current = searchAddon;

    searchAddon.onDidChangeResults((e) => {
      setSearchMatchIndex(e.resultIndex);
      setSearchMatchTotal(e.resultCount);
    });

    // OSC 7 (Working Directory notification from shell)
    term.parser.registerOscHandler(7, (data) => {
      try {
        let uri = data;
        if (uri.startsWith('file://')) {
          uri = uri.slice(7);
          const slashIdx = uri.indexOf('/');
          if (slashIdx !== -1) {
            uri = uri.slice(slashIdx);
          }
          let decoded = decodeURIComponent(uri);
          if (decoded.startsWith('/') && decoded.length > 2 && decoded[2] === ':') {
            decoded = decoded.slice(1);
          }
          const isWindowsPath = /^[a-zA-Z]:/.test(decoded);
          if (isWindowsPath) {
            decoded = decoded.replace(/\//g, '\\');
          }
          if (decoded) {
            setCurrentCwd(decoded);
          }
        }
      } catch {
        // A malformed OSC 7 payload must not break the terminal.
      }
      return true;
    });

    term.open(containerRef.current);

    // The WebGL renderer is attached lazily. Every mounted pane holds a
    // WebGL context, and the browser only grants a limited number of them,
    // so a pane that is not on screen gives its context back and takes a
    // new one when it comes back. Disposing the addon makes xterm fall back
    // to its DOM renderer, which keeps the terminal readable in the meantime.
    let webglAddon: WebglAddon | null = null;
    const attachWebgl = () => {
      if (webglAddon) return;
      try {
        const addon = new WebglAddon();
        addon.onContextLoss(() => addon.dispose());
        term.loadAddon(addon);
        webglAddon = addon;
      } catch {
        // No WebGL available: the DOM renderer stays in place.
      }
    };
    const detachWebgl = () => {
      if (!webglAddon) return;
      webglAddon.dispose();
      webglAddon = null;
    };

    // A pane can start out hidden — a session of a workspace that is not
    // the active one.
    const initialRect = containerRef.current.getBoundingClientRect();
    const initiallyVisible = initialRect.width > 40 && initialRect.height > 40;
    isVisibleRef.current = initiallyVisible;
    if (initiallyVisible) {
      attachWebgl();
    }

    try {
      fitAddon.fit();
    } catch {}

    if (typeof document !== 'undefined' && document.fonts) {
      document.fonts.ready.then(() => {
        try {
          fitAddon.fit();
          term.refresh(0, Math.max((term.rows || 1) - 1, 0));
        } catch {}
      });
    }

    // Key handlers for terminal shortcuts
    term.attachCustomKeyEventHandler((event: KeyboardEvent) => {
      if (event.type === 'keydown') {
        const isCKey = isKey(event, 'c');
        const isVKey = isKey(event, 'v');

        if (event.key === 'Enter' && (event.ctrlKey || event.shiftKey)) {
          event.preventDefault();
          transportRef.current?.sendInput('\n');
          return false;
        }

        if (
          (event.ctrlKey || event.metaKey) &&
          isCKey &&
          !event.altKey &&
          !event.shiftKey
        ) {
          if (term.hasSelection()) {
            const selection = term.getSelection();
            if (selection) {
              copyToGlobalClipboard(selection);
              onToastRef.current?.('Copied to clipboard');
              return false;
            }
          }
          return true;
        }

        if ((event.ctrlKey || event.metaKey) && event.shiftKey && isCKey) {
          if (term.hasSelection()) {
            const selection = term.getSelection();
            if (selection) {
              copyToGlobalClipboard(selection);
              onToastRef.current?.('Copied to clipboard');
            }
          }
          return false;
        }

        if (event.key === 'Enter' && !event.ctrlKey && !event.shiftKey && !event.altKey) {
          if (term.hasSelection()) {
            const selection = term.getSelection();
            if (selection) {
              event.preventDefault();
              copyToGlobalClipboard(selection);
              term.clearSelection();
              onToastRef.current?.('Copied to clipboard');
              return false;
            }
          }
        }

        const isPasteKey =
          ((event.ctrlKey || event.metaKey) && isVKey && !event.altKey) ||
          (event.shiftKey && event.key === 'Insert');

        if (isPasteKey) {
          event.preventDefault();
          performPasteRef.current();
          return false;
        }

        const isTKey = isKey(event, 't');
        const isDKey = isKey(event, 'd');
        if ((event.ctrlKey || event.metaKey) && event.shiftKey && (isTKey || isDKey)) {
          return false;
        }

        if (event.altKey) {
          const isQuadrant = event.key >= '1' && event.key <= '6';
          const isAction = event.key.toLowerCase() === 'w' || event.key.toLowerCase() === 'm';
          if (isQuadrant || isAction) {
            return false;
          }
        }

        const isFKey = isKey(event, 'f');
        if ((event.ctrlKey || event.metaKey) && isFKey && !event.altKey && !event.shiftKey) {
          event.preventDefault();
          const sel = term.getSelection()?.trim();
          openSearchRef.current(sel || undefined);
          return false;
        }

        if (event.shiftKey && event.key === 'PageUp') {
          term.scrollPages(-1);
          return false;
        }
        if (event.shiftKey && event.key === 'PageDown') {
          term.scrollPages(1);
          return false;
        }
        if (event.shiftKey && event.key === 'End') {
          term.scrollToBottom();
          return false;
        }
        if (event.shiftKey && event.key === 'Home') {
          term.scrollToTop();
          return false;
        }
      }
      return true;
    });

    termRef.current = term;
    fitAddonRef.current = fitAddon;

    const typeahead = new TypeaheadHandler(term, (data) => {
      transportRef.current?.sendInput(data);
    });
    if (activeProcessTitleRef.current) {
      typeahead.setActiveProcess(activeProcessTitleRef.current);
    }
    typeaheadRef.current = typeahead;

    let isDisposed = false;
    let resizeTimeout: any = null;
    let checkInputTimer: any = null;
    let lastThrottledCheck = 0;
    let isHistoryPending = false;
    let hiddenChunks: (string | Uint8Array)[] = [];
    let hiddenFlushTimer: ReturnType<typeof setTimeout> | null = null;

    const flushHiddenChunks = () => {
      if (hiddenFlushTimer) {
        clearTimeout(hiddenFlushTimer);
        hiddenFlushTimer = null;
      }
      if (hiddenChunks.length === 0 || isDisposed) return;
      const pending = hiddenChunks;
      hiddenChunks = [];
      for (let i = 0; i < pending.length; i++) {
        term.write(pending[i]);
      }
    };

    const safeFit = () => {
      if (isDisposed || !containerRef.current) return;
      const { clientWidth, clientHeight } = containerRef.current;
      if (clientWidth < 40 || clientHeight < 40) return;

      const buffer = term.buffer.active;
      const wasAtBottom = buffer.viewportY >= buffer.baseY - 1;

      try {
        fitAddon.fit();
        if (wasAtBottom) {
          term.scrollToBottom();
        }
      } catch {}
    };

    // The socket, the reconnect policy and the frames belong to the
    // transport: the pane writes to the terminal and leaves the wire alone.
    const transport = new TerminalTransport({
      sessionId: currentSession.id,
      createSocket: (id) => new WebSocket(getWsUrl(id)),
      isSessionAlive: () => sessionAliveRef.current,
      getSize: () => {
        const current = termRef.current;
        return current ? { rows: current.rows, cols: current.cols } : null;
      },
      onOpen: (isReconnect) => {
        // A reconnect replays the scrollback: the terminal starts over.
        if (isReconnect) {
          term.reset();
        }
      },
      onReady: () => {
        safeFit();
      },
      onMessage: (payload, isHistory) => {
        const onWriteDone = () => {
          if (isHistoryPending) {
            isHistoryPending = false;
            term.scrollToBottom();
          }

          // A hidden pane still receives and stores its output, but the
          // screen analysis is expensive and nobody is looking at it.
          if (!isVisibleRef.current) {
            return;
          }

          const now = Date.now();
          if (now - lastThrottledCheck > 150) {
            lastThrottledCheck = now;
            checkAwaitingInputOrCompletionRef.current(term);
          } else {
            if (checkInputTimer) clearTimeout(checkInputTimer);
            checkInputTimer = setTimeout(() => {
              checkAwaitingInputOrCompletionRef.current(term);
            }, 160);
          }
        };

        const rawWrite = (chunk: string | Uint8Array) => {
          if (!isVisibleRef.current) {
            hiddenChunks.push(chunk);
            if (hiddenChunks.length >= 64) {
              flushHiddenChunks();
            } else if (!hiddenFlushTimer) {
              hiddenFlushTimer = setTimeout(flushHiddenChunks, 200);
            }
            return;
          }
          term.write(chunk, onWriteDone);
        };

        if (isHistory) {
          // The replayed scrollback ends at the bottom of the buffer.
          isHistoryPending = true;
          rawWrite(payload);
        } else {
          typeahead.handleServerOutput(payload, rawWrite);
        }
      },
    });
    transportRef.current = transport;
    transport.start();

    term.onData((data) => {
      typeahead.handleUserInput(data);
    });

    term.onTitleChange((title) => {
      if (isDisposed) return;
      const detected = extractActiveProcess(title);
      if (detected !== activeProcessTitleRef.current) {
        activeProcessTitleRef.current = detected;
        setActiveProcessTitle(detected);
        typeaheadRef.current?.setActiveProcess(detected);
        if (session?.id) {
          onActiveProcessChangeRef.current?.(currentSession.id, detected);
        }
      }
    });

    term.onBell(() => {
      setIsBelling(true);
      setTimeout(() => setIsBelling(false), 600);
    });

    term.onScroll(() => {
      if (isDisposed) return;
      const buffer = term.buffer.active;
      const dist = buffer.baseY - buffer.viewportY;
      setIsScrolledUp(dist > 2);
      setLinesScrolledUp(dist > 2 ? dist : 0);
    });

    term.onResize(({ rows, cols }) => {
      transportRef.current?.sendResize(rows, cols);
    });

    const resizeObserver = new ResizeObserver((entries) => {
      const rect = entries[0]?.contentRect;
      // The grid keeps every pane mounted and hides the inactive ones, so
      // the pane learns its visibility from its own size.
      const visible = !!rect && rect.width > 40 && rect.height > 40;
      if (visible !== isVisibleRef.current) {
        isVisibleRef.current = visible;
        if (visible) {
          flushHiddenChunks();
          // Take a WebGL context back now that the pane is on screen.
          attachWebgl();
        } else {
          // Give it back: the browser only grants a limited number.
          detachWebgl();
        }
      }
      if (resizeTimeout) clearTimeout(resizeTimeout);
      resizeTimeout = setTimeout(() => {
        safeFit();
      }, 50);
    });
    resizeObserver.observe(containerRef.current);

    return () => {
      isDisposed = true;
      clearTimeout(checkInputTimer);
      clearTimeout(resizeTimeout);
      if (hiddenFlushTimer) clearTimeout(hiddenFlushTimer);
      flushHiddenChunks();
      resizeObserver.disconnect();
      transport.dispose();
      transportRef.current = null;
      typeahead.dispose();
      typeaheadRef.current = null;
      detachWebgl();
      term.dispose();
      termRef.current = null;
      fitAddonRef.current = null;
    };
  }, [
    session?.id,
    sessionRef,
    fontSizeRef,
    lineHeightRef,
    activeThemeRef,
    openSearchRef,
    checkAwaitingInputOrCompletionRef,
    containerRef,
    searchAddonRef,
    activeProcessTitleRef,
    performPasteRef,
    onOpenBrowserRef,
    browserPreferencesRef,
    onToastRef,
    onActiveProcessChangeRef,
    setSearchMatchIndex,
    setSearchMatchTotal,
    setCurrentCwd,
    setIsBelling,
    setActiveProcessTitle,
  ]);

  // Sync theme
  useTerminalAppearance({
    termRef,
    fitAddonRef,
    activeTheme,
    fontSize,
    fontFamily,
    lineHeight,
    // The pane draws a gliding cursor of its own.
    hideCursor: true,
  });

  return {
    termRef,
    fitAddonRef,
    transportRef,
    isScrolledUp,
    linesScrolledUp,
    handleScrollToBottom,
  };
}
