import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { configDefaults, defineConfig } from 'vitest/config';

// Two projects, neither with SvelteKit's Vite plugins nor the app build.
//
// `unit`: in Node. The chat suites feed the box's recorded UI-message stream
// through the AI SDK's own transport and parser; the editor suites mount a
// real CodeMirror or Tiptap view under happy-dom (each of those files opts
// in with `// @vitest-environment happy-dom`). Rune stores (`*.svelte.ts`)
// cannot be compiled here; these tests `vi.mock` those modules.
//
// `components`: a component mounted under happy-dom, with the Svelte plugin
// and Svelte's browser build (`mount`), in files named `*.svelte.test.ts`,
// which may use runes themselves.
//
// `$lib` and `$contract` are resolved here by hand because the SvelteKit
// plugin that normally provides them (svelte.config.js `kit.alias`) is not
// loaded.
export default defineConfig({
	resolve: {
		alias: {
			$lib: fileURLToPath(new URL('./src/lib', import.meta.url)),
			$contract: fileURLToPath(
				new URL('../../crates/virtues-document/contract.json', import.meta.url),
			),
		},
	},
	test: {
		projects: [
			{
				extends: true,
				test: {
					name: 'unit',
					include: ['src/**/*.test.ts'],
					exclude: [...configDefaults.exclude, 'src/**/*.svelte.test.ts'],
					environment: 'node',
					// The editor converts a paste through the crate's converter, built
					// to WebAssembly: every editor test pastes through the real one.
					globalSetup: ['./scripts/vitest-setup.mjs'],
				},
			},
			{
				extends: true,
				plugins: [svelte({ configFile: false, emitCss: false })],
				resolve: {
					conditions: ['browser'],
					// A rune store that imports SvelteKit's navigation (the tab
					// shell does) gets a no-op stand-in, anything that asks
					// SvelteKit whether it is in the browser is told it is, and
					// a page that reads `page` gets an empty one to mock.
					alias: {
						'$app/navigation': fileURLToPath(
							new URL('./src/lib/testing/app-navigation.ts', import.meta.url),
						),
						'$app/environment': fileURLToPath(
							new URL('./src/lib/testing/app-environment.ts', import.meta.url),
						),
						'$app/state': fileURLToPath(new URL('./src/lib/testing/app-state.ts', import.meta.url)),
					},
				},
				test: {
					name: 'components',
					include: ['src/**/*.svelte.test.ts'],
					environment: 'happy-dom',
				},
			},
		],
	},
});
