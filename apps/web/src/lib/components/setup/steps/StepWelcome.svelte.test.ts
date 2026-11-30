/**
 * Welcome: the five answers are one list of radios, Begin goes on, the
 * opening plays only until Welcome is passed, an answer is handed to Setup,
 * the sheet takes no focus while the opening hides it, and the invented week
 * stays labelled as an example after a pick.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

const fakeSetup = vi.hoisted(() => ({
	passed: vi.fn((_id: string) => true),
	startWith: null as string | null,
	setStartWith: vi.fn(),
}));
vi.mock('../setup.svelte', async (orig) => ({ ...(await orig<Record<string, unknown>>()), setup: fakeSetup }));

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
		const rows = [...target.querySelectorAll<HTMLLabelElement>('.opts > label')];
		expect(rows.map((r) => r.querySelector('input')?.value)).toEqual(START_WITH.map((c) => c.id));
		expect(rows.map((r) => r.querySelector('.opt-title')?.textContent)).toEqual(START_WITH.map((c) => c.title));
		expect(rows.map((r) => r.querySelector('.opt-line')?.textContent)).toEqual(START_WITH.map((c) => c.line));
		expect(target.querySelector('.opts svg, .opts iconify-icon')).toBeNull();
	});

	it('shows one caption over the example week and no second line inside it', () => {
		render();
		expect(example()).toBeDefined();
		expect(target.textContent).not.toContain('An example week · Nick');
		expect(target.textContent).not.toContain('makes of a week like this');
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

		vi.advanceTimersByTime(3500);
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

	it('keeps the example label visible after a pick', () => {
		render();
		expect(example()).toBeDefined();
		const radio = target.querySelector<HTMLInputElement>('input[value="threads"]')!;
		radio.checked = true;
		radio.dispatchEvent(new Event('change', { bubbles: true }));
		flushSync();
		const label = example();
		expect(label).toBeDefined();
		expect(label!.hidden).toBe(false);
		expect(getComputedStyle(label!).visibility).not.toBe('hidden');
		expect(target.textContent).toContain('Threads, by week');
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
		expect(line()).toBe('About ten minutes. You start with your days.');
		pick('ownership');
		expect(line()).toBe('About ten minutes');
	});

	it('hides the example label on the ownership picture, which shows no week', () => {
		render();
		const radio = target.querySelector<HTMLInputElement>('input[value="ownership"]')!;
		radio.checked = true;
		radio.dispatchEvent(new Event('change', { bubbles: true }));
		flushSync();
		expect(example()!.classList.contains('away')).toBe(true);
	});
});
