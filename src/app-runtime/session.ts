import type { Tabula } from './runtime.ts';

/**
 * The running app's client, set before `mount` runs, so `@tabula/ui` can show
 * users, toasts and linked records without the app passing `tabula` around.
 * runtime.js and ui.js share this module through a common chunk.
 */
export const session: { tabula: Tabula | null } = { tabula: null };
