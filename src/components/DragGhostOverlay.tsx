import React from 'react';
import { DraggingSlotInfo } from '../hooks/usePaneDragDrop';

export interface DragGhostOverlayProps {
  draggingSlot: DraggingSlotInfo | null;
  dragOverSlot: number | null;
}

export const DragGhostOverlay: React.FC<DragGhostOverlayProps> = ({
  draggingSlot,
  dragOverSlot,
}) => {
  if (!draggingSlot) return null;

  return (
    <div
      style={{
        position: 'fixed',
        left: draggingSlot.x - 90,
        top: draggingSlot.y - 35,
        pointerEvents: 'none',
        zIndex: 9999,
      }}
      className="w-56 p-2.5 rounded-2xl bg-veron-elevated/95 border border-accent/80 shadow-accent backdrop-blur-md flex flex-col gap-1.5 transition-transform duration-75 scale-95 rotate-1 select-none"
    >
      <div className="flex items-center gap-2 text-xs font-semibold text-veron-text">
        <span className="w-2 h-2 rounded-full bg-accent shadow-[0_0_8px_var(--veron-accent-glow)]" />
        <span className="truncate">{draggingSlot.sessionName}</span>
        {draggingSlot.isAgy && (
          <span className="text-[9px] px-1 py-0.5 bg-accent/20 text-accent rounded font-mono font-bold">
            AGY
          </span>
        )}
      </div>
      <div className="h-9 rounded bg-veron-bg border border-veron-border flex items-center justify-center text-[10px] text-accent font-mono">
        {dragOverSlot !== null && dragOverSlot !== draggingSlot.slotIndex
          ? `Swap with Pane ${dragOverSlot + 1}`
          : 'Drag over another pane'}
      </div>
    </div>
  );
};
