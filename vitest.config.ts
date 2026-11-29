import { defineConfig } from 'vitest/config';

export default defineConfig({
  test: {
    projects: ['packages/units', 'packages/engine', 'apps/web'],
    coverage: {
      provider: 'v8',
      include: ['packages/*/src/**/*.ts', 'apps/web/src/**/*.{ts,tsx}'],
      exclude: ['**/*.test.{ts,tsx}', '**/index.ts', 'apps/web/src/main.tsx'],
    },
  },
});
