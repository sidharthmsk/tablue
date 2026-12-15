import type { FieldType, ViewType } from '../../shared/types.ts';

const paths = {
  palette: (
    <>
      <path d="M8 2.5a5.5 5.5 0 0 0 0 11c.8 0 1.25-.55 1.25-1.15 0-.6-.45-.85-.45-1.4 0-.6.5-1.05 1.1-1.05h1.35A2.25 2.25 0 0 0 13.5 7.65C13.5 4.8 11.05 2.5 8 2.5Z" />
      <circle cx="5.25" cy="7.25" r=".6" fill="currentColor" stroke="none" />
      <circle cx="7.25" cy="5" r=".6" fill="currentColor" stroke="none" />
      <circle cx="10.25" cy="5.5" r=".6" fill="currentColor" stroke="none" />
    </>
  ),
  bot: (
    <>
      <rect x="3" y="5.5" width="10" height="7.5" rx="2" />
      <path d="M8 5.5V3M6 9h.01M10 9h.01M1.75 9v1.5M14.25 9v1.5" />
      <circle cx="8" cy="2.5" r=".6" fill="currentColor" stroke="none" />
    </>
  ),
  user: (
    <>
      <circle cx="8" cy="5.25" r="2.5" />
      <path d="M3.5 13c.45-2.2 2.1-3.4 4.5-3.4s4.05 1.2 4.5 3.4" />
    </>
  ),
  users: (
    <>
      <circle cx="6" cy="5.75" r="2.25" />
      <path d="M1.75 13c.5-2 2.15-3.1 4.25-3.1s3.75 1.1 4.25 3.1M10.5 3.6a2.25 2.25 0 0 1 0 4.3M11.75 10.1c1.25.4 2.15 1.4 2.5 2.9" />
    </>
  ),
  download: <path d="M8 2.75v7.5M4.75 7 8 10.25 11.25 7M3 13.25h10" />,
  home: <path d="M2.75 7.25 8 2.75l5.25 4.5V13a.5.5 0 0 1-.5.5h-3V10h-3.5v3.5h-3a.5.5 0 0 1-.5-.5Z" />,
  table: (
    <>
      <rect x="2.5" y="3" width="11" height="10" rx="1.5" />
      <path d="M2.5 6.5h11M2.5 10h11M6.5 6.5V13" />
    </>
  ),
  kanban: (
    <>
      <rect x="2.5" y="3" width="3" height="10" rx="1" />
      <rect x="6.5" y="3" width="3" height="6.5" rx="1" />
      <rect x="10.5" y="3" width="3" height="8" rx="1" />
    </>
  ),
  gallery: (
    <>
      <rect x="2.5" y="2.5" width="4.75" height="4.75" rx="1" />
      <rect x="8.75" y="2.5" width="4.75" height="4.75" rx="1" />
      <rect x="2.5" y="8.75" width="4.75" height="4.75" rx="1" />
      <rect x="8.75" y="8.75" width="4.75" height="4.75" rx="1" />
    </>
  ),
  calendar: (
    <>
      <rect x="2.5" y="3.5" width="11" height="10" rx="1.5" />
      <path d="M2.5 6.75h11M5.5 2.25v2.5M10.5 2.25v2.5" />
    </>
  ),
  globe: (
    <>
      <circle cx="8" cy="8" r="5.5" />
      <path d="M2.5 8h11M8 2.5c1.6 1.6 2.4 3.45 2.4 5.5S9.6 11.9 8 13.5C6.4 11.9 5.6 10.05 5.6 8S6.4 4.1 8 2.5Z" />
    </>
  ),
  copy: (
    <>
      <rect x="5.5" y="5.5" width="8" height="8" rx="1.5" />
      <path d="M10.5 5.5V4A1.5 1.5 0 0 0 9 2.5H4A1.5 1.5 0 0 0 2.5 4v5A1.5 1.5 0 0 0 4 10.5h1.5" />
    </>
  ),
  drag: (
    <>
      <circle cx="6" cy="4.5" r=".9" fill="currentColor" />
      <circle cx="10" cy="4.5" r=".9" fill="currentColor" />
      <circle cx="6" cy="8" r=".9" fill="currentColor" />
      <circle cx="10" cy="8" r=".9" fill="currentColor" />
      <circle cx="6" cy="11.5" r=".9" fill="currentColor" />
      <circle cx="10" cy="11.5" r=".9" fill="currentColor" />
    </>
  ),
  form: (
    <>
      <rect x="3" y="2.5" width="10" height="11" rx="1.5" />
      <path d="M5.5 5.5h5M5.5 8h5M5.5 10.5h3" />
    </>
  ),
  notes: (
    <>
      <path d="M4 2.5h5.5L12 5v8.5H4z" />
      <path d="M9.5 2.5V5H12M6 8h4M6 10.5h2.5" />
    </>
  ),
  settings: (
    <>
      <path d="M3 5h6M11.5 5H13M3 11h1.5M7 11h6" />
      <circle cx="10.25" cy="5" r="1.25" />
      <circle cx="5.75" cy="11" r="1.25" />
    </>
  ),
  sun: (
    <>
      <circle cx="8" cy="8" r="3" />
      <path d="M8 1.5v1.75M8 12.75v1.75M1.5 8h1.75M12.75 8h1.75M3.4 3.4l1.25 1.25M11.35 11.35l1.25 1.25M12.6 3.4l-1.25 1.25M4.65 11.35 3.4 12.6" />
    </>
  ),
  moon: <path d="M12.75 9.4A5 5 0 0 1 6.6 3.25a5.25 5.25 0 1 0 6.15 6.15Z" />,
  inbox: (
    <>
      <path d="M2.5 9.25 4.25 3.5h7.5l1.75 5.75V12a.5.5 0 0 1-.5.5h-10a.5.5 0 0 1-.5-.5Z" />
      <path d="M2.5 9.25h3l.75 1.5h3.5l.75-1.5h3" />
    </>
  ),
  layers: (
    <>
      <path d="M8 2.25 13.5 5.5 8 8.75 2.5 5.5Z" />
      <path d="M2.5 8.5 8 11.75 13.5 8.5" />
    </>
  ),
  chevron: <path d="M4.5 6.25 8 9.75l3.5-3.5" />,
  chevronRight: <path d="M6.25 4.5 9.75 8l-3.5 3.5" />,
  chevronLeft: <path d="M9.75 4.5 6.25 8l3.5 3.5" />,
  upload: <path d="M8 10V3.5M5 6.5 8 3.5l3 3M3.5 10.5v2h9v-2" />,
  arrowUp: <path d="M8 12.5v-9M4.75 6.75 8 3.5l3.25 3.25" />,
  arrowDown: <path d="M8 3.5v9M4.75 9.25 8 12.5l3.25-3.25" />,
  star: <path d="M8 2.5l1.65 3.4 3.72.52-2.7 2.62.65 3.7L8 10.98l-3.32 1.76.65-3.7-2.7-2.62 3.72-.52Z" />,
  plus: <path d="M8 3.5v9M3.5 8h9" />,
  app: (
    <>
      <rect x="2.5" y="2.5" width="11" height="11" rx="2" />
      <path d="M6.5 6.5 5 8l1.5 1.5M9.5 6.5 11 8l-1.5 1.5" />
    </>
  ),
  code: <path d="M5.5 5 2.5 8l3 3M10.5 5l3 3-3 3" />,
  lock: (
    <>
      <rect x="3.5" y="7" width="9" height="6.5" rx="1.25" />
      <path d="M5.5 7V5.25a2.5 2.5 0 0 1 5 0V7" />
    </>
  ),
  more: (
    <>
      <circle cx="4" cy="8" r=".9" fill="currentColor" />
      <circle cx="8" cy="8" r=".9" fill="currentColor" />
      <circle cx="12" cy="8" r=".9" fill="currentColor" />
    </>
  ),
  close: <path d="M4.5 4.5l7 7M11.5 4.5l-7 7" />,
  expand: <path d="M9.5 2.75h3.75V6.5M13.25 2.75 9 7M6.5 13.25H2.75V9.5M2.75 13.25 7 9" />,
  check: <path d="M4 8.25 6.75 11 12 5.5" />,
  bolt: <path d="M9 2.75 3.75 9.25h3.5L7 13.25l5.25-6.5h-3.5Z" />,
  warning: <path d="M8 2.75 13.75 12.75H2.25ZM8 6.75v2.5M8 11.25v.01" />,
  filter: <path d="M2.75 4h10.5M4.75 8h6.5M6.75 12h2.5" />,
  sort: <path d="M5 3v10M2.75 10.75 5 13l2.25-2.25M11 13V3M8.75 5.25 11 3l2.25 2.25" />,
  group: (
    <>
      <rect x="2.5" y="3" width="11" height="4" rx="1" />
      <rect x="2.5" y="9" width="11" height="4" rx="1" />
    </>
  ),
  eye: (
    <>
      <path d="M2.5 8s2-4 5.5-4 5.5 4 5.5 4-2 4-5.5 4-5.5-4-5.5-4Z" />
      <circle cx="8" cy="8" r="1.75" />
    </>
  ),
  rows: <path d="M3 4h10M3 8h10M3 12h10" />,
  list: (
    <>
      <rect x="2.5" y="3" width="3" height="3" rx="0.75" />
      <rect x="2.5" y="10" width="3" height="3" rx="0.75" />
      <path d="M8 4.5h5.5M8 11.5h5.5" />
    </>
  ),
  panel: (
    <>
      <rect x="2.5" y="3" width="11" height="10" rx="1.5" />
      <path d="M10 3v10" />
    </>
  ),
  menu: <path d="M2.5 4.5h11M2.5 8h11M2.5 11.5h11" />,
  trash: <path d="M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.6 8.1a1 1 0 0 0 1 .9h3.8a1 1 0 0 0 1-.9l.6-8.1" />,
  pencil: <path d="M10.5 3 13 5.5l-7.25 7.25H3.25v-2.5ZM9 4.5 11.5 7" />,
  eraser: <path d="M6 13h7M3.5 9.5 9 4l3.5 3.5L7.5 12.5H5.5Z" />,
  eyeOff: (
    <>
      <path d="M2.5 8s2-4 5.5-4c1 0 1.9.3 2.7.8M13.5 8s-2 4-5.5 4c-1 0-1.9-.3-2.7-.8" />
      <path d="M3 13 13 3" />
    </>
  ),
  sidebar: (
    <>
      <rect x="2.5" y="3" width="11" height="10" rx="1.5" />
      <path d="M6.5 3v10" />
    </>
  ),
  keyboard: (
    <>
      <rect x="1.75" y="4" width="12.5" height="8" rx="1.5" />
      <path d="M4.5 6.5h.01M7 6.5h.01M9.5 6.5h.01M12 6.5h.01M5 9.5h6" />
    </>
  ),
  record: (
    <>
      <rect x="3" y="2.5" width="10" height="11" rx="1.5" />
      <path d="M5.5 5.5h5M5.5 8h5M5.5 10.5h2.5" />
    </>
  ),
  insertAbove: <path d="M3 12.5h10M8 10V3.5M5.5 6 8 3.5 10.5 6" />,
  insertBelow: <path d="M3 3.5h10M8 6v6.5M5.5 10 8 12.5l2.5-2.5" />,
  search: (
    <>
      <circle cx="7" cy="7" r="4.25" />
      <path d="M10.25 10.25 13.5 13.5" />
    </>
  ),
  typeText: <path d="M3.5 4.5h9M8 4.5v8" />,
  typeLongText: <path d="M3 4.5h10M3 8h10M3 11.5h6" />,
  typeNumber: <path d="M6 2.75 5 13.25M11 2.75l-1 10.5M3 6h10.25M2.75 10h10.25" />,
  typeSelect: (
    <>
      <circle cx="8" cy="8" r="5.25" />
      <path d="M5.75 7.25 8 9.5l2.25-2.25" />
    </>
  ),
  typeMultiSelect: (
    <>
      <rect x="2.25" y="3" width="8.5" height="4.25" rx="2.125" />
      <rect x="5.25" y="8.75" width="8.5" height="4.25" rx="2.125" />
    </>
  ),
  typeDate: (
    <>
      <rect x="2.5" y="3.5" width="11" height="10" rx="1.5" />
      <path d="M2.5 6.75h11M5.5 2.25v2.5M10.5 2.25v2.5" />
    </>
  ),
  typeDateTime: (
    <>
      <circle cx="8" cy="8" r="5.75" />
      <path d="M8 4.75V8l2.25 1.5" />
    </>
  ),
  typeCheckbox: (
    <>
      <rect x="2.5" y="2.5" width="11" height="11" rx="2" />
      <path d="M5.5 8.25 7.25 10l3.25-3.5" />
    </>
  ),
  typeLink: <path d="M6.75 9.25 9.25 6.75M7 4.75l1-1a2.5 2.5 0 0 1 3.5 3.5l-1 1M9 11.25l-1 1a2.5 2.5 0 0 1-3.5-3.5l1-1" />,
  typeUser: (
    <>
      <circle cx="8" cy="5.75" r="2.5" />
      <path d="M3.25 13.25c.6-2.3 2.5-3.5 4.75-3.5s4.15 1.2 4.75 3.5" />
    </>
  ),
  typeEmail: (
    <>
      <rect x="2.5" y="3.5" width="11" height="9" rx="1.5" />
      <path d="m3 4.75 5 3.75 5-3.75" />
    </>
  ),
  typePhone: (
    <>
      <rect x="4.75" y="2.25" width="6.5" height="11.5" rx="1.25" />
      <path d="M7.25 11.5h1.5" />
    </>
  ),
  typeAttachment: <path d="M12.75 7.5 8.1 12.15a3.1 3.1 0 0 1-4.4-4.4l4.9-4.9a2.05 2.05 0 0 1 2.9 2.9l-4.9 4.9a1 1 0 0 1-1.45-1.45l4.6-4.6" />,
  typeUrl: (
    <>
      <circle cx="8" cy="8" r="5.25" />
      <path d="M2.75 8h10.5M8 2.75c1.5 1.6 2.25 3.35 2.25 5.25S9.5 11.65 8 13.25C6.5 11.65 5.75 9.9 5.75 8S6.5 4.35 8 2.75Z" />
    </>
  ),
};

