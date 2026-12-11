/**
 * Setup's "Couldn't reach your server" page: what it says, and where its two
 * ways go.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

const nav = vi.hoisted(() => ({ goto: vi.fn(async (_: string) => {}) }));
vi.mock('$app/navigation', () => nav);
const reload = vi.hoisted(() => ({ reloadApp: vi.fn(() => true) }));
vi.mock('$lib/reload', () => reload);

const { default: ServerUnreachable } = await import('./ServerUnreachable.svelte');

let target: HTMLElement;
let app: ReturnType<typeof mount> | null = null;

beforeEach(() => {
	target = document.createElement('div');
	document.body.appendChild(target);
	nav.goto.mockClear();
	reload.reloadApp.mockClear();
});
afterEach(() => {
	if (app) unmount(app);
	app = null;
	target.remove();
});

function open(canDiagnose: boolean) {
	app = mount(ServerUnreachable, { target, props: { canDiagnose } });
	flushSync();
}
const button = (label: string) => [...target.querySelectorAll('button')].find((b) => b.textContent?.trim() === label);

describe("Couldn't reach your server", () => {
	it('says what happened and how to fix it, in one sentence', () => {
		open(false);
		expect(target.querySelector('h1')?.textContent).toBe("Couldn't reach your server");
		expect(target.querySelector('.setup-lead')?.textContent).toBe(
			"Check that it's on and connected to the internet, then try again.",
		);
	});

	it('reloads the app on Try again', () => {
		open(false);
		button('Try again')!.click();
		expect(reload.reloadApp).toHaveBeenCalledOnce();
	});

	it("offers See what's wrong only where the reconnect screen runs", () => {
		open(false);
		expect(button("See what's wrong")).toBeUndefined();
		unmount(app!);

		open(true);
		const diagnose = button("See what's wrong")!;
		// Secondary first, the main way last.
		expect([...target.querySelectorAll('.setup-ways button')].at(-1)?.textContent?.trim()).toBe('Try again');
		diagnose.click();
		expect(nav.goto).toHaveBeenCalledWith('/reconnect');
	});
});
