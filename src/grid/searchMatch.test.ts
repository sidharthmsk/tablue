import { describe, expect, it } from 'vitest';
import { searchMatchLabel } from './searchMatch.ts';

describe('searchMatchLabel', () => {
  it('explains a hidden-text match when the visible title and file name do not match', () => {
    expect(searchMatchLabel(['Globex home policy', 'globex-policy.pdf'], 'annual review', false)).toBe('matched in file text');
  });

  it('does not repeat a visible title or file-name match', () => {
    expect(searchMatchLabel(['annual review'], 'annual review', false)).toBeNull();
    expect(searchMatchLabel(['policy', 'annual-review.pdf'], 'annual review', false)).toBeNull();
  });

  it('does not add a label when there is no search or a snippet already explains it', () => {
    expect(searchMatchLabel(['policy'], undefined, false)).toBeNull();
    expect(searchMatchLabel(['policy'], 'annual review', true)).toBeNull();
  });
});
