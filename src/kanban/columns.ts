import { useEffect, useMemo, useReducer, useRef } from 'react';
import type { Field, SortItem, Where } from '../../shared/types.ts';
import { recordCache, RecordList, type Column, type RecordScope } from '../stores/records.ts';
import { useStore } from '../stores/store.ts';
import type { ColumnSpec } from './KanbanColumn.tsx';

/** Records a column loads at a time. */
export const COLUMN_PAGE = 50;

/** "No status" for the side panel, then a column per shown choice, each its own slice of the view's records. */
export function columnSpecs(stack: Field, hidden: string[], where: Where | undefined, search: string | undefined, fields: string[], sort: SortItem[] = []): ColumnSpec[] {
  const column: Column = { stack: stack.id, boardWhere: where };
  const scoped = (w: Where): RecordScope => ({ where: where ? { and: [where, w] } : w, search, sort, fields });
  const out: ColumnSpec[] = [];
  out.push({ key: 'empty', choice: null, label: `No ${stack.name}`, scope: scoped({ [stack.id]: { empty: true } } as Where), column });
  for (const choice of stack.options.choices ?? []) {
    if (!choice.id || hidden.includes(choice.id)) continue;
    out.push({ key: choice.id, choice, label: choice.name, scope: scoped({ [stack.id]: { is: choice.name } } as Where), column });
  }
  return out;
}

/** One list per column, kept while its scope stays the same. Re-renders on list and cache changes. */
export function useColumnLists(tableId: string, specs: ColumnSpec[]): Map<string, RecordList> {
  const pool = useRef(new Map<string, RecordList>());
  const key = JSON.stringify(specs.map((s) => [s.key, s.scope, s.column]));
  const lists = useMemo(() => {
    const next = new Map<string, RecordList>();
    const kept = new Map<string, RecordList>();
    for (const s of specs) {
      const k = JSON.stringify([s.scope, s.column]);
      const list = pool.current.get(k) ?? new RecordList(recordCache(tableId), s.scope, COLUMN_PAGE, s.column);
      next.set(s.key, list);
      kept.set(k, list);
    }
    pool.current = kept;
    return next;
  }, [tableId, key]);
  const [, rerender] = useReducer((n: number) => n + 1, 0);
  useEffect(() => {
    const offs = [...lists.values()].map((list) => {
      list.attach();
      return list.store.subscribe(rerender);
    });
    return () => {
      offs.forEach((off) => off());
      lists.forEach((list) => list.detach());
    };
  }, [lists]);
  useStore(recordCache(tableId).version);
  return lists;
}
