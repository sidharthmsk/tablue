import '@fontsource-variable/geist';
import '@fontsource-variable/geist-mono';
import './ui/tabula.css';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './shell/App.tsx';
import { watchPointerModality } from './ui/pointerModality.ts';
import { applyTheme, watchSystemTheme } from './ui/theme.ts';

applyTheme();
watchSystemTheme();
watchPointerModality();

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
