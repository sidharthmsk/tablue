import { useCallback, useState } from 'react';

/**
 * For popover editors in a grid cell: a ref for an element the editor renders,
 * and the cell element around it once mounted, to anchor the popover.
 */
export function useCellAnchor() {
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const ref = useCallback((el: HTMLElement | null) => {
    setAnchor(el?.closest<HTMLElement>('[data-col]') ?? null);
  }, []);
  return [ref, anchor] as const;
}
