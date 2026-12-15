import { describe, expect, it } from 'vitest';
import { loaderFrame, SPIRAL } from './loader.ts';

describe('loaderFrame', () => {
  it('walks the spiral', () => {
    expect(SPIRAL).toEqual([0, 1, 2, 5, 8, 7, 6, 3, 4]);
  });
  it('starts with just the head', () => {
    expect(loaderFrame(0)).toBe('200000000');
  });
  it('trails two lit cells behind the accent head', () => {
    // step 2: head at cell 2, trail at cells 1 and 0
    expect(loaderFrame(2)).toBe('112000000');
    // step 4: head at cell 8, trail at cells 5 and 2
    expect(loaderFrame(4)).toBe('001001002');
  });
  it('wraps around the spiral', () => {
    // step 9 = step 0 of the next lap: head at cell 0, trail at cells 4 and 3 (the end of the last lap)
    expect(loaderFrame(9)).toBe('200110000');
  });
});
