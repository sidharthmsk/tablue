/** Why a search result without an excerpt still matched, when the visible title/file name does not contain the query. */
export function searchMatchLabel(visibleText: readonly string[], query: string | undefined, hasSnippet: boolean): string | null {
  const needle = query?.trim().toLowerCase();
  if (!needle || hasSnippet) return null;
  const visible = visibleText.join(' ').toLowerCase();
  return needle.split(/\s+/).every((word) => visible.includes(word)) ? null : 'matched in file text';
}
