import { defineConfig, type ProxyOptions } from 'vite';
import react from '@vitejs/plugin-react';

// Where `npm run dev:web` sends API calls. Set TABLUE_API_URL when the API runs
// somewhere other than the default `cargo run` address.
const api: ProxyOptions = {
  target: process.env.TABLUE_API_URL || 'http://localhost:8787',
  changeOrigin: false,
  configure: (proxy) => {
    proxy.on('proxyRes', (proxyRes, _req, res) => {
      // Node holds headers until the first chunk, so an event stream wouldn't open until an event.
      if (proxyRes.headers['content-type']?.startsWith('text/event-stream')) setImmediate(() => res.flushHeaders());
      // When the API stops mid-response (cargo watch restarting it), the proxy keeps
      // the browser's side open, so the event stream would hang instead of reconnecting.
      proxyRes.on('close', () => {
        if (!proxyRes.complete) res.destroy();
      });
    });
  },
};

export default defineConfig({
  plugins: [react()],
  server: {
    port: 5173,
    proxy: { '/api': api, '/mcp': api, '/app-frame': api, '/app-runtime': api },
  },
});
