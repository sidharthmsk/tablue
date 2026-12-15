import { parseValue } from '../../shared/paste.ts';
import type { CellValue, Field, Where } from '../../shared/types.ts';

/**
 * The values a new record starts with so it usually stays in the view: each
 * `is` condition of a top-level `and`, or a lone `is` condition, and a
 * multiple select's "has all of" or "has any of".
 */
export function prefill(where: Where | null, fields: Field[], me: string): Record<string, CellValue> {
  if (!where) return {};
  const obj = where as Record<string, unknown>;
  if (Array.isArray(obj.or)) return {};
  const conditions = Array.isArray(obj.and) ? (obj.and as Where[]) : [where];
  const out: Record<string, CellValue> = {};
  for (const w of conditions) {
    const keys = Object.keys(w);
    if (keys.length !== 1) continue;
    const field = fields.find((f) => f.id === keys[0]);
    if (!field || field.broken || field.id in out) continue;
    const operand = (w as Record<string, unknown>)[field.id];
    let value: unknown = operand;
    if (operand !== null && typeof operand === 'object' && !Array.isArray(operand)) {
      const ops = Object.keys(operand);
      if (ops.length !== 1) continue;
      const op = ops[0];
      value = (operand as Record<string, unknown>)[op];
      // A multiple select stays in "has all of" with all of them, and in "has any of" with the first.
      if (field.type === 'multiSelect' && op === 'hasAny' && Array.isArray(value)) value = value.slice(0, 1);
      else if (op !== 'is' && !(field.type === 'multiSelect' && op === 'hasAll')) continue;
    }
    const fitted = fit(field, value, me);
    if (fitted !== undefined) out[field.id] = fitted;
  }
  return out;
}

function fit(field: Field, value: unknown, me: string): CellValue | undefined {
  if (value === null || value === '') return undefined;
  switch (field.type) {
    case 'checkbox':
      return typeof value === 'boolean' ? value : undefined;
    case 'number':
    case 'currency':
      return typeof value === 'number' ? value : undefined;
    case 'user':
      return typeof value === 'string' ? (value === 'me' ? me : value) : undefined;
    case 'link':
    case 'attachment':
      return undefined;
    case 'multiSelect': {
      if (!Array.isArray(value)) return undefined;
      const names = (field.options.choices ?? []).map((c) => c.name);
      const kept = value.filter((v): v is string => typeof v === 'string' && names.includes(v));
      return kept.length > 0 ? [...new Set(kept)] : undefined;
    }
    case 'singleSelect':
    case 'email':
    case 'url':
    case 'phone': {
      // The server checks these on write but not in filters, so a stale filter value would make every create fail.
      if (typeof value !== 'string') return undefined;
      const parsed = parseValue(field, value, { users: [] });
      return parsed.ok && parsed.value !== null ? parsed.value : undefined;
    }
    default:
      return typeof value === 'string' ? value : undefined;
  }
}
