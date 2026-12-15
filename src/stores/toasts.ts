import { createStore } from './store.ts';

export interface ToastAction {
  label: string;
  onSelect: () => void;
}

export interface Toast {
  id: number;
  message: string;
  action?: ToastAction;
}

export const toasts = createStore<Toast[]>([]);
let nextId = 1;

/** Shows `message` at the bottom of the screen for a few seconds, longer when it has an action. */
export function showToast(message: string, action?: ToastAction) {
  const id = nextId++;
  toasts.set([...toasts.get(), { id, message, action }]);
  setTimeout(() => dismissToast(id), action ? 8000 : 5000);
}

export function dismissToast(id: number) {
  toasts.set(toasts.get().filter((t) => t.id !== id));
}
