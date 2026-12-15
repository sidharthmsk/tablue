import type { CellValue, Choice, TagColor } from '../../../shared/types.ts';

/** A multi select's option names, or none when the cell holds something else. */
export function namesOf(value: CellValue | undefined): string[] {
  return Array.isArray(value) ? value.filter((v): v is string => typeof v === 'string') : [];
}

/** The colors a select option can take, in the order new options get them. */
export const OPTION_COLORS: TagColor[] = ['blue', 'green', 'orange', 'purple', 'red', 'yellow', 'gray'];

/** The color a new option gets: the next one round the palette, skipping gray. */
export function nextColor(choices: readonly Choice[]): TagColor {
  return OPTION_COLORS[choices.length % 6];
}

/** Options whose name contains the search, ignoring case and spaces at the ends. */
export function matchingChoices(choices: readonly Choice[], query: string): Choice[] {
  const q = query.trim().toLowerCase();
  return q ? choices.filter((c) => c.name.toLowerCase().includes(q)) : [...choices];
}

/**
 * The name "Create …" would add for this search, or null when the search is
 * blank or already names an option (ignoring case, so "urgent" can't sit
 * beside "Urgent").
 */
export function creatableName(choices: readonly Choice[], query: string): string | null {
  const name = query.trim().replace(/\s+/g, ' ');
  if (!name) return null;
  const l = name.toLowerCase();
  return choices.some((c) => c.name.toLowerCase() === l) ? null : name;
}

/** Adds `name` at the end, or takes it out. Picks keep their order. */
export function toggleName(chosen: readonly string[], name: string): string[] {
  return chosen.includes(name) ? chosen.filter((n) => n !== name) : [...chosen, name];
}

/** What a multiple select saves: null for none, as the API stores it. */
export function savedNames(chosen: readonly string[]): string[] | null {
  return chosen.length > 0 ? [...chosen] : null;
}
