/** A document record's title from an upload's file name. */
export function documentTitle(name: string): string {
  const trimmed = name.trim();
  const dot = trimmed.lastIndexOf('.');
  const title = dot > 0 && dot < trimmed.length - 1 ? trimmed.slice(0, dot).trim() : trimmed.startsWith('.') ? '' : trimmed;
  return title || 'Untitled document';
}
