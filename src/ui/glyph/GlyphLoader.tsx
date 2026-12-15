import { useEffect, useState } from 'react';
import { LOGO } from './bits.ts';
import { Glyph } from './Glyph.tsx';
import { loaderFrame, STEP_MS } from './loader.ts';

const DELAY_MS = 150;

/** The only loading indicator. Waits 150 ms so quick loads show nothing; still under reduced motion. */
export function GlyphLoader({ size = 40, label = 'Loading', page = false }: { size?: number; label?: string; page?: boolean }) {
  const cls = page ? 'tb-loader tb-loader--page' : 'tb-loader';
  const [step, setStep] = useState(-1);
  useEffect(() => {
    const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    let timer: number | undefined;
    const start = window.setTimeout(() => {
      setStep(0);
      if (!reduce) timer = window.setInterval(() => setStep((s) => s + 1), STEP_MS);
    }, DELAY_MS);
    return () => { window.clearTimeout(start); window.clearInterval(timer); };
  }, []);
  if (step < 0) return <div className={cls} aria-busy="true" />;
  const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  return (
    <div className={cls} role="status" aria-label={label}>
      <Glyph bits={reduce ? LOGO : loaderFrame(step)} size={size} dim={0.14} className={reduce ? 'tb-loader__pulse' : undefined} />
    </div>
  );
}
