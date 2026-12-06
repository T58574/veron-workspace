import { useEffect } from 'react';
import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import { VeronTheme } from '../../services/theme';

interface UseTerminalAppearanceProps {
  termRef: React.MutableRefObject<Terminal | null>;
  fitAddonRef: React.MutableRefObject<FitAddon | null>;
  activeTheme: VeronTheme;
  fontSize?: number;
  fontFamily?: string;
  lineHeight?: number;
  /** The pane draws its own cursor: the one of the terminal must not show. */
  hideCursor?: boolean;
}

/**
 * The look of a terminal: the theme and the typography.
 *
 * Both panes carried their own copy of these two effects, and the copies had
 * drifted: the desktop pane hides the cursor of the terminal because it
 * draws a gliding one of its own, the mobile one does not.
 */
export function useTerminalAppearance({
  termRef,
  fitAddonRef,
  activeTheme,
  fontSize,
  fontFamily,
  lineHeight,
  hideCursor = false,
}: UseTerminalAppearanceProps) {
  useEffect(() => {
    const term = termRef.current;
    if (!term) return;
    term.options.theme = hideCursor
      ? { ...activeTheme.xterm, cursor: 'rgba(0, 0, 0, 0)' }
      : activeTheme.xterm;
  }, [activeTheme, hideCursor, termRef]);

  useEffect(() => {
    const term = termRef.current;
    if (!term) return;

    let changed = false;
    if (fontSize && term.options.fontSize !== fontSize) {
      term.options.fontSize = fontSize;
      changed = true;
    }
    if (fontFamily && term.options.fontFamily !== fontFamily) {
      term.options.fontFamily = fontFamily;
      changed = true;
    }
    if (lineHeight && term.options.lineHeight !== lineHeight) {
      term.options.lineHeight = lineHeight;
      changed = true;
    }
    if (changed) {
      try {
        fitAddonRef.current?.fit();
      } catch {}
    }
  }, [fontSize, fontFamily, lineHeight, termRef, fitAddonRef]);
}
