import { describe, expect, it } from 'vitest';
import { dayNumber, filesOf, find, isDrawn, loopSources, parseSetting, pickForDay, pool, widen, viewSetting, srcset, widest, VIEW_STYLE, type StyleManifest, type Variant } from './resolve';
import { BUILTIN_STYLES, DEFAULT_STYLE } from './builtin';
import { narrowest, stepFrom } from './browse';

function variant(name: string): Variant {
	return {
		source: name,
		title: name,
		luminance: 0.5,
		focus: [0, 0, 1, 1],
		fade: 'top',
		width: 1792,
		height: 768,
		files: {
			avif: { '1792': `c/light/${name}-1792.avif`, '896': `c/light/${name}-896.avif` },
			webp: { '1792': `c/light/${name}-1792.webp`, '896': `c/light/${name}-896.webp` },
		},
	};
}

const styles: StyleManifest[] = [
	{
		version: 1,
		style: 'paintings',
		title: 'Paintings',
		renderer: 'image',
		collections: [
			{ id: 'forest', title: 'Forest', pictures: ['oak', 'birch', 'pine'].map((id) => ({ id, light: variant(id), dark: variant(`${id}-night`) })) },
			{ id: 'beach', title: 'Beach', pictures: ['dune', 'cove'].map((id) => ({ id, light: variant(id), dark: variant(`${id}-night`) })) },
		],
	},
];

describe('parseSetting', () => {
	it('reads each depth', () => {
		expect(parseSetting('')).toEqual({ kind: 'default' });
		expect(parseSetting(undefined)).toEqual({ kind: 'default' });
		expect(parseSetting('plain')).toEqual({ kind: 'plain' });
		expect(parseSetting('paintings')).toEqual({ kind: 'path', style: 'paintings', collection: undefined, picture: undefined });
		expect(parseSetting('paintings/forest/oak')).toEqual({ kind: 'path', style: 'paintings', collection: 'forest', picture: 'oak' });
	});

	it("reads a skill's view, in the setting's spelling and the earlier one", () => {
		expect(viewSetting('reading-garden')).toBe('view/reading-garden');
		expect(parseSetting('view/reading-garden')).toEqual({ kind: 'view', id: 'reading-garden' });
		expect(parseSetting('site:reading-garden')).toEqual({ kind: 'view', id: 'reading-garden' });
		for (const bad of ['site:', 'site:water_log', 'site:../x', 'site:Big', 'site:a/b']) {
			expect(parseSetting(bad)).toEqual({ kind: 'default' });
		}
		// `view` alone names nothing, and neither does a longer path under it.
		for (const bad of ['view', 'view/', 'view/water_log', 'view/Big', 'view/a/b', 'view/-a', 'view/a-', 'view/a--b']) {
			expect(parseSetting(bad)).toEqual({ kind: 'default' });
		}
		// Any name the server accepts is read: 64 characters, however many hyphens.
		const manyParts = Array.from({ length: 20 }, () => 'ab').join('-');
		expect(parseSetting(`view/${manyParts}`)).toEqual({ kind: 'view', id: manyParts });
		expect(parseSetting(`view/${'a'.repeat(64)}`)).toEqual({ kind: 'view', id: 'a'.repeat(64) });
		expect(parseSetting(`view/${'a'.repeat(65)}`)).toEqual({ kind: 'default' });
	});

	it('names no picture style view, which the setting for a skill\'s view starts with', () => {
		expect(BUILTIN_STYLES.map((s) => s.style)).not.toContain(VIEW_STYLE);
		expect(DEFAULT_STYLE).not.toBe(VIEW_STYLE);
	});

	it('treats a malformed setting as the default', () => {
		for (const bad of ['a/b/c/d', '../x', 'Paintings', 'a//b', 42, { style: 'x' }]) {
			expect(parseSetting(bad)).toEqual({ kind: 'default' });
		}
	});
});

