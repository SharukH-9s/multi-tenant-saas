import { defineConfig, devices } from '@playwright/test'

const liveApi = process.env.E2E_LIVE_API === '1'
const baseURL =
  process.env.PLAYWRIGHT_BASE_URL ??
  (liveApi ? 'http://127.0.0.1:8081' : 'http://127.0.0.1:4173')

export default defineConfig({
  testDir: './e2e',
  fullyParallel: true,
  forbidOnly: Boolean(process.env.CI),
  retries: process.env.CI ? 1 : 0,
  reporter: 'list',
  use: {
    baseURL,
    trace: 'retain-on-failure',
  },
  projects: [
    {
      name: 'desktop-chromium',
      use: { ...devices['Desktop Chrome'] },
    },
  ],
  ...(liveApi
    ? {}
    : {
        webServer: {
          command: 'npm run preview -- --host 127.0.0.1',
          url: 'http://127.0.0.1:4173',
          reuseExistingServer: !process.env.CI,
        },
      }),
})
