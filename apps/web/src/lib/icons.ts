/**
 * Icon Registry - Pre-imports all icons used in the app for instant rendering
 *
 * This eliminates the Cumulative Layout Shift (CLS) caused by Iconify's default
 * behavior of fetching icons from the API after page load.
 */

import { addCollection, addIcon } from '@iconify/svelte';
import { GLYPHS as ATLAS_GLYPHS } from '$lib/components/sidebar/AtlasIcon.svelte';
import { LEGACY_ICONS } from '$lib/legacyIcons';
import myna from '$lib/myna-icons.json';

type MynaCollection = typeof myna;

// Myna (mynaui:), the app's icon set. Only the icons the source names are in
// the bundle, and only those the first paint's code names are here;
// scripts/myna-icons.mjs writes both files.
addCollection(myna);

// Simple Icons used outside the Sources page. The Sources page's brand
// marks register in lib/sources/brands.ts, so they load with that page and
// stay out of the first paint (tools/perf/bundle-budget.mjs).
import siNotion from '@iconify-icons/simple-icons/notion';
import siUnsplash from '@iconify-icons/simple-icons/unsplash';

addIcon('simple-icons:notion', siNotion);
addIcon('simple-icons:unsplash', siUnsplash);

// Custom Icons — Virtues ∴ triangle logo (three dots)
// Sized to look good at 16px: centered in 24x24 viewBox with adequate dot radius
addIcon('virtues:logo', {
	body: '<circle cx="12" cy="5" r="3" fill="currentColor"/><circle cx="4.5" cy="18" r="3" fill="currentColor"/><circle cx="19.5" cy="18" r="3" fill="currentColor"/>',
	width: 24,
	height: 24,
});

// The small star that marks what your server did or suggests
// (VirtuesMark.svelte), for a surface that takes an icon by name.
addIcon('virtues:star', {
	body: '<path d="M7 1.5 8.4 5.6 12.5 7 8.4 8.4 7 12.5 5.6 8.4 1.5 7 5.6 5.6Z" fill="currentColor"/>',
	width: 14,
	height: 14,
});

// Atlas — the shell's names for its own things (AtlasIcon.svelte), for
// surfaces that take an icon by name: tabs, menus, ⌘K, a pin's stored icon.
// Each draws the Myna icon its row in the table names, registered with
// whichever file holds that icon.
function addAtlas(collection: MynaCollection): void {
	const icons = collection.icons as Record<string, MynaCollection['icons'][keyof MynaCollection['icons']]>;
	for (const [name, icon] of Object.entries(ATLAS_GLYPHS)) {
		const data = icons[icon.slice('mynaui:'.length)];
		if (data) addIcon(`atlas:${name}`, { ...data, width: 24, height: 24 });
	}
}
addAtlas(myna);

let later: Promise<void> | null = null;

/**
 * The Myna icons the first paint's code does not name, registered once. It
 * runs by itself just after the page has loaded; Icon.svelte also asks for
 * it when it is handed one of these names sooner.
 */
export function loadLaterMyna(): Promise<void> {
	later ??= import('$lib/myna-icons-later.json').then(({ default: rest }) => {
		addCollection(rest);
		addAtlas(rest as unknown as MynaCollection);
	});
	return later;
}

if (typeof window !== 'undefined') {
	const soon = () => setTimeout(() => void loadLaterMyna(), 0);
	if (document.readyState === 'complete') soon();
	else window.addEventListener('load', soon, { once: true });
}

// The dot: what a pin, page or chat wears when no icon has been chosen, in
// its color. Filled because a filled mark shows its color across its whole
// area, where a 1.25px line at 14px shows only a trace of it.
addIcon('shape:circle', {
	body: '<circle cx="8" cy="8" r="5.75" fill="currentColor"/>',
	width: 16,
	height: 16,
});

/**
 * The name to draw for an icon name from anywhere: the Myna name for a
 * Remix or Phosphor name stored or sent before the switch, else the name
 * itself.
 */
export function resolveIcon(icon: string): string {
	return LEGACY_ICONS[icon] ?? icon;
}

// Export flag to indicate icons are registered
export const iconsRegistered = true;
