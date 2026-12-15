import { useEffect, useRef, useState, type AnimationEvent } from 'react';

/**
 * Keeps a closing panel mounted until its `tb-*-out` keyframe has run. `open` going false starts
 * the exit; call `onAnimationEnd` on the animated element, and a timeout of 200 ms unmounts it if
 * that event never arrives. With reduced motion there is nothing to wait for.
 */
export function useExitAnimation(open: boolean) {
  const [mounted, setMounted] = useState(open);
  const [closing, setClosing] = useState(false);
  const timer = useRef<number | null>(null);

  function finish() {
    if (timer.current !== null) {
      window.clearTimeout(timer.current);
      timer.current = null;
    }
    setClosing(false);
    setMounted(false);
  }

  useEffect(() => {
    if (open) {
      if (timer.current !== null) {
        window.clearTimeout(timer.current);
        timer.current = null;
      }
      setMounted(true);
      setClosing(false);
      return;
    }
    if (!mounted) return;
    if (window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) {
      finish();
      return;
    }
    setClosing(true);
    timer.current = window.setTimeout(finish, 200);
    return () => {
      if (timer.current !== null) {
        window.clearTimeout(timer.current);
        timer.current = null;
      }
    };
  }, [open, mounted]);

  const onAnimationEnd = (e: AnimationEvent) => {
    // Ignore an animation that bubbled up from a child.
    if (e.target !== e.currentTarget) return;
    if (closing) finish();
  };

  return { mounted, closing, onAnimationEnd };
}
