import { useEffect, useState } from 'react';
import { useStore } from '../stores/store.ts';
import { dismissToast, toasts, type Toast } from '../stores/toasts.ts';
import { useExitAnimation } from './useExitAnimation.ts';

export function Toasts() {
  const list = useStore(toasts);
  // Toasts leave the store at once; keep the ones that are animating out here until they finish.
  const [rows, setRows] = useState<Toast[]>(list);
  useEffect(() => {
    setRows((prev) => {
      const added = list.filter((t) => !prev.some((r) => r.id === t.id));
      return added.length ? [...prev, ...added] : prev;
    });
  }, [list]);
  const remove = (id: number) => setRows((prev) => prev.filter((r) => r.id !== id));
  return (
    <div className="tb-toasts" role="status" aria-live="polite">
      {rows.map((t) => <ToastRow key={t.id} toast={t} open={list.some((x) => x.id === t.id)} onGone={remove} />)}
    </div>
  );
}

function ToastRow({ toast: t, open, onGone }: { toast: Toast; open: boolean; onGone: (id: number) => void }) {
  const { mounted, closing, onAnimationEnd } = useExitAnimation(open);
  useEffect(() => {
    if (!mounted) onGone(t.id);
  }, [mounted]);
  if (!mounted) return null;
  return (
    <div className="tb-toast" data-closing={closing ? '' : undefined} onAnimationEnd={onAnimationEnd}>
      <span>{t.message}</span>
      {t.action && (
        <button
          type="button"
          className="tb-toast__action"
          onClick={() => {
            dismissToast(t.id);
            t.action!.onSelect();
          }}
        >
          {t.action.label}
        </button>
      )}
    </div>
  );
}