export type IconName = keyof typeof paths;

export const FIELD_ICONS: Record<FieldType, IconName> = {
  text: 'typeText',
  longText: 'typeLongText',
  number: 'typeNumber',
  currency: 'typeNumber',
  singleSelect: 'typeSelect',
  multiSelect: 'typeMultiSelect',
  date: 'typeDate',
  dateTime: 'typeDateTime',
  checkbox: 'typeCheckbox',
  link: 'typeLink',
  user: 'typeUser',
  email: 'typeEmail',
  phone: 'typePhone',
  url: 'typeUrl',
  attachment: 'typeAttachment',
};

export const VIEW_ICONS: Record<ViewType, IconName> = { grid: 'table', kanban: 'kanban', gallery: 'gallery', calendar: 'calendar', list: 'menu', form: 'form' };

export type IconSize = 'xs' | 'sm' | 'md' | 'lg';

export function Icon({ name, size = 'md', filled = false }: { name: IconName; size?: IconSize | number; filled?: boolean }) {
  const box = typeof size === 'number'
    ? { width: size, height: size }
    : { width: '1em', height: '1em', style: { fontSize: `var(--tb-icon-${size})` } };
  return (
    <svg
      {...box}
      viewBox="0 0 16 16"
      fill={filled ? 'currentColor' : 'none'}
      stroke="currentColor"
      strokeWidth="1.4"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {paths[name]}
    </svg>
  );
}

