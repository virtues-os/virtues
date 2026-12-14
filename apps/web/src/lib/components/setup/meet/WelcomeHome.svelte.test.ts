/**
 * The Welcome home cover: once, over the page Setup opened, then gone.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

vi.mock('$lib/stores/motion.svelte', () => ({ reducedMotion: () => true }));

const { default: WelcomeHome } = await import('./WelcomeHome.svelte');
const { markWelcomeHome } = await import('./answerPage');

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const text = () => (target.textContent ?? '').replace(/\s+/g, ' ').trim();

function open() {
	mounted = mount(WelcomeHome, { target });
	flushSync();
}

beforeEach(() => {
	vi.useFakeTimers();
	sessionStorage.clear();
	target = document.createElement('div');
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
	vi.useRealTimers();
});

describe('WelcomeHome', () => {
	it('covers the page once with your name and the line, then leaves', async () => {
		markWelcomeHome({ who: 'Nick', line: 'Sol read your last week and wrote it down.' });
		open();
		expect(text()).toBe('Welcome home, Nick Sol read your last week and wrote it down.');
		await vi.advanceTimersByTimeAsync(2300);
		flushSync();
		expect(text()).toBe('');
	});

	it('shows nothing on a later load', () => {
		markWelcomeHome({ who: 'Nick', line: 'A line.' });
		open();
		unmount(mounted!);
		open();
		expect(text()).toBe('');
	});

	it('leaves at once on a click', () => {
		markWelcomeHome({ who: '', line: 'A line.' });
		open();
		expect(text()).toBe('Welcome home A line.');
		target.querySelector<HTMLElement>('.wh')!.click();
		vi.advanceTimersByTime(0);
		flushSync();
		expect(text()).toBe('');
	});

	it('shows when the app is already open and Setup asks for it', () => {
		open();
		expect(text()).toBe('');
		markWelcomeHome({ who: 'Nick', line: 'A line.' });
		flushSync();
		expect(text()).toBe('Welcome home, Nick A line.');
	});
});
