import React, { useRef, useState, useEffect } from 'react';
import { useLatest } from '../hooks/useLatest';

interface PaneSplitterProps {
  direction: 'vertical' | 'horizontal'; // 'vertical' = adjusts width (col-resize), 'horizontal' = adjusts height (row-resize)
  onResizePercent: (percent: number) => void;
  onReset?: () => void;
  minPercent?: number;
  maxPercent?: number;
  className?: string;
  title?: string;
  /**
   * Positioning override. The grid lays the splitters out absolutely, over
   * the divider they control.
   */
  style?: React.CSSProperties;
}

export const PaneSplitter: React.FC<PaneSplitterProps> = ({
  direction,
  onResizePercent,
  onReset,
  minPercent = 15,
  maxPercent = 85,
  className = '',
  title = 'Drag to resize, double-click to reset',
  style,
}) => {
  const [isDragging, setIsDragging] = useState(false);
  const splitterRef = useRef<HTMLDivElement>(null);

  // Keep callback fresh in ref across renders during active drag
  const onResizePercentRef = useLatest(onResizePercent);

  const minPercentRef = useLatest(minPercent);

  const maxPercentRef = useLatest(maxPercent);

  const activeCleanupsRef = useRef<(() => void) | null>(null);

  const isVert = direction === 'vertical';

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    // Only primary mouse button / touch
    if (e.button !== 0) return;

    e.preventDefault();
    e.stopPropagation();

    // Double-click detection is left to the native `onDoubleClick` handler.
    // A manual time-window heuristic here would also fire on a click that is
    // followed by a drag, which reset the layout instead of resizing it.

    const parentEl = splitterRef.current?.parentElement;
    if (!parentEl) return;

    setIsDragging(true);

    const rect = parentEl.getBoundingClientRect();
    const parentStart = isVert ? rect.left : rect.top;
    const parentLength = isVert ? rect.width : rect.height;

    let moveRaf: number | null = null;
    const handlePointerMove = (moveEv: PointerEvent) => {
      moveEv.preventDefault();
      if (parentLength > 0 && onResizePercentRef.current) {
        const currentCoord = isVert ? moveEv.clientX : moveEv.clientY;
        if (moveRaf !== null) return;
        moveRaf = requestAnimationFrame(() => {
          moveRaf = null;
          const rawPercent = ((currentCoord - parentStart) / parentLength) * 100;
          const clamped = Math.max(minPercentRef.current, Math.min(maxPercentRef.current, rawPercent));
          onResizePercentRef.current(clamped);
        });
      }
    };

    const handlePointerUp = (upEv?: PointerEvent) => {
      upEv?.preventDefault();
      if (moveRaf !== null) {
        cancelAnimationFrame(moveRaf);
        moveRaf = null;
      }
      setIsDragging(false);
      window.removeEventListener('pointermove', handlePointerMove);
      window.removeEventListener('pointerup', handlePointerUp);
      window.removeEventListener('pointercancel', handlePointerUp);
      document.body.style.cursor = '';
      document.body.style.userSelect = '';
      activeCleanupsRef.current = null;
    };

    activeCleanupsRef.current = handlePointerUp;

    document.body.style.cursor = isVert ? 'col-resize' : 'row-resize';
    document.body.style.userSelect = 'none';
    window.addEventListener('pointermove', handlePointerMove, { passive: false });
    window.addEventListener('pointerup', handlePointerUp, { passive: false });
    window.addEventListener('pointercancel', handlePointerUp, { passive: false });
  };

  useEffect(() => {
    return () => {
      activeCleanupsRef.current?.();
      document.body.style.cursor = '';
      document.body.style.userSelect = '';
    };
  }, []);

  return (
    <>
      <div
        ref={splitterRef}
        onPointerDown={handlePointerDown}
        onDoubleClick={(e) => {
          e.stopPropagation();
          onReset?.();
        }}
        title={title}
        style={style}
        className={`relative select-none shrink-0 flex items-center justify-center group ${
          isVert
            ? 'w-3 h-full cursor-col-resize -mx-1.5 z-20 hover:z-30'
            : 'h-3 w-full cursor-row-resize -my-1.5 z-20 hover:z-30'
        } ${isDragging ? 'z-50' : ''} ${className}`}
      >
        {/* Visual track line: invisible when idle, highlighted on hover or drag */}
        <div
          className={`transition-colors duration-150 pointer-events-none ${
            isVert ? 'w-[1px] h-full' : 'h-[1px] w-full'
          } ${
            isDragging
              ? 'bg-accent shadow-[0_0_8px_var(--veron-accent-glow)]'
              : 'bg-transparent group-hover:bg-accent/70 group-hover:shadow-[0_0_6px_var(--veron-accent-glow)]'
          }`}
        />

        {/* Central tactile grab pill: hidden by default, shown only on hover or drag */}
        <div
          className={`absolute rounded-full transition-all duration-150 pointer-events-none ${
            isVert ? 'w-1 h-7' : 'h-1 w-7'
          } ${
            isDragging
              ? 'opacity-100 bg-accent shadow-[0_0_10px_var(--veron-accent-glow)] scale-110'
              : 'opacity-0 group-hover:opacity-100 bg-accent shadow-[0_0_8px_var(--veron-accent-glow)]'
          }`}
        />
      </div>

      {/* Global transparent backdrop during drag to lock cursor and prevent iframe/xterm event theft */}
      {isDragging && (
        <div
          className={`fixed inset-0 z-[9999] ${
            isVert ? 'cursor-col-resize' : 'cursor-row-resize'
          } select-none`}
        />
      )}
    </>
  );
};