describe('pool', () => {
	it('covers everything under the path', () => {
		expect(pool(styles, parseSetting('paintings'))).toHaveLength(5);
		expect(pool(styles, parseSetting('paintings/beach')).map((a) => a.picture)).toEqual(['dune', 'cove']);
		expect(pool(styles, parseSetting('paintings/forest/pine'))).toEqual([{ style: 'paintings', collection: 'forest', picture: 'pine' }]);
	});

	it('is empty for a style that is not installed, plain, or the default', () => {
		expect(pool(styles, parseSetting('shaders'))).toEqual([]);
		expect(pool(styles, parseSetting('paintings/forest/gone'))).toEqual([]);
		expect(pool(styles, parseSetting('plain'))).toEqual([]);
		expect(pool(styles, parseSetting(''))).toEqual([]);
	});

	it('finds the picture an address names', () => {
		const cove = find(styles, { style: 'paintings', collection: 'beach', picture: 'cove' });
		expect(cove && !isDrawn(cove) ? cove.dark.source : undefined).toBe('cove-night');
	});
});

describe('pickForDay', () => {
	const items = ['a', 'b', 'c', 'd', 'e', 'f', 'g'];

	it('shows each picture once per cycle', () => {
		for (const start of [0, 7, 20_412]) {
			const cycleStart = start - (start % items.length);
			const seen = Array.from({ length: items.length }, (_, i) => pickForDay(items, 'k', cycleStart + i));
			expect(new Set(seen).size).toBe(items.length);
		}
	});

	it('keeps the same picture all day and differs between settings', () => {
		expect(pickForDay(items, 'k', 100)).toBe(pickForDay(items, 'k', 100));
		const a = Array.from({ length: 14 }, (_, d) => pickForDay(items, 'one', d)).join('');
		const b = Array.from({ length: 14 }, (_, d) => pickForDay(items, 'two', d)).join('');
		expect(a).not.toBe(b);
	});

	it('handles empty and single pools', () => {
		expect(pickForDay([], 'k', 3)).toBeUndefined();
		expect(pickForDay(['only'], 'k', 3)).toBe('only');
	});
});

describe('dayNumber', () => {
	it('changes at local midnight', () => {
		expect(dayNumber(new Date(2026, 10, 20, 0, 1))).toBe(dayNumber(new Date(2026, 10, 20, 23, 59)));
		expect(dayNumber(new Date(2026, 10, 21, 0, 0))).toBe(dayNumber(new Date(2026, 10, 20, 12)) + 1);
	});
});

describe('srcset', () => {
	it('lists widths narrowest first', () => {
		expect(srcset(variant('oak'), 'avif', (r) => `/f/${r}`)).toBe('/f/c/light/oak-896.avif 896w, /f/c/light/oak-1792.avif 1792w');
	});
});

describe('loopSources', () => {
	const url = (rel: string) => `/api/backgrounds/files/paintings/${rel}`;

	it('lists a loop MP4 first, as video sources', () => {
		const moving = { ...variant('oak'), loop: { webm: 'c/light/oak.webm', mp4: 'c/light/oak.mp4' } };
		expect(loopSources(moving, url)).toEqual([
			{ src: '/api/backgrounds/files/paintings/c/light/oak.mp4', type: 'video/mp4' },
			{ src: '/api/backgrounds/files/paintings/c/light/oak.webm', type: 'video/webm' },
		]);
	});

	it('is empty for a still', () => {
		expect(loopSources(variant('oak'), url)).toEqual([]);
	});
});

describe('stepFrom', () => {
	const forest = pool(styles, parseSetting('paintings/forest'));

	it('steps forward and back, wrapping at the ends', () => {
		expect(stepFrom(forest, 'paintings/forest/oak', 1)?.picture).toBe('birch');
		expect(stepFrom(forest, 'paintings/forest/pine', 1)?.picture).toBe('oak');
		expect(stepFrom(forest, 'paintings/forest/oak', -1)?.picture).toBe('pine');
	});

	it('starts at an end from a picture outside the pool', () => {
		expect(stepFrom(forest, 'paintings/beach/dune', 1)?.picture).toBe('oak');
		expect(stepFrom(forest, 'paintings/beach/dune', -1)?.picture).toBe('pine');
		expect(stepFrom([], 'paintings/forest/oak', 1)).toBeUndefined();
	});
});

