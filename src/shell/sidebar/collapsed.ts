import { createStore } from '../../stores/store.ts';

const KEY = 'tabula.sidebar.collapsed';

function read(): boolean {
  try {
    const saved = localStorage.getItem(KEY);
    // Never chosen: a narrow window starts with just the rail, so the grid gets the room.
    return saved === null ? window.innerWidth < 1100 : saved === '1';
  } catch {
    return false;
  }
}

/** True while the desktop sidebar shows only the rail. Phones ignore it. */
export const sidebarCollapsed = createStore(read());

export function setSidebarCollapsed(on: boolean) {
  sidebarCollapsed.set(on);
  try {
    localStorage.setItem(KEY, on ? '1' : '0');
  } catch {
    // Private mode: the choice lasts for this tab only.
  }
}
