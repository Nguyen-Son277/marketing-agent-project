import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import { fileURLToPath } from 'node:url'

/**
 * Vite configuration for the React web client.
 *
 * The dev server proxies `/api`, `/oauth`, `/mcp`, `/healthz`, and `/readyz` to the Rust API server so the
 * browser sees one origin. That matters because the session cookie is HttpOnly and
 * SameSite=Lax: across different origins the browser would refuse to send it on fetch.
 */
const backend = process.env.BACKEND_URL ?? 'http://127.0.0.1:3000'

export default defineConfig({
  plugins: [react()],
  resolve: {
    alias: {
      // Point to the browser-safe entry: `index.ts` re-exports `node:crypto`,
      // which does not exist in browsers and would break the production bundle.
      '@marketing-agent/shared': fileURLToPath(
        new URL('../../packages/shared/src/browser.ts', import.meta.url),
      ),
      '@': fileURLToPath(new URL('./src', import.meta.url)),
    },
  },
  server: {
    port: 5173,
    strictPort: false,
    proxy: {
      '/api': { target: backend, changeOrigin: false },
      '/oauth': { target: backend, changeOrigin: false },
      '/mcp': { target: backend, changeOrigin: false },
      '/healthz': { target: backend, changeOrigin: false },
      '/readyz': { target: backend, changeOrigin: false },
    },
  },
  build: {
    outDir: 'dist',
    // Keep production bundles lean and avoid publishing TypeScript sources unless opted in.
    sourcemap: process.env.VITE_SOURCEMAP === 'true',
    // A single chunk keeps the self-hosted deployment simple; the app is small.
    chunkSizeWarningLimit: 1_200,
  },
})
