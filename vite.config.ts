import fs from 'node:fs';
import path from 'node:path';
import { defineConfig, type Plugin } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

/** Dev-only route serving Ref/Test Image.png for visual UI testing (never included in dist/). */
function devRefImagePlugin(): Plugin {
  return {
    name: 'alphaforge-dev-ref-image',
    configureServer(server) {
      const serveRef = (route: string, filename: string, fallback?: string) => {
        server.middlewares.use(route, (_req, res, next) => {
          let refPath = path.resolve(process.cwd(), 'Ref', filename);
          if (!fs.existsSync(refPath) && fallback) {
            refPath = path.resolve(process.cwd(), 'Ref', fallback);
          }
          if (!fs.existsSync(refPath)) {
            next();
            return;
          }
          res.setHeader('Content-Type', 'image/png');
          res.setHeader('Cache-Control', 'no-store');
          fs.createReadStream(refPath).pipe(res);
        });
      };
      serveRef('/__dev_ref_test_image.png', 'Test Image.png');
      serveRef('/__dev_ref_test_cutout.png', 'test_image_cutout_preview Local.png', 'Test Image.png');
    },
  };
}

export default defineConfig({
  plugins: [svelte(), devRefImagePlugin()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: '127.0.0.1',
    watch: {
      ignored: ['**/src-tauri/**']
    }
  },
  build: {
    target: 'es2022',
    minify: 'esbuild',
    sourcemap: false
  }
});
