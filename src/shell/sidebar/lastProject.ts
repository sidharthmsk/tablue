import { createStore } from '../../stores/store.ts';

const KEY = 'tabula.lastProject';

function read(): string | null {
  try {
    return localStorage.getItem(KEY);
  } catch {
    return null;
  }
}

/** The project last shown in the sidebar panel, so Home and Settings keep it. */
export const lastProject = createStore<string | null>(read());

export function rememberProject(id: string | null) {
  if (id === lastProject.get()) return;
  lastProject.set(id);
  try {
    if (id) localStorage.setItem(KEY, id);
    else localStorage.removeItem(KEY);
  } catch {
    // Private mode: the choice lasts for this tab only.
  }
}
