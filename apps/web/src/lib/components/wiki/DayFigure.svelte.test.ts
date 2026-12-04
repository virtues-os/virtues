/**
 * A page written before the day line had its map carries a `route` figure.
 * The day line draws the day's map now, so that figure draws nothing.
 */

import { afterEach, describe, expect, it } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

const { default: DayFigure } = await import('./DayFigure.svelte');

let mounted: ReturnType<typeof mount> | null = null;

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	document.body.innerHTML = '';
});

describe('DayFigure', () => {
	it('draws nothing for a route figure', () => {
		const target = document.createElement('div');
		document.body.appendChild(target);
		mounted = mount(DayFigure, { target, props: { fields: { kind: 'route' }, date: '2031-03-04', timezone: 'America/Chicago' } });
		flushSync();
		expect(target.querySelector('figure, .day-figure, .movement-map')).toBeNull();
		expect(target.textContent?.trim()).toBe('');
	});
});
