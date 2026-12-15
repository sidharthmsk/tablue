import { describe, expect, it } from 'vitest';
import { sectionFor, visibleSections } from './sections.ts';

const keys = (isAdmin: boolean, passwords: boolean) => visibleSections(isAdmin, passwords).map((s) => s.key);

describe('visibleSections', () => {
  it('gives a member their own sections', () => {
    expect(keys(false, true)).toEqual(['account', 'appearance', 'agents']);
  });
  it('gives an admin all six', () => {
    expect(keys(true, true)).toEqual(['account', 'appearance', 'agents', 'search', 'invite', 'people']);
  });
  it('has no Invite without password sign-in', () => {
    expect(keys(true, false)).toEqual(['account', 'appearance', 'agents', 'search', 'people']);
  });
});

describe('sectionFor', () => {
  it('is Account for /settings', () => {
    expect(sectionFor(null, visibleSections(false, true)).key).toBe('account');
  });
  it('is the section asked for', () => {
    expect(sectionFor('appearance', visibleSections(false, true)).key).toBe('appearance');
  });
  it('falls back to Account for a hidden section', () => {
    expect(sectionFor('search', visibleSections(false, true)).key).toBe('account');
  });
});
