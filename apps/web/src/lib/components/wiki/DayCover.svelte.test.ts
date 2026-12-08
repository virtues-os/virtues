/**
 * The day's cover is a CoverImage: two copies of one picture, a dimmed one
 * and a brighter one that shows through the dots. A veiled cover is blurred,
 * so the brighter copy must not be drawn over it.
 */

import { afterEach, describe, expect, it } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

const { default: DayCover } = await import('./DayCover.svelte');

let mounted: ReturnType<typeof mount> | null = null;

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	document.body.innerHTML = '';
});

function draw(props: Record<string, unknown>): HTMLElement {
	const target = document.createElement('div');
	document.body.appendChild(target);
	mounted = mount(DayCover, { target, props: { src: '/api/drive/files/f_1/download', ...props } });
	flushSync();
	return target;
}

describe('DayCover', () => {
	it('draws the picture twice and the two lines of its label', () => {
		const el = draw({ caption: { markdown: 'plum cake / a sunday bake', phrases: [] } });
		expect(el.querySelectorAll('.band img')).toHaveLength(2);
		expect([...el.querySelectorAll('.label .line')].map((l) => l.textContent)).toEqual(['plum cake', 'a sunday bake']);
		expect(el.querySelector('button.chip')).toBeNull();
	});

	it('leaves the brighter copy off a veiled cover', () => {
		const el = draw({ caption: { markdown: 'the museum / a first visit', phrases: ['the museum'] }, hidden: true });
		expect(el.querySelectorAll('.band img')).toHaveLength(1);
		expect(el.querySelector('.band .cover-image.blurred')).not.toBeNull();
	});

	it('is the band alone when small', () => {
		const el = draw({ small: true, caption: { markdown: 'plum cake / a sunday bake', phrases: [] } });
		expect(el.querySelector('.label')).toBeNull();
		expect(el.querySelector('.band img')?.getAttribute('loading')).toBe('lazy');
	});
});
