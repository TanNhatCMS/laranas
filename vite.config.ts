import inertia from '@inertiajs/vite';
import tailwindcss from '@tailwindcss/vite';
import { wgslVitePlugin } from '@vgpu/wgsl/loader-vite';
import react from '@vitejs/plugin-react';
import laravel from 'laravel-vite-plugin';
import { defineConfig, lazyPlugins } from 'vite-plus';

export default defineConfig({
    lint: {
        ignorePatterns: ['public/**', 'bootstrap/ssr/**', 'storage/**', 'target/**'],
        options: { denyWarnings: true, typeAware: true, typeCheck: true },
    },
    fmt: {
        printWidth: 120,
        tabWidth: 4,
        singleQuote: true,
        // `.claude/` holds local agent settings rewritten by tools, not project source.
        ignorePatterns: ['**/*.md', 'resources/views/**', '.claude/**'],
    },
    plugins: lazyPlugins(() => [
        laravel({
            input: 'resources/js/app.tsx',
            refresh: ['resources/views/**'],
            // The Rust server uses HTTP by default.
            detectTls: false,
        }),
        // The file name gives bootstrap/ssr/app.js, where the server and `bun run ssr` look for the bundle.
        inertia({ ssr: 'resources/js/ssr/app.tsx' }),
        react(),
        tailwindcss(),
        wgslVitePlugin(),
        {
            // `build:ssr` only: one bundle, so the SSR server loads one file at boot instead of antd's thousands of
            // ESM modules, and no CommonJS dependency (e.g. @emotion/hash) reaches Node's ESM loader with the wrong
            // default export. The dev server keeps Vite's own SSR externals.
            name: 'laranas:ssr-bundle',
            apply: 'build',
            config: () => ({ ssr: { noExternal: true } }),
        },
    ]),
    server: {
        host: 'localhost',
        // The app writes to storage/ and Cargo to target/: neither is a change to the frontend.
        watch: { ignored: ['**/storage/**', '**/target/**'] },
    },
});