/** Whether `name` is one of these icons, such as a table's stored icon name. */
export function isIconName(name: string): name is IconName {
  return Object.hasOwn(paths, name);
}

/** The icons a table or app can wear, in picker order, with the words the picker's search matches. Arrows, chevrons and other controls are left out. */
export const PICKER_ICONS: readonly { name: IconName; words: string }[] = [
  { name: 'table', words: 'table grid sheet' },
  { name: 'app', words: 'app window' },
  { name: 'home', words: 'home house' },
  { name: 'star', words: 'star favorite' },
  { name: 'calendar', words: 'calendar date schedule' },
  { name: 'kanban', words: 'kanban board columns' },
  { name: 'gallery', words: 'gallery cards grid' },
  { name: 'list', words: 'list todo checklist' },
  { name: 'rows', words: 'rows lines' },
  { name: 'form', words: 'form survey' },
  { name: 'notes', words: 'notes page doc document' },
  { name: 'globe', words: 'globe world web' },
  { name: 'typeUser', words: 'user person people contact' },
  { name: 'typeEmail', words: 'email mail' },
  { name: 'typePhone', words: 'phone call' },
  { name: 'typeLink', words: 'link chain' },
  { name: 'typeUrl', words: 'url web link' },
  { name: 'lock', words: 'lock private secure' },
  { name: 'code', words: 'code developer' },
  { name: 'settings', words: 'settings gear' },
  { name: 'search', words: 'search find' },
  { name: 'eye', words: 'eye watch view' },
  { name: 'check', words: 'check done' },
  { name: 'warning', words: 'warning alert' },
  { name: 'filter', words: 'filter funnel' },
  { name: 'sort', words: 'sort order' },
  { name: 'group', words: 'group stack' },
  { name: 'panel', words: 'panel sidebar layout' },
  { name: 'menu', words: 'menu lines' },
  { name: 'typeText', words: 'text letter' },
  { name: 'typeLongText', words: 'notes paragraph long text' },
  { name: 'typeNumber', words: 'number hash count' },
  { name: 'typeDate', words: 'date day' },
  { name: 'typeDateTime', words: 'date time clock' },
  { name: 'typeCheckbox', words: 'checkbox tick task' },
  { name: 'typeSelect', words: 'select option choice' },
  { name: 'typeMultiSelect', words: 'tags labels multiple select options' },
];
