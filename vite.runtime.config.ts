import { createRequire } from 'node:module';
import { defineConfig, type Plugin } from 'vite';

/**
 * Builds what app frames load from /app-runtime/ (apps spec §3): the runtime,
 * the @tabula/ui components, React as ES modules for the frame's import map, the tiptap editor, and the
 * app kit stylesheet. Run after the main build, which empties dist/.
 */

const require = createRequire(import.meta.url);
const REACT = { react: 'react', 'jsx-runtime': 'react/jsx-runtime', 'react-dom': 'react-dom', 'react-dom-client': 'react-dom/client' };
const PREFIX = '\0tabula-react:';

/**
 * React is CommonJS, so `export *` would lose its named exports. Each entry
 * names them, read from the installed package; they share one React.
 */
function reactEntries(): Plugin {
  return {
    name: 'tabula-react-entries',
    resolveId: (id) => (id.startsWith('tabula-react:') ? `\0${id}` : null),
    load(id) {
      if (!id.startsWith(PREFIX)) return null;
      const pkg = REACT[id.slice(PREFIX.length) as keyof typeof REACT];
      const names = Object.keys(require(pkg)).filter((n) => n !== 'default' && /^[A-Za-z_$][\w$]*$/.test(n));
      return `import M from '${pkg}';\nexport default M;\nexport const { ${names.join(', ')} } = M;\n`;
    },
  };
}

export default defineConfig({
  base: '/app-runtime/',
  publicDir: false,
  plugins: [reactEntries()],
  build: {
    outDir: 'dist/app-runtime',
    emptyOutDir: true,
    rollupOptions: {
      input: {
        runtime: 'src/app-runtime/runtime.ts',
        // @tabula/ui: the workspace's components, sharing the one React below.
        ui: 'src/app-runtime/ui.tsx',
        tabula: 'src/app-runtime/tabula.css',
        ...Object.fromEntries(Object.keys(REACT).map((name) => [name, `tabula-react:${name}`])),
        // The tiptap editor, in the same graph as React so both share one React module.
        'tiptap-core': '@tiptap/core',
        'tiptap-react': '@tiptap/react',
        'tiptap-starter-kit': '@tiptap/starter-kit',
        'tiptap-extension-list': '@tiptap/extension-list',
        'tiptap-markdown': '@tiptap/markdown',
      },
      preserveEntrySignatures: 'strict',
      output: {
        entryFileNames: '[name].js',
        chunkFileNames: 'chunks/[name]-[hash].js',
        assetFileNames: (asset) => (asset.names?.[0] === 'tabula.css' ? 'tabula.css' : 'assets/[name]-[hash][extname]'),
      },
    },
  },
});
