import { defineConfig } from 'vitest/config';

// Vitest runs only the new UI tests (`bun run test:ui`). The two legacy files import from
// `bun:test` and stay on `bun test` (`bun run test`).
const exclude = ['**/node_modules/**', 'resources/js/lib/api.test.ts', 'resources/js/types/models.test.ts'];

export default defineConfig({
    test: {
        projects: [
            {
                test: {
                    name: 'node',
                    environment: 'node',
                    include: ['resources/js/**/*.test.ts'],
                    exclude,
                },
            },
            {
                test: {
                    name: 'jsdom',
                    environment: 'jsdom',
                    include: ['resources/js/**/*.test.tsx'],
                    exclude,
                },
            },
        ],
    },
});
