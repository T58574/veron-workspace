import { useEffect, useRef } from 'react';
import { Terminal } from '@xterm/xterm';

interface UseSmoothCursorProps {
  termRef: React.RefObject<Terminal | null>;
  containerRef: React.RefObject<HTMLElement | null>;
  isActive: boolean;
  cursorColOffsetRef?: React.MutableRefObject<number>;
  triggerCursorUpdateRef?: React.MutableRefObject<((forceSnap?: boolean) => void) | null>;
}

export function useSmoothCursor({
  termRef,
  containerRef,
  isActive,
  cursorColOffsetRef,
  triggerCursorUpdateRef,
}: UseSmoothCursorProps) {
  const updateSmoothCursorRef = useRef<((forceSnap?: boolean) => void) | null>(null);

  // The effect only depends on the refs, so `isActive` would be frozen at
  // mount time. This ref always holds the current value.
  const isActiveRef = useRef(isActive);
  useEffect(() => {
    isActiveRef.current = isActive;
  }, [isActive]);

  useEffect(() => {
    const term = termRef.current;
    const containerEl = containerRef.current;
    if (!term || !containerEl) return;

    const screenEl = containerEl.querySelector('.xterm-screen') as HTMLElement | null;
    let caretEl: HTMLDivElement | null = null;
    let pulseTimer: number | null = null;
    let lastCol = -1;
    let lastRow = -1;
    let lastHeight = -1;
    let isDisposed = false;

    if (screenEl) {
      caretEl = document.createElement('div');
      caretEl.className = 'veron-smooth-cursor';
      caretEl.setAttribute('aria-hidden', 'true');
      screenEl.appendChild(caretEl);
    }

    const updateSmoothCursor = (forceSnap = false) => {
      if (isDisposed || !caretEl || !screenEl) return;

      const isHidden = (term as any)._core?._coreService?.isCursorHidden === true;
      if (isHidden) {
        caretEl.style.display = 'none';
        return;
      }

      const buffer = term.buffer.active;
      const offsetCols = cursorColOffsetRef?.current ?? 0;
      const cursorX = Math.min(Math.max(0, term.cols - 1), buffer.cursorX + offsetCols);
      const cursorY = buffer.cursorY;
      const baseY = buffer.baseY;
      const viewportY = buffer.viewportY;
      const visibleY = (baseY + cursorY) - viewportY;

      if (visibleY < 0 || visibleY >= term.rows) {
        caretEl.style.display = 'none';
        return;
      }

      const core = (term as any)._core;
      const dims = core?._renderService?.dimensions?.css?.cell;
      let cellWidth = dims?.width;
      let cellHeight = dims?.height;

      if (!cellWidth || !cellHeight || cellWidth <= 0 || cellHeight <= 0) {
        if (screenEl.clientWidth > 0 && term.cols > 0 && term.rows > 0) {
          cellWidth = screenEl.clientWidth / term.cols;
          cellHeight = screenEl.clientHeight / term.rows;
        } else {
          cellWidth = 8;
          cellHeight = 16;
        }
      }

      const px = Math.round(cursorX * cellWidth * 10) / 10;
      const py = Math.round(visibleY * cellHeight * 10) / 10;
      const caretHeight = Math.max(12, Math.round(cellHeight));

      const isMoved =
        forceSnap ||
        cursorX !== lastCol ||
        visibleY !== lastRow ||
        caretHeight !== lastHeight;
      if (!isMoved && caretEl.style.display === 'block') {
        return;
      }

      lastHeight = caretHeight;
      caretEl.style.height = `${caretHeight}px`;

      const dx = Math.abs(cursorX - lastCol);
      const dy = Math.abs(visibleY - lastRow);
      const shouldGlide = !forceSnap && dy === 0 && dx > 0 && dx <= 4;

      if (shouldGlide) {
        caretEl.style.transition = 'transform 45ms cubic-bezier(0.12, 0.9, 0.24, 1)';
      } else {
        caretEl.style.transition = 'none';
      }

      caretEl.style.transform = `translate3d(${px}px, ${py}px, 0)`;
      caretEl.style.display = 'block';

      lastCol = cursorX;
      lastRow = visibleY;

      caretEl.classList.remove('veron-smooth-cursor-pulse');
      caretEl.style.opacity = isActiveRef.current ? '1' : '0.35';

      if (pulseTimer !== null) {
        window.clearTimeout(pulseTimer);
      }
      if (isActiveRef.current) {
        pulseTimer = window.setTimeout(() => {
          if (!isDisposed && caretEl) {
            caretEl.classList.add('veron-smooth-cursor-pulse');
          }
        }, 450);
      }
    };

    updateSmoothCursorRef.current = updateSmoothCursor;
    if (triggerCursorUpdateRef) {
      triggerCursorUpdateRef.current = updateSmoothCursor;
    }

    const dCursor = term.onCursorMove(() => updateSmoothCursor(false));
    const dRender = term.onRender(() => updateSmoothCursor(false));
    const dScroll = term.onScroll(() => updateSmoothCursor(true));
    const dKey = term.onKey(() => updateSmoothCursor(false));
    const dResize = term.onResize(() => updateSmoothCursor(true));

    const dCsi = term.parser.registerCsiHandler({ intermediates: ' ', final: 'q' }, () => {
      term.options.cursorStyle = 'bar';
      term.options.cursorWidth = 2;
      return true;
    });

    const initCursorTimer = setTimeout(() => updateSmoothCursor(true), 60);

    return () => {
      isDisposed = true;
      clearTimeout(initCursorTimer);
      if (pulseTimer !== null) window.clearTimeout(pulseTimer);
      dCursor.dispose();
      dRender.dispose();
      dScroll.dispose();
      dKey.dispose();
      dResize.dispose();
      dCsi.dispose();
      if (triggerCursorUpdateRef) {
        triggerCursorUpdateRef.current = null;
      }
      if (caretEl && screenEl && screenEl.contains(caretEl)) {
        screenEl.removeChild(caretEl);
      }
    };
  }, [termRef, containerRef, cursorColOffsetRef, triggerCursorUpdateRef]);

  useEffect(() => {
    updateSmoothCursorRef.current?.(true);
  }, [isActive]);
}
