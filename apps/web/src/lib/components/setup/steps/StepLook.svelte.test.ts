/**
 * The Look step: the appearance and the background are set the way Settings
 * sets them, a style the server does not have yet downloads when picked
 * (never while arrowing past it), and the preview beside them greets you,
 * by name once one is saved, in the look picked. Gradients come first, and
 * the gradients are swatches that pick one.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';

const theme = vi.hoisted(() => ({
	DEFAULT_THEMES: { light: 'oxford', dark: 'asgard' },
	getThemeChoice: vi.fn(() => 'oxford'),
	setTheme: vi.fn(async () => {}),
	themeFor: vi.fn((c: string) => (c === 'asgard' ? 'asgard' : 'oxford')),
}));
vi.mock('$lib/utils/theme', () => theme);

const background = vi.hoisted(() => {
	const gradient = (id: string, title: string) => ({ id, title, pictures: [{ id, title, params: { gradient: id } }] });
	const gradients = {
		style: 'gradients',
		title: 'Gradients',
		collections: [gradient('ember', 'Ember'), gradient('tide', 'Tide'), gradient('sand', 'Sand')],
	};
	const b = {
		setting: '',
		styles: [{ style: 'watercolors', title: 'Watercolors', collections: [] }],
		// The app's own drawn style first, then the server's, as the store builds it.
		allStyles: [
			{ style: 'dots', title: 'Dots', collections: [] },
			gradients,
			{ style: 'wash', title: 'Plain', collections: [] },
			{ style: 'watercolors', title: 'Watercolors', collections: [] },
		],
		// The styles a picker names: every style but the washes, which are the tints under Plain.
		listed: [
			{ style: 'dots', title: 'Dots', collections: [] },
			gradients,
			{ style: 'watercolors', title: 'Watercolors', collections: [] },
		],
		shown: { kind: 'none' } as Record<string, unknown>,
		available: [
			{ style: 'photographs', title: 'Photographs', bytes: 29_000_000, preview: {} },
			{ style: 'paintings', title: 'Oil paintings', bytes: 41_000_000, preview: {} },
		],
		appearance: 'light',
		installing: {} as Record<string, unknown>,
		failed: {},
		start: vi.fn(),
		set: vi.fn(async (s: string) => {
			b.setting = s;
		}),
	};
	return b;
});
vi.mock('$lib/stores/background.svelte', () => ({ background }));

const controls = vi.hoisted(() => ({
	readStyles: vi.fn(async () => {}),
	startDownload: vi.fn(async (_style: string) => {}),
	downloadNote: vi.fn(() => '29 MB to download'),
	thumbnail: vi.fn(() => ''),
}));
vi.mock('$lib/backgrounds/controls', () => controls);

const fakeSetup = vi.hoisted(() => ({
	loaded: true,
	assistantName: 'Sol',
	profile: null as Record<string, string | null> | null,
	refresh: vi.fn(async () => {}),
	pass: vi.fn(),
}));
vi.mock('../setup.svelte', async (orig) => ({ ...(await orig()), setup: fakeSetup }));

const { default: StepLook } = await import('./StepLook.svelte');

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const text = () => (target.textContent ?? '').replace(/\s+/g, ' ');
const radios = (group: 'appearance' | 'background') =>
	[
		...target.querySelectorAll<HTMLButtonElement>(
			group === 'appearance' ? '[aria-label="Appearance"] [role="radio"]' : '[role="group"][aria-labelledby="look-background"] button',
		),
	];
const pressed = (b: HTMLButtonElement) => b.getAttribute('aria-pressed') === 'true';
function pick(segment: HTMLButtonElement) {
	segment.click();
	flushSync();
}
async function settle() {
	for (let i = 0; i < 5; i++) await tick();
	flushSync();
}
async function open(onnext = vi.fn()) {
	mounted = mount(StepLook, { target, props: { onnext } });
	await settle();
	return onnext;
}

beforeEach(() => {
	vi.clearAllMocks();
	fakeSetup.assistantName = 'Sol';
	fakeSetup.profile = { preferred_name: 'Nick', home_city: 'Lisbon', home_timezone: 'Europe/Lisbon' };
	background.setting = '';
	background.shown = { kind: 'none' };
	background.installing = {};
	background.styles = [{ style: 'watercolors', title: 'Watercolors', collections: [] }];
	target = document.createElement('div');
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
});

describe('How Virtues looks', () => {
	it('offers Light, Dark and Match this device, and saves the one picked', async () => {
		await open();

		const themes = radios('appearance');
		expect(themes.map((r) => r.textContent?.trim())).toEqual(['Light', 'Dark', 'Match this device']);
		expect(themes[0].getAttribute('aria-checked')).toBe('true');
		expect(themes.map((r) => r.tabIndex)).toEqual([0, -1, -1]);

		pick(themes[1]);
		expect(theme.setTheme).toHaveBeenCalledWith('asgard');
	});

	it('offers Gradients and Watercolors first, the other styles the server has or can download, then None, and downloads a new one when picked', async () => {
		await open();

		expect(background.start).toHaveBeenCalled();
		expect(controls.readStyles).toHaveBeenCalled();
		const choices = radios('background');
		expect(choices.map((r) => r.value)).toEqual(['gradients', 'watercolors', 'dots', 'photographs', 'paintings', 'plain']);
		expect(text()).toContain('29 MB to download');
		expect(text()).toContain('Your server downloads a style once, when you pick it.');

		pick(choices[0]);
		expect(background.set).toHaveBeenCalledWith('gradients');

		pick(choices[2]);
		expect(background.set).toHaveBeenCalledWith('dots');

		pick(choices[3]);
		expect(controls.startDownload).toHaveBeenCalledWith('photographs');

		pick(choices[5]);
		expect(background.set).toHaveBeenCalledWith('plain');
	});

	it('gives the background group a tab stop before anything is picked', async () => {
		await open();

		const choices = radios('background');
		expect(choices.some(pressed)).toBe(false);
		expect(choices.map((r) => r.tabIndex)).toEqual([0, -1, -1, -1, -1, -1]);
	});

	it('moves focus with the arrows and picks nothing, so arrowing past a style downloads nothing', async () => {
		await open();

		const group = target.querySelector<HTMLElement>('[aria-labelledby="look-background"]')!;
		const choices = radios('background');
		choices[0].focus();
		for (let i = 0; i < 5; i++) {
			group.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
			flushSync();
		}
		expect(document.activeElement).toBe(choices[5]);
		group.dispatchEvent(new KeyboardEvent('keydown', { key: 'Home', bubbles: true }));
		expect(document.activeElement).toBe(choices[0]);
		expect(controls.startDownload).not.toHaveBeenCalled();
		expect(background.set).not.toHaveBeenCalled();
		expect(choices.some(pressed)).toBe(false);
	});

	it('lets the latest pick win when an earlier download finishes first', async () => {
		// As backgrounds/controls `download` does: once installed, the style
		// becomes the setting if the setting hasn't changed since it started.
		const finish = new Map<string, () => Promise<void>>();
		controls.startDownload.mockImplementation(
			(style: string) =>
				new Promise<void>((resolve) => {
					const atStart = background.setting;
					finish.set(style, async () => {
						if (background.setting === atStart) await background.set(style);
						resolve();
					});
				}),
		);
		await open();

		pick(radios('background')[3]); // Photographs
		pick(radios('background')[4]); // Oil paintings, while Photographs downloads
		expect(pressed(radios('background')[4])).toBe(true);

		await finish.get('photographs')!();
		await settle();
		// Photographs landed first, but it is no longer wanted: the setting goes back.
		expect(background.set.mock.calls.map((c) => c[0])).toEqual(['photographs', '']);
		expect(radios('background')[4].getAttribute('aria-pressed')).toBe('true');
		expect(text()).toContain('Your server is downloading Oil paintings.');

		await finish.get('paintings')!();
		await settle();
		expect(background.setting).toBe('paintings');
	});

	it('applies a style picked, then None, then the style again while its first download runs', async () => {
		// As backgrounds/controls: a second start while a style downloads
		// returns at once, and the download applies the style only if the
		// setting hasn't changed since it started.
		let finish: () => Promise<void> = async () => {};
		controls.startDownload.mockImplementation(async (style: string) => {
			if (background.installing[style]) return;
			background.installing = { ...background.installing, [style]: { received_bytes: 0, total_bytes: 1 } };
			const atStart = background.setting;
			await new Promise<void>((resolve) => {
				finish = async () => {
					background.installing = {};
					background.styles = [...background.styles, { style, title: 'Photographs', collections: [] }];
					if (background.setting === atStart) await background.set(style);
					resolve();
				};
			});
		});
		await open();

		pick(radios('background')[3]); // Photographs
		pick(radios('background')[5]); // None
		pick(radios('background')[3]); // Photographs again
		expect(controls.startDownload).toHaveBeenCalledTimes(2);

		await finish();
		await settle();
		expect(background.setting).toBe('photographs');
		expect(pressed(radios('background')[3])).toBe(true);
		expect(text()).not.toContain('Your server is downloading');
	});

	it('is a group of toggle buttons whose tab stop follows focus', async () => {
		background.setting = 'watercolors';
		await open();

		const group = target.querySelector<HTMLElement>('[aria-labelledby="look-background"]')!;
		expect(group.getAttribute('role')).toBe('group');
		const choices = radios('background');
		expect(choices.map((r) => r.tabIndex)).toEqual([-1, 0, -1, -1, -1, -1]);
		choices[1].focus();
		group.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
		flushSync();
		expect(document.activeElement).toBe(choices[2]);
		expect(choices.map((r) => r.tabIndex)).toEqual([-1, -1, 0, -1, -1, -1]);
		expect(pressed(choices[1])).toBe(true);
		expect(controls.startDownload).not.toHaveBeenCalled();
	});
});

describe('The gradients', () => {
	const swatches = () => [...target.querySelectorAll<HTMLButtonElement>('[role="radiogroup"][aria-label="Gradient"] [role="radio"]')];
	const checked = () => swatches().find((b) => b.getAttribute('aria-checked') === 'true')?.getAttribute('aria-label');
	const swatchGroup = () => target.querySelector<HTMLElement>('[role="radiogroup"][aria-label="Gradient"]')!;

	it('are a swatch each, dimmed until Gradients is the background, and a swatch picks its gradient', async () => {
		background.setting = 'watercolors';
		await open();

		expect(swatches().map((b) => b.getAttribute('aria-label'))).toEqual(['Ember', 'Tide', 'Sand']);
		expect(swatchGroup().classList.contains('look-swatches-off')).toBe(true);
		expect(checked()).toBeUndefined();
		expect(swatches().map((b) => b.tabIndex)).toEqual([0, -1, -1]);

		pick(swatches()[1]);
		expect(background.set).toHaveBeenCalledWith('gradients/tide');
	});

	it('check the one picked', async () => {
		background.setting = 'gradients/tide';
		await open();

		expect(swatchGroup().classList.contains('look-swatches-off')).toBe(false);
		expect(checked()).toBe('Tide');
		expect(swatches().map((b) => b.tabIndex)).toEqual([-1, 0, -1]);
		expect(pressed(radios('background')[0])).toBe(true);
	});

	it("check today's gradient when the whole style is the background", async () => {
		background.setting = 'gradients';
		background.shown = { kind: 'drawn', key: 'gradients/sand/sand', renderer: 'gradient', params: { gradient: 'sand' } };
		await open();

		expect(checked()).toBe('Sand');
	});

	it('pick with the arrows, as a radio group, since a gradient downloads nothing', async () => {
		background.setting = 'gradients/ember';
		await open();

		swatchGroup().dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
		expect(background.set).toHaveBeenLastCalledWith('gradients/tide');
		swatchGroup().dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true }));
		expect(background.set).toHaveBeenLastCalledWith('gradients/sand');
		expect(controls.startDownload).not.toHaveBeenCalled();
	});
});

describe('The preview', () => {
	it('greets you by the name already saved, signed by the assistant', async () => {
		await open();

		const window = target.querySelector<HTMLElement>('[role="img"][data-theme]')!;
		expect(window.getAttribute('data-theme')).toBe('oxford');
		expect(window.getAttribute('aria-label')).toMatch(/Sol says: (Good (morning|afternoon|evening), Nick\.|Hello, Nick\.)$/);
		expect(window.textContent).toContain('Ask Sol');
		// It shows no invented events: only the greeting.
		expect(window.textContent).not.toMatch(/dinner|tonight/i);
	});

	it('paints the appearance picked', async () => {
		await open();

		pick(radios('appearance')[1]);
		expect(target.querySelector('[role="img"][data-theme]')?.getAttribute('data-theme')).toBe('asgard');
	});
});

describe('Continue', () => {
	it('is always on, and marks the step passed on this device before going on', async () => {
		const onnext = await open();

		const go = [...target.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Continue')!;
		expect(go.disabled).toBe(false);
		go.click();
		expect(fakeSetup.pass).toHaveBeenCalledWith('look', 'continued');
		expect(onnext).toHaveBeenCalledTimes(1);
	});
});
