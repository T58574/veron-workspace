import { useEffect, useRef, useState } from 'react';
import { SessionInfo } from '../types';
import { useI18n } from '../i18n';

export interface DraggingSlotInfo {
  slotIndex: number;
  sessionName: string;
  isAgy: boolean;
  x: number;
  y: number;
}

export interface UsePaneDragDropOptions {
  activeWsId: string;
  setWorkspaceSlots: React.Dispatch<React.SetStateAction<Record<string, (string | null)[]>>>;
  setActivePaneIndex: (idx: number) => void;
  showToast: (msg: string) => void;
}

export function usePaneDragDrop({
  activeWsId,
  setWorkspaceSlots,
  setActivePaneIndex,
  showToast,
}: UsePaneDragDropOptions) {
  const { t, interpolate } = useI18n();
  const [draggingSlot, setDraggingSlot] = useState<DraggingSlotInfo | null>(null);
  const [dragOverSlot, setDragOverSlot] = useState<number | null>(null);

  // The hovered slot is read in the pointer-up handler, which runs outside of
  // React's render phase. Keeping it in a ref avoids nesting a state update
  // inside another state updater (which React warns about and StrictMode
  // double-invokes).
  const dragOverSlotRef = useRef<number | null>(null);

  // Cleanup for a drag that is still in flight when the component unmounts.
  const pendingCleanupRef = useRef<(() => void) | null>(null);

  useEffect(() => {
    return () => {
      pendingCleanupRef.current?.();
    };
  }, []);

  const handleStartDrag = (
    slotIdx: number,
    session: SessionInfo,
    e: React.PointerEvent
  ) => {
    e.preventDefault();
    const startX = e.clientX;
    const startY = e.clientY;
    let isDraggingActive = false;

    const isAgy =
      session.name.toLowerCase().includes('agy') ||
      session.name.toLowerCase().includes('antigravity');

    const restoreBodyStyles = () => {
      document.body.style.userSelect = '';
      document.body.style.cursor = '';
    };

    const detach = () => {
      window.removeEventListener('pointermove', handlePointerMove);
      window.removeEventListener('pointerup', handlePointerUp);
      window.removeEventListener('pointercancel', handlePointerCancel);
      pendingCleanupRef.current = null;
      restoreBodyStyles();
    };

    const handlePointerMove = (moveEv: PointerEvent) => {
      const dist = Math.hypot(moveEv.clientX - startX, moveEv.clientY - startY);
      if (!isDraggingActive && dist > 5) {
        isDraggingActive = true;
        document.body.style.userSelect = 'none';
        document.body.style.cursor = 'grabbing';
      }

      if (isDraggingActive) {
        setDraggingSlot({
          slotIndex: slotIdx,
          sessionName: session.name,
          isAgy,
          x: moveEv.clientX,
          y: moveEv.clientY,
        });

        // Detect which terminal slot the cursor is currently over
        const elements = document.elementsFromPoint(moveEv.clientX, moveEv.clientY);
        let foundSlot: number | null = null;
        for (const el of elements) {
          const slotAttr = el.getAttribute('data-slot-index');
          if (slotAttr !== null) {
            foundSlot = parseInt(slotAttr, 10);
            break;
          }
        }
        if (foundSlot !== dragOverSlotRef.current) {
          dragOverSlotRef.current = foundSlot;
          setDragOverSlot(foundSlot);
        }
      }
    };

    const handlePointerUp = () => {
      detach();

      if (isDraggingActive) {
        const targetSlot = dragOverSlotRef.current;
        dragOverSlotRef.current = null;
        setDragOverSlot(null);
        setDraggingSlot(null);

        if (targetSlot !== null && targetSlot !== slotIdx) {
          // Swap slots in current workspace
          setWorkspaceSlots((prev) => {
            const current = prev[activeWsId]
              ? [...prev[activeWsId]]
              : [null, null, null, null, null, null];
            const temp = current[slotIdx];
            current[slotIdx] = current[targetSlot];
            current[targetSlot] = temp;
            return { ...prev, [activeWsId]: current };
          });
          setActivePaneIndex(targetSlot);
          showToast(
            interpolate(t.toasts.paneMoved, {
              name: session.name,
              pane: targetSlot + 1,
            })
          );
        }
      }
    };

    const handlePointerCancel = () => {
      detach();
      dragOverSlotRef.current = null;
      setDragOverSlot(null);
      setDraggingSlot(null);
    };

    pendingCleanupRef.current?.();
    pendingCleanupRef.current = detach;

    window.addEventListener('pointermove', handlePointerMove);
    window.addEventListener('pointerup', handlePointerUp);
    window.addEventListener('pointercancel', handlePointerCancel);
  };

  return {
    draggingSlot,
    dragOverSlot,
    handleStartDrag,
  };
}
