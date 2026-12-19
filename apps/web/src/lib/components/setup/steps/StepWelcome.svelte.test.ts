/**
 * Welcome: the five answers are one list of radios, Begin goes on, the
 * opening plays only until Welcome is passed, an answer is handed to Setup,
 * the sheet takes no focus while the opening hides it, and the invented week
 * stays labelled as an example after a pick. On a computer with no server,
 * the step opens on the two ways to start. A phone never gets them.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

const fakeSetup = vi.hoisted(() => ({
	passed: vi.fn((_id: string) => true),
	startWith: null as string | null,
	setStartWith: vi.fn(),
}));
vi.mock('../setup.svelte', async (orig) => ({ ...(await orig<Record<string, unknown>>()), setup: fakeSetup }));
const prePair = vi.hoisted(() => ({ active: false }));
vi.mock('../prepair.svelte', () => ({ prePair }));
const platform = vi.hoisted(() => ({ isIOS: false, isMacOS: true, isPhoneBrowser: false }));
vi.mock('$lib/utils/platform', async (orig) => ({
	...(await orig<Record<string, unknown>>()),
	get isIOS() {
		return platform.isIOS;
	},
	get isMacOS() {
		return platform.isMacOS;
	},
	get isPhoneBrowser() {
		return platform.isPhoneBrowser;
	},
}));

const { default: StepWelcome } = await import('./StepWelcome.svelte');
const { START_WITH } = await import('$lib/settings/startWith');

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;

function render(onbegin = vi.fn()) {
	mounted = mount(StepWelcome, { target, props: { onbegin } });
	flushSync();
	return onbegin;
}

const CAPTION = 'An example week. Pick an answer to see what Virtues makes of it.';
const example = () => [...target.querySelectorAll('p')].find((p) => p.textContent?.trim() === CAPTION);

beforeEach(() => {
	target = document.createElement('div');
	document.body.appendChild(target);
	fakeSetup.passed.mockImplementation(() => true);
	fakeSetup.startWith = null;
	fakeSetup.setStartWith.mockClear();
	prePair.active = false;
	platform.isIOS = false;
	platform.isMacOS = true;
	platform.isPhoneBrowser = false;
	window.matchMedia = vi.fn((q: string) => ({ matches: false, media: q }) as MediaQueryList);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
	vi.useRealTimers();
});

describe('StepWelcome', () => {
	it('lists the five answers as radios with their titles and lines, without icons', () => {
		render();
		const rows = [...target.querySelectorAll<HTMLLabelElement>('.opts label')];
		expect(rows.map((r) => r.querySelector('input')?.value)).toEqual(START_WITH.map((c) => c.id));
		expect(rows.map((r) => r.querySelector('.choice-title')?.textContent)).toEqual(START_WITH.map((c) => c.title));
		expect(rows.map((r) => r.querySelector('.choice-line')?.textContent)).toEqual(START_WITH.map((c) => c.line));
		expect(target.querySelector('.opts svg, .opts iconify-icon')).toBeNull();
	});

	it('puts no caption over the example week', () => {
		render();
		expect(example()).toBeUndefined();
		expect(target.textContent).not.toContain('Pick an answer');
		expect(target.textContent).not.toContain('This sets what you see first');
	});

	it('calls onbegin when Begin Setup is pressed', () => {
		const onbegin = render();
		const begin = [...target.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Begin Setup');
		expect(begin).toBeDefined();
		begin!.click();
		expect(onbegin).toHaveBeenCalledOnce();
	});

	it('skips the opening once Welcome is passed, with everything usable at once', () => {
		render();
		expect(target.querySelector('.splash')).toBeNull();
		expect(target.querySelector('.opts')?.hasAttribute('inert')).toBe(false);
		expect(target.querySelector('.sheet-area')?.hasAttribute('inert')).toBe(false);
	});

	it('plays the opening before Welcome is passed, with the sheet and answers inert until it ends', () => {
		vi.useFakeTimers();
		fakeSetup.passed.mockImplementation(() => false);
		render();
		expect(target.querySelector('.splash')).not.toBeNull();
		expect(target.querySelector('.sheet-area')?.hasAttribute('inert')).toBe(true);
		expect(target.querySelector('.opts')?.hasAttribute('inert')).toBe(true);
		expect(target.querySelector('.go')?.hasAttribute('inert')).toBe(true);

		// Just past the opening's end (StepWelcome's `T`, 3.55s).
		vi.advanceTimersByTime(3600);
		flushSync();
		expect(target.querySelector('.sheet-area')?.hasAttribute('inert')).toBe(false);
		expect(target.querySelector('.opts')?.hasAttribute('inert')).toBe(false);
	});

	it('hands a picked answer to setup.setStartWith', () => {
		render();
		const radio = target.querySelector<HTMLInputElement>('input[value="numbers"]')!;
		radio.checked = true;
		radio.dispatchEvent(new Event('change', { bubbles: true }));
		flushSync();
		expect(fakeSetup.setStartWith).toHaveBeenCalledWith('numbers');
	});


	it('says beside Begin where Virtues opens, and nothing extra for ownership', () => {
		render();
		const pick = (v: string) => {
			const radio = target.querySelector<HTMLInputElement>(`input[value="${v}"]`)!;
			radio.checked = true;
			radio.dispatchEvent(new Event('change', { bubbles: true }));
			flushSync();
		};
		const line = () => target.querySelector('.go-time')?.textContent?.trim();
		pick('days');
		expect(line()).toBe('About 10 minutes. You start with your days.');
		pick('ownership');
		expect(line()).toBe('About 10 minutes');
	});

});

describe('the two ways to start', () => {
	const h1 = () => target.querySelector('h1')?.textContent;
	const button = (name: string) =>
		[...target.querySelectorAll('button')].find((b) => b.textContent?.replace(/\s+/g, ' ').includes(name));

	function open(active: boolean) {
		prePair.active = active;
		const onbegin = vi.fn();
		const onconnect = vi.fn();
		mounted = mount(StepWelcome, { target, props: { onbegin, onconnect } });
		flushSync();
		return { onbegin, onconnect };
	}

	it('opens on them on a computer with no server, and Connect goes to pairing', () => {
		const { onconnect } = open(true);
		expect(h1()).toBe('How do you want to start?');
		expect([...target.querySelectorAll('.start-title')].map((t) => t.textContent)).toEqual([
			'Connect to my serverRecommended',
			'Install Virtues',
		]);
		button('Connect to my server')!.click();
		expect(onconnect).toHaveBeenCalledOnce();
	});

	it('goes on to the question by Install, whose Back returns to them', () => {
		const { onbegin } = open(true);
		button('Install Virtues')!.click();
		flushSync();
		expect(h1()).toBe('What brings you here?');
		button('Back')!.click();
		flushSync();
		expect(h1()).toBe('How do you want to start?');
		expect(onbegin).not.toHaveBeenCalled();
	});

	it('leaves them out on a phone, which can never be the server', () => {
		platform.isIOS = true;
		platform.isMacOS = false;
		open(true);
		expect(h1()).toBe('What brings you here?');
		expect(button('Install Virtues')).toBeUndefined();
	});

	it('leaves them out once this device has a server', () => {
		open(false);
		expect(h1()).toBe('What brings you here?');
		expect(button('Back')).toBeUndefined();
	});
});
