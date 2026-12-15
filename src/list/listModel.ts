import type { Field } from '../../shared/types.ts';
import type { ColumnSpec } from '../kanban/KanbanColumn.tsx';

/** The empty group sits first, then the choices in their own order. */
export function orderSections(specs: ColumnSpec[]): ColumnSpec[] {
  return [...specs.filter((s) => s.key === 'empty'), ...specs.filter((s) => s.key !== 'empty')];
}

/** The first field in the row that reads as a number, for a section's sum. */
export function firstNumericField(fields: Field[]): Field | null {
  return fields.find((f) => f.type === 'number' || f.type === 'currency') ?? null;
}
