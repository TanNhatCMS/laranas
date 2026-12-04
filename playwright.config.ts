import { defineConfig, devices } from '@playwright/test';

const baseURL = process.env.E2E_BASE_URL ?? 'http://localhost:8000';

// E2E needs a running app (Postgres + `cargo run`, and built or dev Vite assets).
// If nothing listens on baseURL, Playwright starts `cargo run`; set E2E_NO_SERVER=1 to disable.
export default defineConfig({
    testDir: 'e2e',
    fullyParallel: true,
    forbidOnly: !!process.env.CI,
    retries: process.env.CI ? 2 : 0,
    reporter: [['list'], ['html', { open: 'never' }]],
    use: {
        baseURL,
        trace: 'on-first-retry',
        screenshot: 'only-on-failure',
    },
    projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'] } }],
    webServer: process.env.E2E_NO_SERVER
        ? undefined
        : {
              command: 'cargo run',
              url: `${baseURL}/login`,
              reuseExistingServer: true,
              timeout: 300_000,
          },
});
