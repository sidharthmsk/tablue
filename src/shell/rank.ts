/** The kinds Ctrl+K lists: apps and tables tie; a view ranks below both. */
export type RankKind = 'app' | 'table' | 'view';

export interface RankItem {
  key: string;
  kind: RankKind;
  label: string;
  /** The kind and project shown beside the label: "table · Sales", "view of Invoices · Sales". */
  detail: string;
  /** Position in the recents list, 0 newest. */
  recent?: number;
}

/** The query's words, lower-cased. */
function words(query: string): string[] {
  return query.toLowerCase().split(/\s+/).filter(Boolean);
}

/** `text` lower-cased; offsets line up with the original for the case-change check. */
function startsWord(text: string, lower: string, at: number): boolean {
  if (at === 0) return true;
  const prev = text[at - 1];
  if (prev === ' ' || prev === '›' || prev === '-' || prev === '_') return true;
  return /[a-z]/.test(prev) && /[A-Z]/.test(text[at]);
}

/** A word matches at the start of a word of `text`, anywhere in it. */
function wordStart(text: string, lower: string, word: string): boolean {
  for (let at = lower.indexOf(word); at !== -1; at = lower.indexOf(word, at + 1)) {
    if (startsWord(text, lower, at)) return true;
  }
  return false;
}

function kindRank(kind: RankKind): number {
  return kind === 'view' ? 1 : 0;
}

/**
 * Ranks apps, tables and views against `query` in one list.
 *
 * Every word must match the label or detail at a word start, or fall back to
 * substring matching. Exact label, then a label that starts with the query,
 * then every word at a word start, then substrings. When no item matches every
 * word (the frames' "cli inv"), items matching some words are shown instead.
 * Ties go to recency, then kind (app = table > view), then a shorter label.
 */
export function rank(items: readonly RankItem[], query: string): RankItem[] {
  const qs = words(query);
  if (qs.length === 0) return [...items];
  const whole = qs.join(' ');

  const scored = items.flatMap((item) => {
    const label = item.label.toLowerCase();
    const hay = `${item.label} ${item.detail}`;
    const lower = hay.toLowerCase();
    const matched = qs.filter((w) => lower.includes(w)).length;
    const allWords = matched === qs.length;
    const allStarts = qs.every((w) => wordStart(hay, lower, w));
    const score = label === whole ? 0 : label.startsWith(whole) ? 1 : allStarts ? 2 : allWords ? 3 : 4;
    return [{ item, score, matched }];
  });

  const strict = scored.filter((s) => s.matched === qs.length);
  const universe = items.map((i) => `${i.label} ${i.detail}`.toLowerCase()).join(' ');
  const allowed = strict.length > 0 ? strict : qs.every((w) => universe.includes(w)) ? scored.filter((s) => s.matched > 0) : [];

  return allowed
    .sort((a, b) =>
      a.score - b.score
      || b.matched - a.matched
      || (a.item.recent ?? Number.MAX_SAFE_INTEGER) - (b.item.recent ?? Number.MAX_SAFE_INTEGER)
      || kindRank(a.item.kind) - kindRank(b.item.kind)
      || a.item.label.length - b.item.label.length
      || a.item.label.localeCompare(b.item.label))
    .map((s) => s.item);
}
