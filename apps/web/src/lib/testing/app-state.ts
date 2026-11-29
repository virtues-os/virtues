// `$app/state` for the `components` test project, which runs without
// SvelteKit's plugin (vitest.config.ts). A test that reads the page mocks
// this module with its own `page`.
export const page = {
	params: {} as Record<string, string | undefined>,
	url: new URL('http://localhost/'),
	data: {} as Record<string, unknown>,
};
