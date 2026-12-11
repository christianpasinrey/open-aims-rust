import { fileURLToPath } from 'node:url';
import inertia from '@inertiajs/vite';
import tailwindcss from '@tailwindcss/vite';
import vue from '@vitejs/plugin-vue';
import laravel from 'laravel-vite-plugin';
import { defineConfig, lazyPlugins } from 'vite-plus';

// Vitest sets VITEST before it loads this file. The Laravel plugin refuses to start a dev server
// when CI is set, and the unit tests need none of the app plugins, only the `@/` alias the
// Laravel plugin would otherwise provide.
const testing = Boolean(process.env.VITEST);

export default defineConfig({
    plugins: lazyPlugins(() =>
        testing
            ? []
            : [
                  laravel({
                      input: ['resources/css/app.css', 'resources/js/app.ts'],
                      refresh: ['resources/views/**'],
                      // The Rust server uses HTTP by default.
                      detectTls: false,
                  }),
                  inertia(),
                  tailwindcss(),
                  vue({
                      template: {
                          transformAssetUrls: {
                              base: null,
                              includeAbsolute: false,
                          },
                      },
                  }),
              ],
    ),
    resolve: testing
        ? {
              alias: {
                  '@': fileURLToPath(
                      new URL('./resources/js', import.meta.url),
                  ),
              },
          }
        : {},
    server: {
        host: 'localhost',
        // The app writes to storage/ and Cargo to target/: neither is a change to the frontend.
        watch: { ignored: ['**/storage/**', '**/target/**'] },
    },
    test: {
        // Only this checkout's tests: not the copies in .claude/worktrees, not target/.
        include: ['resources/js/**/*.test.ts'],
    },
});
