import { useEffect, useState } from 'react';

/** Where a view's tray of records it can't place sits: away, beside the content, or over it. */
export type TrayMode = 'closed' | 'docked' | 'overlay';

/** The width a docked tray takes. */
export const TRAY_WIDTH = 288;
/** Content narrower than this always floats the tray, however much room a board seems to have. */
const DOCK_MIN_WIDTH = 900;

/**
 * The unassigned tray is available from the toolbar chip, but it is not part of
 * the view's layout until it earns the space: it shows when it has records, and
 * it only docks beside the content when the content still shows everything it
 * would have (its columns) — otherwise it opens over the content. On a phone it
 * is a drawer. Nothing here is stored: the chip changes this session only.
 */
export function useSideTray({ wanted, count, columns, columnWidth, gap = 12, openAt = 0, dockAt = DOCK_MIN_WIDTH }: {
  /** The view's saved preference for the tray. */
  wanted: boolean;
  /** Records it would show, or null while that isn't known yet. */
  count: number | null;
  /** Columns the content needs to show at once. */
  columns: number;
  columnWidth: number;
  gap?: number;
  /** Content width below which the tray waits to be asked for, even when it has records. */
  openAt?: number;
  /** Content width below which it opens over the content instead of beside it. */
  dockAt?: number;
}) {
  const [node, setNode] = useState<HTMLDivElement | null>(null);
  const [width, setWidth] = useState(0);
  // The chip, once it has been used: it outranks the default from here on.
  const [choice, setChoice] = useState<boolean | null>(null);

  useEffect(() => {
    if (!node) return;
    const measure = () => setWidth(node.clientWidth);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, [node]);

  // A tray with nothing in it takes no room unless someone asks for it.
  const open = choice ?? (wanted && count !== null && count > 0 && width >= openAt);
  const room = width >= columns * (columnWidth + gap) + gap + TRAY_WIDTH;
  const mode: TrayMode = !open ? 'closed' : width >= dockAt && room ? 'docked' : 'overlay';

  return {
    mode,
    open,
    /** Attach to the element whose width the decision is about. Stable, so it can be composed with another ref. */
    ref: setNode,
    toggle: () => setChoice(!open),
    close: () => setChoice(false),
  };
}
