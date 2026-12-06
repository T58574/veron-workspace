import type { Terminal } from '@xterm/xterm';

export interface TouchScrollController {
  stopMomentum: () => void;
  cleanup: () => void;
}

export function attachKineticTouchScroll(
  container: HTMLElement,
  term: Terminal,
  isDisposed: () => boolean
): TouchScrollController {
  let touchStartY = 0;
  let touchLastY = 0;
  let touchLastTime = 0;
  let touchVelocity = 0;
  let touchAccumulator = 0;
  let isTouchScrolling = false;
  let momentumRafId: number | null = null;
  let recentDeltas: Array<{ dy: number; dt: number }> = [];

  const stopMomentum = () => {
    if (momentumRafId !== null) {
      cancelAnimationFrame(momentumRafId);
      momentumRafId = null;
    }
  };

  const getRowHeight = (): number => {
    const rowEl = container.querySelector('.xterm-rows > div');
    if (rowEl) {
      const h = rowEl.getBoundingClientRect().height;
      if (h > 0) return h;
    }
    return 15;
  };

  const handleTouchStart = (e: TouchEvent) => {
    if (e.touches.length !== 1) return;
    stopMomentum();
    const touch = e.touches[0];
    touchStartY = touch.clientY;
    touchLastY = touch.clientY;
    touchLastTime = performance.now();
    touchVelocity = 0;
    touchAccumulator = 0;
    isTouchScrolling = false;
    recentDeltas = [];
  };

  const handleTouchMove = (e: TouchEvent) => {
    if (e.touches.length !== 1) return;
    const touch = e.touches[0];
    const currentY = touch.clientY;
    const now = performance.now();
    const dy = touchLastY - currentY;
    const dt = Math.max(1, now - touchLastTime);

    if (!isTouchScrolling) {
      if (Math.abs(currentY - touchStartY) > 6) {
        isTouchScrolling = true;
      }
    }

    if (isTouchScrolling) {
      if (e.cancelable) {
        e.preventDefault();
      }
      e.stopPropagation();

      recentDeltas.push({ dy, dt });
      if (recentDeltas.length > 5) {
        recentDeltas.shift();
      }

      touchAccumulator += dy;
      const rowHeight = getRowHeight();

      if (Math.abs(touchAccumulator) >= rowHeight) {
        const lines = Math.trunc(touchAccumulator / rowHeight);
        term.scrollLines(lines);
        touchAccumulator -= lines * rowHeight;
      }

      touchLastY = currentY;
      touchLastTime = now;
    }
  };

  const handleTouchEnd = () => {
    if (!isTouchScrolling) return;

    let totalDy = 0;
    let totalDt = 0;
    for (const d of recentDeltas) {
      totalDy += d.dy;
      totalDt += d.dt;
    }

    if (totalDt > 0) {
      touchVelocity = totalDy / totalDt;
    }

    if (Math.abs(touchVelocity) > 0.12) {
      let lastFrameTime = performance.now();
      const maxVelocity = 3.5;
      if (touchVelocity > maxVelocity) touchVelocity = maxVelocity;
      if (touchVelocity < -maxVelocity) touchVelocity = -maxVelocity;

      const stepMomentum = () => {
        if (isDisposed()) return;
        const now = performance.now();
        const frameDt = Math.min(32, now - lastFrameTime);
        lastFrameTime = now;

        const buffer = term.buffer.active;
        const isAtTop = buffer.viewportY <= 0;
        const isAtBottom = buffer.viewportY >= buffer.baseY;

        if ((isAtTop && touchVelocity < 0) || (isAtBottom && touchVelocity > 0)) {
          stopMomentum();
          return;
        }

        touchAccumulator += touchVelocity * frameDt;
        const rowHeight = getRowHeight();

        if (Math.abs(touchAccumulator) >= rowHeight) {
          const lines = Math.trunc(touchAccumulator / rowHeight);
          term.scrollLines(lines);
          touchAccumulator -= lines * rowHeight;
        }

        const decay = Math.pow(0.94, frameDt / 16);
        touchVelocity *= decay;

        if (Math.abs(touchVelocity) > 0.03) {
          momentumRafId = requestAnimationFrame(stepMomentum);
        } else {
          stopMomentum();
        }
      };

      momentumRafId = requestAnimationFrame(stepMomentum);
    }
  };

  container.addEventListener('touchstart', handleTouchStart, { capture: true, passive: true });
  container.addEventListener('touchmove', handleTouchMove, { capture: true, passive: false });
  container.addEventListener('touchend', handleTouchEnd, { capture: true, passive: true });
  container.addEventListener('touchcancel', stopMomentum, { capture: true, passive: true });

  const cleanup = () => {
    stopMomentum();
    container.removeEventListener('touchstart', handleTouchStart, { capture: true });
    container.removeEventListener('touchmove', handleTouchMove, { capture: true });
    container.removeEventListener('touchend', handleTouchEnd, { capture: true });
    container.removeEventListener('touchcancel', stopMomentum, { capture: true });
  };

  return {
    stopMomentum,
    cleanup,
  };
}