describe('narrowest', () => {
	it('picks the smallest WebP', () => {
		expect(narrowest(variant('oak'), (rel) => `/f/${rel}`)).toBe('/f/c/light/oak-896.avif');
	});
});

describe('pickForDay across cycles', () => {
	it('never shows one picture two days running, and shows each once per cycle', () => {
		for (const n of [2, 3, 5, 12]) {
			const items = Array.from({ length: n }, (_, i) => i);
			for (const key of ['a', 'paintings', 'paintings/forest']) {
				let previous: number | undefined;
				for (let day = 20_000; day < 20_000 + n * 40; day++) {
					const pick = pickForDay(items, key, day);
					expect(pick).not.toBe(previous);
					previous = pick;
				}
				const start = Math.ceil(20_000 / n) * n;
				const cycle = new Set(Array.from({ length: n }, (_, i) => pickForDay(items, key, start + i)));
				expect(cycle.size).toBe(n);
			}
		}
	});
});

describe('the built-in dots style', () => {
	it('resolves like an installed style, alongside one', async () => {
		const { DOTS } = await import('./builtin');
		const all: StyleManifest[] = [DOTS, ...styles];
		expect(pool(all, parseSetting('dots')).length).toBe(DOTS.collections.reduce((n, c) => n + c.pictures.length, 0));
		const sea = find(all, { style: 'dots', collection: 'sea', picture: 'sea' });
		expect(sea && isDrawn(sea) ? (sea.params as { scene: string }).scene : undefined).toBe('sea');
		expect(pool(all, parseSetting('paintings/forest')).length).toBe(3);
	});
});

describe('the built-in ASCII style', () => {
	it('resolves each scene by its address', async () => {
		const { ASCII, BUILTIN_STYLES } = await import('./builtin');
		expect(BUILTIN_STYLES.map((s) => s.style)).toEqual(['dots', 'ascii', 'gradients', 'animated-gradients', 'wash', 'watercolors']);
		const all: StyleManifest[] = [...BUILTIN_STYLES, ...styles];
		expect(pool(all, parseSetting('ascii')).length).toBe(5);
		const city = find(all, { style: 'ascii', collection: 'city', picture: 'city' });
		expect(city && isDrawn(city) ? (city.params as { scene: string }).scene : undefined).toBe('city');
		expect(ASCII.collections.map((c) => c.id)).toEqual(['mountains', 'sea', 'fields', 'dunes', 'city']);
	});

	it('shares its five scene ids with Dots, so a setting keeps its meaning in either style', async () => {
		const { ASCII, DOTS } = await import('./builtin');
		const dots = DOTS.collections.map((c) => c.id);
		expect(ASCII.collections.every((c) => dots.includes(c.id))).toBe(true);
		expect(dots.length).toBe(12);
	});
});

