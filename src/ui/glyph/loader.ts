import type { Bits } from './bits.ts';

/** Cell order: around the edge clockwise from the top left, then the centre. */
export const SPIRAL: readonly number[] = [0, 1, 2, 5, 8, 7, 6, 3, 4];
export const STEP_MS = 120;
const TRAIL = 2;

/**
 * The cells at a step: the head in the accent, the two before it lit. The trail
 * only reaches back to earlier steps, so step 0 shows the head alone.
 */
export function loaderFrame(step: number): Bits {
  const out = Array<string>(9).fill('0');
  for (let k = TRAIL; k >= 1; k--) {
    if (step - k < 0) continue;
    out[SPIRAL[(step - k) % SPIRAL.length]] = '1';
  }
  out[SPIRAL[step % SPIRAL.length]] = '2';
  return out.join('');
}
