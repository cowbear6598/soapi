import { svelte } from '@sveltejs/vite-plugin-svelte'
import { defineConfig } from 'vite'

// Tauri expects a fixed dev port and needs to see Rust errors in the terminal.
export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  // CodeMirror is big, but it loads from disk in a desktop app.
  build: { chunkSizeWarningLimit: 1500 },
  server: { port: 5173, strictPort: true, watch: { ignored: ['**/src-tauri/**'] } },
})
