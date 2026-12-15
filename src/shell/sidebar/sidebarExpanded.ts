/** The sidebar tree's open projects, kept per user in this browser. Home keeps its own key. */
function key(userId: string) {
  return `tabula.sidebar.expanded.${userId}`;
}

/** Project IDs this user has opened in the sidebar, with ids that no longer exist dropped. */
export function sidebarExpandedProjects(userId: string, known: readonly string[]): Set<string> {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(key(userId)) ?? '[]');
    const alive = new Set(known);
    return new Set(Array.isArray(value) ? value.filter((x): x is string => typeof x === 'string' && alive.has(x)) : []);
  } catch {
    return new Set();
  }
}

/** Opens or folds a project and returns the new set. Deleted projects are dropped as they go by. */
export function setSidebarProjectExpanded(userId: string, projectId: string, expanded: boolean, existing: Iterable<string>, known: readonly string[]): Set<string> {
  const alive = new Set(known);
  const next = new Set([...existing].filter((id) => alive.has(id)));
  if (expanded) next.add(projectId);
  else next.delete(projectId);
  try {
    if (next.size === 0) localStorage.removeItem(key(userId));
    else localStorage.setItem(key(userId), JSON.stringify([...next]));
  } catch {
    // Storage full or blocked: the change still applies until reload.
  }
  return next;
}

/** Folds every project and returns the empty set. */
export function clearSidebarExpandedProjects(userId: string): Set<string> {
  try {
    localStorage.removeItem(key(userId));
  } catch {
    // Storage blocked: the change still applies until reload.
  }
  return new Set();
}
