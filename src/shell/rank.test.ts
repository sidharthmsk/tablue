import { describe, expect, it } from 'vitest';
import { rank, type RankItem } from './rank.ts';

const items: RankItem[] = [
  { key: 'table:invoices', kind: 'table', label: 'Invoices', detail: 'table · Sales' },
  { key: 'table:clients', kind: 'table', label: 'Clients', detail: 'table · Sales' },
  { key: 'view:unpaid', kind: 'view', label: 'Unpaid', detail: 'view of Invoices · Sales' },
  { key: 'view:grid', kind: 'view', label: 'Grid', detail: 'view of Invoices · Sales' },
  { key: 'app:interview-board', kind: 'app', label: 'Interview board', detail: 'app · Hiring' },
  { key: 'table:candidates', kind: 'table', label: 'Candidates', detail: 'table · Hiring' },
  { key: 'view:pipeline', kind: 'view', label: 'Pipeline', detail: 'view of Candidates · Hiring' },
];

const labels = (query: string) => rank(items, query).map((i) => i.label);

describe('rank', () => {
  it('ranks the frame case: Invoices and Clients above the Unpaid view', () => {
    const out = labels('cli inv');
    expect(out.slice(0, 2).sort()).toEqual(['Clients', 'Invoices']);
    expect(out).toContain('Unpaid');
    expect(out.indexOf('Unpaid')).toBeGreaterThan(Math.max(out.indexOf('Clients'), out.indexOf('Invoices')));
    expect(out).not.toContain('Pipeline');
  });

  it('drops everything when a word appears nowhere', () => {
    expect(labels('zzz inv')).toEqual([]);
  });

  it('puts an exact label first, then one that starts with the query, then word starts', () => {
    expect(labels('Clients')[0]).toBe('Clients');
    expect(labels('inv')).toEqual(['Invoices', 'Grid', 'Unpaid']);
  });

  it('requires every word for a normal query', () => {
    expect(labels('sales cli')).toEqual(['Clients']);
    expect(labels('unpaid inv')).toEqual(['Unpaid']);
  });

  it('ignores case and matches camel-case word starts', () => {
    const camel: RankItem[] = [{ key: 'a', kind: 'table', label: 'ClientWork', detail: 'table · Sales' }];
    expect(rank(camel, 'work').map((i) => i.key)).toEqual(['a']);
    expect(rank(camel, 'Work').map((i) => i.key)).toEqual(['a']);
    expect(labels('INVOICES')[0]).toBe('Invoices');
  });

  it('breaks ties with recency, kind, then a shorter label', () => {
    const tied: RankItem[] = [
      { key: 'old', kind: 'table', label: 'Alpha', detail: 'table · Sales', recent: 3 },
      { key: 'new', kind: 'table', label: 'Anvil', detail: 'table · Sales', recent: 0 },
      { key: 'view', kind: 'view', label: 'Aardvark', detail: 'view of Sales · Sales', recent: 0 },
    ];
    expect(rank(tied, 'a').map((i) => i.key)).toEqual(['new', 'view', 'old']);
    const lengths: RankItem[] = [
      { key: 'long', kind: 'table', label: 'Companion', detail: 'table · Sales' },
      { key: 'short', kind: 'table', label: 'Company', detail: 'table · Sales' },
    ];
    expect(rank(lengths, 'compan').map((i) => i.key)).toEqual(['company', 'companion'].map((x) => (x === 'company' ? 'short' : 'long')));
  });
});
