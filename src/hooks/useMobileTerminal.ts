import { useEffect, useRef, useState, useCallback } from 'react';
import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import { WebLinksAddon } from '@xterm/addon-web-links';
import { SessionInfo } from '../types';
import { getWsUrl, copyToGlobalClipboard, readFromGlobalClipboard, openBrowserUrl } from '../services/api';
import { DEFAULT_FONT_FAMILY, VeronTheme } from '../services/theme';
import { attachKineticTouchScroll, TouchScrollController } from '../utils/touchScroll';
import { useLatest } from './useLatest';
import { TerminalTransport } from '../components/terminal/terminalTransport';
import { useTerminalAppearance } from '../components/terminal/useTerminalAppearance';
import { isKey } from '../components/terminal/terminalKeys';

interface UseMobileTerminalProps {
  activeSession?: SessionInfo;
  activeTheme: VeronTheme;
  fontFamily?: string;
  fontSize?: number;
  lineHeight?: number;
}

export function useMobileTerminal({
  activeSession,
  activeTheme,
  fontFamily,
  fontSize,
  lineHeight,
}: UseMobileTerminalProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<Terminal | null>(null);
  const fitAddonRef = useRef<FitAddon | null>(null);
  const transportRef = useRef<TerminalTransport | null>(null);

  // The socket lifecycle effect only depends on the session id, so the
  // `activeSession` it closes over is frozen at mount time. This ref always
  // holds the current liveness, so a dead session stops reconnecting.
  const sessionAliveRef = useRef(true);
  useEffect(() => {
    sessionAliveRef.current = activeSession?.is_alive !== false;
  }, [activeSession?.is_alive]);

  // The terminal effect must only re-run when the session changes, so the
  // current values it reads are read through refs.
  const activeSessionRef = useLatest(activeSession);
  const fontSizeRef = useLatest(fontSize);
  const lineHeightRef = useLatest(lineHeight);
  const activeThemeRef = useLatest(activeTheme);

  const [viewportHeight, setViewportHeight] = useState<number>(window.innerHeight);
  const [isScrolledUp, setIsScrolledUp] = useState(false);
  const stopMomentumRef = useRef<() => void>(() => {});

  useEffect(() => {
    const handleViewportChange = () => {
      if (window.visualViewport) {
        setViewportHeight(window.visualViewport.height);
        try {
          fitAddonRef.current?.fit();
        } catch {}
      }
    };

    if (window.visualViewport) {
      window.visualViewport.addEventListener('resize', handleViewportChange);
      window.visualViewport.addEventListener('scroll', handleViewportChange);
    }

    return () => {
      if (window.visualViewport) {
        window.visualViewport.removeEventListener('resize', handleViewportChange);
        window.visualViewport.removeEventListener('scroll', handleViewportChange);
      }
    };
  }, []);

  useEffect(() => {
    const currentSession = activeSessionRef.current;
    if (!containerRef.current || !currentSession) return;

    const handleLinkActivation = (uri: string) => {
      openBrowserUrl(uri);
    };

    const term = new Terminal({
      cursorBlink: true,
      fontSize: fontSizeRef.current ?? 12,
      fontFamily: DEFAULT_FONT_FAMILY,
      lineHeight: lineHeightRef.current ?? 1.2,
      scrollback: 10000,
      scrollOnUserInput: true,
      smoothScrollDuration: 0,
      linkHandler: {
        activate: (_event: MouseEvent, uri: string) => {
          handleLinkActivation(uri);
        },
      },
      theme: activeThemeRef.current.xterm,
    });

    // Key handler: allow native Ctrl+C / Ctrl+V without sending ASCII \x16
    term.attachCustomKeyEventHandler((event: KeyboardEvent) => {
      if (event.type === 'keydown') {
        const isCKey = isKey(event, 'c');
        const isVKey = isKey(event, 'v');

        if ((event.ctrlKey || event.metaKey) && isCKey && !event.altKey) {
          if (term.hasSelection()) {
            const selection = term.getSelection();
            if (selection) {
              copyToGlobalClipboard(selection);
              return false;
            }
          }
          return true;
        }

        if (
          ((event.ctrlKey || event.metaKey) && isVKey && !event.altKey) ||
          (event.shiftKey && event.key === 'Insert')
        ) {
          event.preventDefault();
          readFromGlobalClipboard()
            .then((text) => {
              if (text) {
                transportRef.current?.sendInput(text);
              }
            })
            .catch(() => {});
          return false;
        }
      }
      return true;
    });

    const fitAddon = new FitAddon();
    term.loadAddon(fitAddon);

    const webLinksAddon = new WebLinksAddon((_event: MouseEvent, uri: string) => {
      handleLinkActivation(uri);
    });
    term.loadAddon(webLinksAddon);

    term.open(containerRef.current);

    term.onScroll(() => {
      if (isDisposed) return;
      const buffer = term.buffer.active;
      const dist = buffer.baseY - buffer.viewportY;
      setIsScrolledUp(dist > 2);
    });

    termRef.current = term;
    fitAddonRef.current = fitAddon;

    let isDisposed = false;
    let isHistoryPending = false;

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
        try {
          fitAddon.fit();
        } catch {}
      },
      onMessage: (payload, isHistory) => {
        if (isHistory) {
          // The replayed scrollback ends at the bottom of the buffer.
          isHistoryPending = true;
        }
        term.write(payload, () => {
          if (isHistoryPending) {
            isHistoryPending = false;
            term.scrollToBottom();
          }
        });
      },
    });
    transportRef.current = transport;
    transport.start();

    term.onData((data) => {
      transportRef.current?.sendInput(data);
    });

    term.onResize(({ rows, cols }) => {
      transportRef.current?.sendResize(rows, cols);
    });

    // Handle native paste in mobile terminal
    const handleNativePaste = (event: ClipboardEvent) => {
      const text =
        event.clipboardData?.getData('text/plain') ||
        event.clipboardData?.getData('text');
      if (text) {
        event.preventDefault();
        event.stopPropagation();
        term.paste(text);
      }
    };

    const handleNativeCopy = (event: ClipboardEvent) => {
      if (termRef.current?.hasSelection()) {
        const selection = termRef.current.getSelection();
        if (selection) {
          if (event.clipboardData) {
            event.clipboardData.setData('text/plain', selection);
            event.preventDefault();
          }
          copyToGlobalClipboard(selection).catch(() => {});
        }
      }
    };

    const handleMouseUp = () => {
      setTimeout(() => {
        if (termRef.current?.hasSelection()) {
          const selection = termRef.current.getSelection();
          if (selection) {
            copyToGlobalClipboard(selection).catch(() => {});
          }
        }
      }, 30);
    };

    let touchScrollCtrl: TouchScrollController | null = null;
    const container = containerRef.current;
    if (container) {
      container.addEventListener('paste', handleNativePaste, { capture: true });
      container.addEventListener('copy', handleNativeCopy, { capture: true });
      container.addEventListener('mouseup', handleMouseUp);
      touchScrollCtrl = attachKineticTouchScroll(container, term, () => isDisposed);
      stopMomentumRef.current = touchScrollCtrl.stopMomentum;
    }

    const resizeObserver = new ResizeObserver(() => {
      try {
        fitAddon.fit();
        transportRef.current?.sendResize(term.rows, term.cols);
      } catch {}
    });
    resizeObserver.observe(containerRef.current);

    return () => {
      isDisposed = true;
      touchScrollCtrl?.cleanup();
      resizeObserver.disconnect();
      if (container) {
        container.removeEventListener('paste', handleNativePaste, { capture: true });
        container.removeEventListener('copy', handleNativeCopy, { capture: true });
        container.removeEventListener('mouseup', handleMouseUp);
      }
      transport.dispose();
      transportRef.current = null;
      term.dispose();
    };
  }, [
    activeSession?.id,
    activeSessionRef,
    fontSizeRef,
    lineHeightRef,
    activeThemeRef,
  ]);

  useTerminalAppearance({
    termRef,
    fitAddonRef,
    activeTheme,
    fontSize,
    fontFamily,
    lineHeight,
  });

  const sendKey = useCallback((seq: string) => {
    transportRef.current?.sendInput(seq);
  }, []);

  const scrollToBottom = useCallback(() => {
    stopMomentumRef.current?.();
    if (termRef.current) {
      termRef.current.scrollToBottom();
    }
    setIsScrolledUp(false);
  }, []);

  return {
    containerRef,
    viewportHeight,
    isScrolledUp,
    sendKey,
    scrollToBottom,
  };
}
