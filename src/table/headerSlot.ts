import { createStore } from '../stores/store.ts';

/**
 * The table header's controls slot. A view portals its view control, search
 * and new-record button into it; with no header (an app screen) it's null and
 * the view keeps them in its own toolbar.
 */
export const headerSlot = createStore<HTMLElement | null>(null);
