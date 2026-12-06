import React, { useMemo } from 'react';
import { LayoutMode } from '../types';
import { PaneSplitter } from './PaneSplitter';

/** A pane that stays mounted, and the grid slot it currently occupies. */
export interface GridPane {
  /** Stable identity of the pane — the session it belongs to. */
  id: string;
  /** The slot in the active layout, or -1 when the pane is not on screen. */
  slot: number;
}

export interface GridLayoutProps<T extends GridPane = GridPane> {
  layoutMode: LayoutMode;
  maximizedPaneIndex: number | null;
  ratios: Record<string, number>;
  onUpdateRatio: (key: string, value: number, min?: number, max?: number) => void;
  onResetRatio: (key: string, defaultValue?: number) => void;
  /**
   * The panes to keep mounted. A pane stays in the DOM even when it is not
   * on screen, so its terminal keeps its xterm instance, its WebSocket and
   * its buffer.
   */
  panes: T[];
  renderPane: (pane: T) => React.ReactNode;
}

/** A pane rectangle, in percent of the grid container. */
interface PaneRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** A draggable divider between two panes. */
interface SplitterSpec {
  /** Ratio key this splitter drives. */
  id: string;
  direction: 'vertical' | 'horizontal';
  /** Position along the split axis, in percent. */
  at: number;
  /** Extent along the cross axis, in percent. */
  from: number;
  to: number;
  minPercent?: number;
  maxPercent?: number;
  /** Value a double-click restores. */
  resetValue: number;
}

interface LayoutPlan {
  rects: (PaneRect | null)[];
  splitters: SplitterSpec[];
}

const SLOT_COUNT = 6;

/**
 * Computes the geometry of a layout mode.
 *
 * The panes are positioned absolutely rather than laid out by nested flex
 * boxes, because the DOM structure has to stay identical across layout
 * modes: React unmounts a component when it moves to a different parent, so
 * a per-mode tree would tear down the terminals whenever the user changes
 * the grid.
 */
function planLayout(mode: LayoutMode, ratios: Record<string, number>): LayoutPlan {
  const rects: (PaneRect | null)[] = new Array(SLOT_COUNT).fill(null);
  const splitters: SplitterSpec[] = [];

  switch (mode) {
    case 1: {
      rects[0] = { x: 0, y: 0, w: 100, h: 100 };
      break;
    }

    case 2: {
      const col = ratios.mode2_col ?? 50;
      rects[0] = { x: 0, y: 0, w: col, h: 100 };
      rects[1] = { x: col, y: 0, w: 100 - col, h: 100 };
      splitters.push({
        id: 'mode2_col',
        direction: 'vertical',
        at: col,
        from: 0,
        to: 100,
        resetValue: 50,
      });
      break;
    }

    case 3: {
      // 1 tall left + 2 stacked right
      const col = ratios.mode3_col ?? 50;
      const row = ratios.mode3_row ?? 50;
      rects[0] = { x: 0, y: 0, w: col, h: 100 };
      rects[1] = { x: col, y: 0, w: 100 - col, h: row };
      rects[2] = { x: col, y: row, w: 100 - col, h: 100 - row };
      splitters.push({
        id: 'mode3_col',
        direction: 'vertical',
        at: col,
        from: 0,
        to: 100,
        resetValue: 50,
      });
      splitters.push({
        id: 'mode3_row',
        direction: 'horizontal',
        at: row,
        from: col,
        to: 100,
        resetValue: 50,
      });
      break;
    }

    case 4: {
      // 2x2 grid
      const col = ratios.mode4_col ?? 50;
      const row = ratios.mode4_row ?? 50;
      rects[0] = { x: 0, y: 0, w: col, h: row };
      rects[1] = { x: col, y: 0, w: 100 - col, h: row };
      rects[2] = { x: 0, y: row, w: col, h: 100 - row };
      rects[3] = { x: col, y: row, w: 100 - col, h: 100 - row };
      splitters.push({
        id: 'mode4_col',
        direction: 'vertical',
        at: col,
        from: 0,
        to: 100,
        resetValue: 50,
      });
      splitters.push({
        id: 'mode4_row',
        direction: 'horizontal',
        at: row,
        from: 0,
        to: 100,
        resetValue: 50,
      });
      break;
    }

    case 5: {
      // 2 on top, 3 on bottom
      const row = ratios.mode5_row ?? 50;
      const topCol = ratios.mode5_topCol ?? 50;
      const botDiv1 = ratios.mode5_bot_div1 ?? (ratios.mode5_bot1 ?? 33.33);
      const botDiv2 = ratios.mode5_bot_div2 ?? (botDiv1 + (ratios.mode5_bot2 ?? 33.33));
      const safeBotDiv1 = Math.max(10, Math.min(botDiv2 - 10, botDiv1));
      const safeBotDiv2 = Math.max(safeBotDiv1 + 10, Math.min(90, botDiv2));

      rects[0] = { x: 0, y: 0, w: topCol, h: row };
      rects[1] = { x: topCol, y: 0, w: 100 - topCol, h: row };
      rects[2] = { x: 0, y: row, w: safeBotDiv1, h: 100 - row };
      rects[3] = { x: safeBotDiv1, y: row, w: safeBotDiv2 - safeBotDiv1, h: 100 - row };
      rects[4] = { x: safeBotDiv2, y: row, w: Math.max(10, 100 - safeBotDiv2), h: 100 - row };

      splitters.push({
        id: 'mode5_topCol',
        direction: 'vertical',
        at: topCol,
        from: 0,
        to: row,
        resetValue: 50,
      });
      splitters.push({
        id: 'mode5_bot_div1',
        direction: 'vertical',
        at: safeBotDiv1,
        from: row,
        to: 100,
        minPercent: 10,
        maxPercent: safeBotDiv2 - 10,
        resetValue: 33.33,
      });
      splitters.push({
        id: 'mode5_bot_div2',
        direction: 'vertical',
        at: safeBotDiv2,
        from: row,
        to: 100,
        minPercent: safeBotDiv1 + 10,
        maxPercent: 90,
        resetValue: 66.67,
      });
      splitters.push({
        id: 'mode5_row',
        direction: 'horizontal',
        at: row,
        from: 0,
        to: 100,
        resetValue: 50,
      });
      break;
    }

    case 6: {
      // 2 rows of 3 columns
      const row = ratios.mode6_row ?? 50;
      const div1 = ratios.mode6_div1 ?? (ratios.mode6_col1 ?? 33.33);
      const div2 = ratios.mode6_div2 ?? (div1 + (ratios.mode6_col2 ?? 33.33));
      const safeDiv1 = Math.max(10, Math.min(div2 - 10, div1));
      const safeDiv2 = Math.max(safeDiv1 + 10, Math.min(90, div2));

      const col1 = safeDiv1;
      const col2 = safeDiv2 - safeDiv1;
      const col3 = Math.max(10, 100 - safeDiv2);

      rects[0] = { x: 0, y: 0, w: col1, h: row };
      rects[1] = { x: col1, y: 0, w: col2, h: row };
      rects[2] = { x: safeDiv2, y: 0, w: col3, h: row };
      rects[3] = { x: 0, y: row, w: col1, h: 100 - row };
      rects[4] = { x: col1, y: row, w: col2, h: 100 - row };
      rects[5] = { x: safeDiv2, y: row, w: col3, h: 100 - row };

      splitters.push({
        id: 'mode6_div1',
        direction: 'vertical',
        at: col1,
        from: 0,
        to: 100,
        minPercent: 10,
        maxPercent: safeDiv2 - 10,
        resetValue: 33.33,
      });
      splitters.push({
        id: 'mode6_div2',
        direction: 'vertical',
        at: safeDiv2,
        from: 0,
        to: 100,
        minPercent: safeDiv1 + 10,
        maxPercent: 90,
        resetValue: 66.67,
      });
      splitters.push({
        id: 'mode6_row',
        direction: 'horizontal',
        at: row,
        from: 0,
        to: 100,
        resetValue: 50,
      });
      break;
    }
  }

  return { rects, splitters };
}

