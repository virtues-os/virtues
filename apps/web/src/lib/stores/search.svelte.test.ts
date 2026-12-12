import { afterEach, describe, expect, it } from 'vitest';
import { search } from './search.svelte';

afterEach(() => search.hide());

describe('where search opens what you pick', () => {
	it('opens it in the main view when nothing says where', () => {
		search.show();
		expect(search.into).toBe('main');
	});

	it('opens it in the side pane when the side strip opened search', () => {
		search.show('', { into: 'side' });
		expect(search.into).toBe('side');
	});

	it('goes back to the main view the next time ⌘K opens it', () => {
		search.show('', { into: 'side' });
		search.hide();
		search.toggle();
		expect(search.into).toBe('main');
	});
});
