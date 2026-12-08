import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';
// Frontend tests live in tests/js and import app code through the `@` alias (resources/js).
const alias = { '@': fileURLToPath(new URL('./resources/js', import.meta.url)) };
const exclude = ['**/node_modules/**'];
export default defineConfig({
    test: {
        projects: [
            {
                resolve: { alias },
                test: {
                    name: 'node',
                    environment: 'node',
                    include: ['tests/js/**/*.test.ts'],
                    exclude,
                },
            },
            {
                resolve: { alias },
                test: {
                    name: 'jsdom',
                    environment: 'jsdom',
                    include: ['tests/js/**/*.test.tsx'],
                    exclude,
                },
            },
        ],
    },
});