/** Positions a splitter over the divider it controls. */
function splitterStyle(spec: SplitterSpec): React.CSSProperties {
  const thickness = 12; // matches the `w-3` / `h-3` of the splitter
  return spec.direction === 'vertical'
    ? {
        position: 'absolute',
        left: `${spec.at}%`,
        top: `${spec.from}%`,
        width: `${thickness}px`,
        height: `${spec.to - spec.from}%`,
      }
    : {
        position: 'absolute',
        top: `${spec.at}%`,
        left: `${spec.from}%`,
        width: `${spec.to - spec.from}%`,
        height: `${thickness}px`,
      };
}

export const GridLayout = <T extends GridPane>({
  layoutMode,
  maximizedPaneIndex,
  ratios,
  onUpdateRatio,
  onResetRatio,
  panes,
  renderPane,
}: GridLayoutProps<T>) => {
  const { rects, splitters } = useMemo(
    () => planLayout(layoutMode, ratios),
    [layoutMode, ratios]
  );

  const isMaximized = maximizedPaneIndex !== null;

  return (
    <div className="relative flex-1 w-full h-full min-h-0 min-w-0 overflow-hidden">
      {panes.map((pane) => {
        // Every pane stays mounted in every layout mode: the terminal of a
        // hidden pane keeps its xterm instance, its WebSocket and its
        // scrollback. Only the geometry and the visibility change.
        const rect = pane.slot >= 0 ? rects[pane.slot] : undefined;
        const isVisible =
          !!rect && (isMaximized ? maximizedPaneIndex === pane.slot : true);
        const r =
          isMaximized && maximizedPaneIndex === pane.slot
            ? { x: 0, y: 0, w: 100, h: 100 }
            : (rect ?? { x: 0, y: 0, w: 100, h: 100 });

        return (
          <div
            key={pane.id}
            className="absolute"
            style={{
              left: `${r.x}%`,
              top: `${r.y}%`,
              width: `${r.w}%`,
              height: `${r.h}%`,
              display: isVisible ? 'block' : 'none',
            }}
          >
            {renderPane(pane)}
          </div>
        );
      })}

      {!isMaximized &&
        splitters.map((spec) => (
          <PaneSplitter
            key={spec.id}
            direction={spec.direction}
            onResizePercent={(percent) =>
              onUpdateRatio(spec.id, percent, spec.minPercent, spec.maxPercent)
            }
            onReset={() => onResetRatio(spec.id, spec.resetValue)}
            minPercent={spec.minPercent}
            maxPercent={spec.maxPercent}
            style={splitterStyle(spec)}
          />
        ))}
    </div>
  );
};