describe('the built-in gradients style', () => {
	it('has a drawing for every gradient it lists, with a color for every shape in Light and Dark', async () => {
		const { GRADIENT } = await import('./builtin');
		const { GRADIENTS } = await import('./gradients');
		expect(GRADIENT.collections.map((c) => c.id).sort()).toEqual(Object.keys(GRADIENTS).sort());
		for (const g of Object.values(GRADIENTS)) {
			for (const palette of [g.light, g.dark]) {
				for (const shape of g.shapes) expect(palette.colors[shape[5]]).toMatch(/^#[0-9A-F]{6}$/);
			}
		}
	});
});

describe('the built-in animated gradients style', () => {
	it('has a drawing for every gradient it lists, with five colors in Light and in Dark', async () => {
		const { ANIMATED_GRADIENT } = await import('./builtin');
		const { ANIMATED_GRADIENTS } = await import('./animatedGradients');
		expect(ANIMATED_GRADIENT.collections.map((c) => c.id).sort()).toEqual(Object.keys(ANIMATED_GRADIENTS).sort());
		for (const g of Object.values(ANIMATED_GRADIENTS)) {
			for (const colors of [g.light, g.dark]) {
				expect(colors).toHaveLength(5);
				for (const c of colors) expect(c).toMatch(/^#[0-9A-F]{6}$/);
			}
		}
	});
});

describe('a setting saved before a style was redrawn', () => {
	it('keeps its collection when only the picture is gone', async () => {
		const { BUILTIN_STYLES } = await import('./builtin');
		expect(widen(BUILTIN_STYLES, parseSetting('ascii/sea/sharks'))).toBe('ascii/sea');
	});

	it('keeps its style when the collection is gone', async () => {
		const { BUILTIN_STYLES } = await import('./builtin');
		expect(widen(BUILTIN_STYLES, parseSetting('ascii/night/moon'))).toBe('ascii');
		expect(widen(BUILTIN_STYLES, parseSetting('dots/swell'))).toBe('dots');
	});

	it('is left as it is while it still names pictures', async () => {
		const { BUILTIN_STYLES } = await import('./builtin');
		expect(widen(BUILTIN_STYLES, parseSetting('dots/dunes'))).toBe('dots/dunes');
		expect(widen(BUILTIN_STYLES, parseSetting('wash/dawn/dawn'))).toBe('wash/dawn/dawn');
	});

	it('has nothing to fall back to when the style is gone', async () => {
		const { BUILTIN_STYLES } = await import('./builtin');
		expect(widen(BUILTIN_STYLES, parseSetting('aquarium/reef'))).toBeNull();
	});
});

describe('the Watercolors starter', () => {
	it('serves the files it ships from the app and every other file from elsewhere', async () => {
		const { STARTER_STYLES, isStarter, starterFileUrl } = await import('./builtin');
		expect(isStarter('watercolors')).toBe(true);
		expect(isStarter('oil-paintings')).toBe(false);
		const starter = STARTER_STYLES[0];
		const shipped = filesOf(starter.collections[0].pictures[0].light)[0].rel;
		const url = starterFileUrl('watercolors', (rel) => `/api/backgrounds/files/watercolors/${rel}`);
		expect(url(shipped)).toBe(`/backgrounds/watercolors/${shipped}`);
		expect(url('forest/light/not-in-the-starter-1792.avif')).toBe('/api/backgrounds/files/watercolors/forest/light/not-in-the-starter-1792.avif');
	});

	it('has one picture per collection, each with a light and a dark file set', async () => {
		const { STARTER_STYLES } = await import('./builtin');
		for (const c of STARTER_STYLES[0].collections) {
			expect(c.pictures).toHaveLength(1);
			expect(filesOf(c.pictures[0].light).length).toBeGreaterThan(0);
			expect(filesOf(c.pictures[0].dark).length).toBeGreaterThan(0);
		}
	});
});

describe('the default and the offered styles', () => {
	it('defaults to Watercolors, which the app ships, and offers no style that fills the window', async () => {
		const { DEFAULT_STYLE, isOffered, isStarter } = await import('./builtin');
		expect(DEFAULT_STYLE).toBe('watercolors');
		expect(isStarter(DEFAULT_STYLE)).toBe(true);
		expect(isOffered('watercolors')).toBe(true);
		expect(isOffered('ascii')).toBe(true);
		expect(isOffered('oil-paintings')).toBe(false);
		expect(isOffered('photographs')).toBe(false);
	});
});

describe('AVIF-only styles', () => {
	const avifOnly: Variant = { ...variant('elm'), files: { avif: { '1792': 'c/light/elm-1792.avif', '896': 'c/light/elm-896.avif' } } };

	it('serve AVIF and an empty WebP srcset', () => {
		expect(srcset(avifOnly, 'webp', (r) => r)).toBe('');
		expect(srcset(avifOnly, 'avif', (r) => r)).toBe('c/light/elm-896.avif 896w, c/light/elm-1792.avif 1792w');
		expect(widest(avifOnly, (r) => r)).toBe('c/light/elm-1792.avif');
		expect(narrowest(avifOnly, (r) => r)).toBe('c/light/elm-896.avif');
	});

	it('fall back to WebP for a style built before AVIF only', () => {
		const webpOnly: Variant = { ...variant('ash'), files: { webp: { '896': 'c/light/ash-896.webp' } } };
		expect(widest(webpOnly, (r) => r)).toBe('c/light/ash-896.webp');
	});
});
