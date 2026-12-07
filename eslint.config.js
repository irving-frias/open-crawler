import eslint from '@eslint/js';
import tseslint from 'typescript-eslint';
import svelte from 'eslint-plugin-svelte';
import oxlint from 'eslint-plugin-oxlint';
import globals from 'globals';

// Oxlint (`.oxlintrc.json`) lints JavaScript/TypeScript and the `<script>`
// blocks of `.svelte` files. Oxlint does not lint Svelte templates, and it
// skips scope-based rules (e.g. `no-unused-vars`) inside `.svelte` because it
// cannot see template usage, so ESLint keeps running on `**/*.svelte` only.
export default [
  {
    ignores: [
      'build/**',
      'dist/**',
      'node_modules/**',
      '.svelte-kit/**',
      'src/lib/paraglide/**',
      'src/lib/components/ui/**',
      // Svelte 5 runes modules are plain TypeScript: Oxlint lints them, ESLint
      // would need a TS parser and sees no template.
      '**/*.svelte.ts',
      '**/*.svelte.js',
      'vite.trace.config.ts',
      'src-tauri/target/**',
      'src-tauri/gen/**',
      'src-tauri/data/**',
      'tools/**',
    ],
  },
  ...svelte.configs['flat/recommended'],
  ...svelte.configs['flat/prettier'],
  {
    // Same as `...tseslint.configs.recommended`, but scoped to Svelte files and
    // without its `languageOptions` so the Svelte parser is not replaced.
    files: ['**/*.svelte'],
    plugins: { '@typescript-eslint': tseslint.plugin },
    rules: tseslint.configs.recommended.reduce((rules, config) => {
      // Only the `@typescript-eslint/*` rules: that config bundle also carries
      // core-rule overrides meant for plain `.ts` files (e.g. `prefer-const`).
      for (const [id, level] of Object.entries(config.rules ?? {})) {
        if (id.startsWith('@typescript-eslint/')) rules[id] = level;
      }
      return rules;
    }, {}),
  },
  {
    files: ['**/*.svelte'],
    rules: eslint.configs.recommended.rules,
    languageOptions: {
      // Svelte files use `<script lang="ts">`; hand the script body to the
      // TypeScript parser (the svelte plugin's flat config already sets the
      // outer svelte-eslint-parser).
      parserOptions: { parser: tseslint.parser },
      globals: {
        ...globals.browser,
        ...globals.node,
      },
    },
  },
  // Disable every rule Oxlint already reports, to avoid duplicate diagnostics.
  ...oxlint.buildFromOxlintConfigFile('.oxlintrc.json'),
  {
    files: ['**/*.svelte'],
    rules: {
      // The results table renders search-highlighted crawled titles through
      // `applyHighlight`, which HTML-escapes its input before inserting <mark>.
      '@typescript-eslint/no-explicit-any': 'off',
      // Oxlint ignores scope-based rules in `.svelte` (no template AST), so
      // this one must stay enabled here — it is the only unused-check that
      // understands template references.
      'no-unused-vars': 'off',
      '@typescript-eslint/no-unused-vars': ['error', { argsIgnorePattern: '^_' }],
      // Desktop app: <a> links are external (crawled URLs) opened in a new tab;
      // there is no SvelteKit router navigation from them.
      'svelte/no-navigation-without-resolve': 'off',
      // Sets/Maps stored in $state are reassigned wholesale (not mutated), so
      // SvelteMap/SvelteSet are unnecessary.
      'svelte/prefer-svelte-reactivity': 'off',
    },
  },
];
