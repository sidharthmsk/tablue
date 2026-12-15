import { describe, expect, it } from 'vitest';
import type { Choice } from '../../../shared/types.ts';
import { creatableName, matchingChoices, nextColor, savedNames, toggleName } from './options.ts';

const choices: Choice[] = [
  { name: 'Urgent', color: 'red' },
  { name: 'Travel', color: 'blue' },
  { name: 'Software', color: 'green' },
];

describe('multiple select options', () => {
  it('searches names ignoring case', () => {
    expect(matchingChoices(choices, ' ur ').map((c) => c.name)).toEqual(['Urgent']);
    expect(matchingChoices(choices, 'T').map((c) => c.name)).toEqual(['Urgent', 'Travel', 'Software']);
    expect(matchingChoices(choices, '')).toHaveLength(3);
  });

  it('offers to create only a new, non-blank name', () => {
    expect(creatableName(choices, '  Home   office ')).toBe('Home office');
    expect(creatableName(choices, 'urgent')).toBeNull();
    expect(creatableName(choices, '   ')).toBeNull();
  });

  it('toggles picks in the order they were made', () => {
    expect(toggleName(['Travel'], 'Urgent')).toEqual(['Travel', 'Urgent']);
    expect(toggleName(['Travel', 'Urgent'], 'Travel')).toEqual(['Urgent']);
    expect(savedNames([])).toBeNull();
    expect(savedNames(['Urgent'])).toEqual(['Urgent']);
  });

  it('colors new options round the palette', () => {
    expect(nextColor([])).toBe('blue');
    expect(nextColor(choices)).toBe('purple');
    expect(nextColor([...choices, ...choices])).toBe('blue');
  });
});
