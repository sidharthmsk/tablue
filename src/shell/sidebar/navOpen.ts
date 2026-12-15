import { createStore } from '../../stores/store.ts';

/**
 * The phone's navigation sheet, open while this is true. Desktop ignores it: its
 * sidebar is always on screen, folded to the rail or open to the panel.
 */
export const sidebarOpen = createStore(false);
