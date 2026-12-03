import { beforeEach, describe, expect, it, vi } from 'vitest';
import { BUILTIN_STYLES } from './builtin';
import { find, formatAddress, parseSetting, pool, widen, type Address } from './resolve';

// The store is a rune module, which this Node project can't compile. This
// stand-in resolves a setting over the built-in styles the way the store does.
const background = vi.hoisted(() => ({
	setting: '',
	allStyles: [] as unknown[],
	appearance: 'light',
	resolved: '',
	pool: [] as unknown[],
	today: null as { address: string; picture: unknown } | null,
	ensureStyles: vi.fn(async () => {}),
	set: vi.fn(async (_setting: string) => {}),
	chooseForToday: vi.fn(async (_address: string) => {}),
}));
vi.mock('$lib/stores/background.svelte', () => ({ background, fileUrl: () => (rel: string) => rel }));
vi.mock('$lib/api/client', () => ({ request: vi.fn() }));

import { current, isRotating, step } from './controls';

/** Put a stored setting on, showing the first picture it covers. */
function choose(setting: string) {
	background.setting = setting;
	background.allStyles = BUILTIN_STYLES;
	background.resolved = widen(BUILTIN_STYLES, parseSetting(setting)) ?? '';
	const items: Address[] = pool(BUILTIN_STYLES, parseSetting(background.resolved));
	background.pool = items;
	const first = items[0];
	const picture = first && find(BUILTIN_STYLES, first);
	background.today = first && picture ? { address: formatAddress(first), picture } : null;
}

beforeEach(() => {
	background.set.mockClear();
	background.chooseForToday.mockClear();
});

describe('the home control over the drawn styles', () => {
	it('treats a whole style as changing each day, and steps within today', async () => {
		choose('ascii');
		expect(isRotating()).toBe(true);
		await step(1);
		expect(background.chooseForToday).toHaveBeenCalledWith('ascii/sea/sea');
		expect(background.set).not.toHaveBeenCalled();
	});

	it('treats one scene as one picture, and steps to the next scene', async () => {
		choose('ascii/mountains');
		expect(isRotating()).toBe(false);
		await step(1);
		expect(background.set).toHaveBeenCalledWith('ascii/sea/sea');
		expect(background.chooseForToday).not.toHaveBeenCalled();
	});

	it('steps back from the first scene to the last', async () => {
		choose('dots/mountains/mountains');
		await step(-1);
		expect(background.set).toHaveBeenCalledWith('dots/city/city');
	});

	it('steps from one tint to the next', async () => {
		choose('wash/dawn');
		expect(isRotating()).toBe(false);
		await step(1);
		expect(background.set).toHaveBeenCalledWith('wash/sage/sage');
	});

	it('steps from a setting that names a picture the style no longer has', async () => {
		choose('ascii/sea/sharks');
		expect(background.resolved).toBe('ascii/sea');
		await step(1);
		expect(background.set).toHaveBeenCalledWith('ascii/fields/fields');
	});

	it('names a lone picture by its style, since its collection has the same name', () => {
		choose('ascii/mountains');
		expect(current()).toEqual({ address: 'ascii/mountains/mountains', title: 'Mountains', collectionTitle: 'ASCII' });
		choose('wash/dusk');
		expect(current()?.collectionTitle).toBe('Plain');
	});
});
