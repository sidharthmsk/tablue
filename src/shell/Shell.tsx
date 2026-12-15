import { useEffect, useState } from 'react';
import type { User } from '../../shared/types.ts';
import { startEvents } from '../events.ts';
import type { Route } from '../router.ts';
import { useStore } from '../stores/store.ts';
import { loadWorkspace, workspace } from '../stores/workspace.ts';
import { AppScreen } from '../apps/AppScreen.tsx';
import { DiagramPage } from '../diagram/DiagramPage.tsx';
import { TablePage } from '../table/TablePage.tsx';
import { Toasts } from '../ui/Toasts.tsx';
import { useMedia } from '../ui/useMedia.ts';
import { Home } from './Home.tsx';
import { MobileNav } from './MobileNav.tsx';
import { MobileNavFoot } from './MobileNavFoot.tsx';
import { NotFound } from './NotFound.tsx';
import { Settings } from './Settings.tsx';
import { Sidebar, SidebarButton } from './Sidebar.tsx';
import { CommandK } from './CommandK.tsx';
import { Shortcuts } from './Shortcuts.tsx';
import { setSidebarCollapsed, sidebarCollapsed } from './sidebar/collapsed.ts';
import { sidebarOpen } from './sidebar/navOpen.ts';

export function Shell({ route, me }: { route: Route; me: User }) {
  const ws = useStore(workspace);
  const [loadError, setLoadError] = useState(false);
  // Phones get the navigation sheet; every wider window keeps the sidebar and its rail.
  const phone = useMedia('(max-width: 767px)');

  useEffect(() => {
    loadWorkspace().catch(() => setLoadError(true));
  }, []);
  useEffect(() => startEvents(), []);

  const sheetOpen = useStore(sidebarOpen);
  const [focusNavFilter, setFocusNavFilter] = useState(false);
  // The sheet closes when a link in it is followed, and on Esc.
  useEffect(() => sidebarOpen.set(false), [route]);
  // A window grown past the phone breakpoint has no sheet to show.
  useEffect(() => {
    if (!phone) sidebarOpen.set(false);
  }, [phone]);
  useEffect(() => {
    if (!sheetOpen) setFocusNavFilter(false);
  }, [sheetOpen]);
  useEffect(() => {
    if (!sheetOpen) return;
    function onKeyDown(e: KeyboardEvent) {
      if (e.key === 'Escape' && !document.querySelector('.tb-popover, dialog[open]')) sidebarOpen.set(false);
    }
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [sheetOpen]);

  const [palette, setPalette] = useState<{ q: string } | null>(null);
  const [help, setHelp] = useState(false);
  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      const mod = (e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey;
      if (mod && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setPalette((open) => (open ? null : { q: '' }));
      } else if (e.key === '/' && !e.metaKey && !e.ctrlKey && !e.altKey && !(e.target as HTMLElement).closest?.('input, textarea, select, [contenteditable="true"]') && !document.querySelector('dialog[open], .tb-popover')) {
        e.preventDefault();
        // A collapsed sidebar opens first, then the box takes focus; on a phone the sheet brings its own.
        if (matchMedia('(max-width: 767px)').matches) {
          setFocusNavFilter(true);
          sidebarOpen.set(true);
        } else {
          if (sidebarCollapsed.get()) setSidebarCollapsed(false);
          requestAnimationFrame(() => document.getElementById('tb-sidebar-filter')?.focus());
        }
      } else if (e.key === '?' && !e.metaKey && !e.ctrlKey && !(e.target as HTMLElement).closest?.('input, textarea, select, [contenteditable="true"]') && !document.querySelector('dialog[open], .tb-popover')) {
        e.preventDefault();
        setHelp(true);
      }
      // ⌘\ folds the desktop sidebar to its rail and back.
      if ((e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey && e.key === '\\') {
        e.preventDefault();
        setSidebarCollapsed(!sidebarCollapsed.get());
      }
    }
    document.addEventListener('keydown', onKeyDown, true);
    return () => document.removeEventListener('keydown', onKeyDown, true);
  }, []);

  let page;
  if (loadError) {
    page = (
      <div className="tb-page">
        <p className="tb-form-error">Couldn't load the workspace. Reload the page to try again.</p>
      </div>
    );
  } else if (route.name === 'home') {
    page = <Home me={me} workspace={ws} />;
  } else if (route.name === 'settings') {
    page = <Settings me={me} workspace={ws} section={route.section} />;
  } else if (route.name === 'table') {
    page = <TablePage key={route.tableId} tableId={route.tableId} viewId={route.viewId} recordId={route.recordId} me={me} workspace={ws} />;
  } else if (route.name === 'diagram') {
    page = <DiagramPage key={route.projectId} projectId={route.projectId} workspace={ws} />;
  } else if (route.name === 'app') {
    page = <AppScreen key={route.appId} appId={route.appId} record={route.record} me={me} workspace={ws} route={route} />;
  } else {
    page = <NotFound />;
  }

  return (
    <div className="tb-app">
      <a className="tb-skip" href="#tb-main">Skip to content</a>
      {phone ? (
        <MobileNav route={route} workspace={ws} me={me} focusFilter={focusNavFilter} onSearch={(q = '') => { sidebarOpen.set(false); setPalette({ q }); }} />
      ) : (
        <Sidebar route={route} workspace={ws} me={me} onSearch={(q = '') => { setPalette({ q }); }} />
      )}
      <main className="tb-main" id="tb-main" tabIndex={-1}>
        {/* Table, diagram and app pages have their own header with this button in it; the rest share this top bar. */}
        {route.name !== 'table' && route.name !== 'diagram' && route.name !== 'app' && (
          <div className="tb-topbar">
            <SidebarButton />
            <span className="tb-topbar__title">{route.name === 'home' ? (phone ? 'Home' : 'Workspace') : route.name === 'settings' ? 'Settings' : 'Tablue'}</span>
            {route.name === 'home' && !phone && ws && <span className="tb-topbar__meta">{ws.projects.length} {ws.projects.length === 1 ? 'project' : 'projects'}</span>}
          </div>
        )}
        {page}
      </main>
      {phone && !sheetOpen && <MobileNavFoot route={route} me={me} className="tb-mobile-tabbar" />}
      {palette && ws && <CommandK route={route} workspace={ws} me={me} initialQuery={palette.q} onClose={() => setPalette(null)} onHelp={() => setHelp(true)} onToggleSidebar={() => setSidebarCollapsed(!sidebarCollapsed.get())} />}
      {help && <Shortcuts onClose={() => setHelp(false)} />}
      <Toasts />
    </div>
  );
}
