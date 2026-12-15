import { describe, expect, it } from 'vitest';
import { EMOJIS, searchEmoji, typedEmoji } from './emojis.ts';

describe('searchEmoji', () => {
  it('matches word prefixes, every term', () => {
    expect(searchEmoji('mon').map((e) => e.emoji)).toEqual(expect.arrayContaining(['💰', '💵', '🪙']));
    expect(searchEmoji('heart gr').map((e) => e.emoji)).toEqual(['💚']);
    expect(searchEmoji('  ')).toHaveLength(EMOJIS.length);
    expect(searchEmoji('zzzz')).toEqual([]);
  });

  it('finds a pasted emoji by itself', () => {
    expect(searchEmoji('📚').map((e) => e.emoji)).toEqual(['📚']);
  });

  it('every listed emoji passes the server rule', () => {
    for (const e of EMOJIS) expect(typedEmoji(e.emoji), e.emoji).toBe(e.emoji);
    expect(new Set(EMOJIS.map((e) => e.emoji)).size).toBe(EMOJIS.length);
  });
});

describe('typedEmoji', () => {
  it('takes one emoji, trimmed, and nothing else', () => {
    expect(typedEmoji(' 🦄 ')).toBe('🦄');
    expect(typedEmoji('👨‍👩‍👧')).toBe('👨‍👩‍👧');
    expect(typedEmoji('1️⃣')).toBe('1️⃣');
    for (const bad of ['', 'cat', '1', '🦄 🦄', 'é', 'नमस्ते', '<b>']) expect(typedEmoji(bad), bad).toBeNull();
  });
});
