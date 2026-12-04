/**
 * The day line section carries the map of the day whenever the day has
 * location, with or without events, and no map when it has none.
 */

import { afterEach, describe, expect, it } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import type { DayRoute } from '$lib/wiki/dayRoute';

const { default: DayHours } = await import('./DayHours.svelte');

let mounted: ReturnType<typeof mount> | null = null;

/** One stop at the Texas State Capitol, a public landmark. */
const route: DayRoute = { city: { track: [], stops: [{ lat: 30.2747, lng: -97.7404, label: 'Texas State Capitol' }] }, long: null, quiet: false };

function draw(route: DayRoute | null): HTMLElement {
	const target = document.createElement('div');
	document.body.appendChild(target);
	mounted = mount(DayHours, {
		target,
		props: { events: [], date: '2031-03-04', timezone: 'America/Chicago', kinds: [], route, onrecords: () => {} },
	});
	flushSync();
	return target;
}

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	document.body.innerHTML = '';
});

describe('DayHours', () => {
	it('draws the map under its heading on a day with location and no events', () => {
		const el = draw(route);
		expect(el.querySelector('h2')?.textContent).toBe('The day, hour by hour');
		expect(el.querySelector('[aria-label="Where you were this day"] figcaption')?.textContent).toBe('Where your phone was.');
	});

	it('draws nothing on a day with no location, events or records', () => {
		const el = draw(null);
		expect(el.querySelector('section')).toBeNull();
	});
});
