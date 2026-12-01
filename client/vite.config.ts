import { defineConfig } from 'vite';

// En développement, Vite relaie l'API et le WebSocket vers le serveur Rust.
export default defineConfig({
  server: {
    proxy: {
      '/api': 'http://localhost:8080',
      '/ws': { target: 'ws://localhost:8080', ws: true },
    },
  },
  build: { target: 'es2022', chunkSizeWarningLimit: 1500 },
});
