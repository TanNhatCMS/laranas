import inertia from '@inertiajs/vite';
import tailwindcss from '@tailwindcss/vite';
import { wgslVitePlugin } from '@vgpu/wgsl/loader-vite';
import react from '@vitejs/plugin-react';
import laravel from 'laravel-vite-plugin';
import { defineConfig, lazyPlugins } from 'vite-plus';

export default defineConfig(({ isSsrBuild }) => ({
    lint: {
        ignorePatterns: ['public/**', 'bootstrap/ssr/**', 'storage/**', 'target/**', 'patches/**'],
        options: { denyWarnings: true, typeAware: true, typeCheck: true },
    },
    fmt: {
        printWidth: 120,
        tabWidth: 4,
        singleQuote: true,
        // `.claude/` holds local agent settings rewritten by tools, not project source.
        ignorePatterns: ['**/*.md', 'resources/views/**', '.claude/**', 'patches/**'],
    },
    plugins: lazyPlugins(() => [
        laravel({
            input: 'resources/js/app.tsx',
            refresh: ['resources/views/**'],
            detectTls: false,
        }),
        // The file name gives bootstrap/ssr/app.js, where the server and `bun run ssr` look for the bundle.
        inertia({ ssr: 'resources/js/ssr/app.tsx' }),
        react(),
        tailwindcss(),
        wgslVitePlugin(),
    ]),
    // One SSR bundle: antd's thousands of ESM modules and CommonJS deps (e.g. @emotion/hash) break Node's loader...
    ssr: isSsrBuild ? { noExternal: true } : undefined,
    server: {
        host: 'localhost',
        watch: { ignored: ['**/storage/**', '**/target/**'] },
    },
}));
