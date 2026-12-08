/**
 * Links in rendered Markdown that are not to the web or to a record. A bare
 * email address in prose is autolinked to `mailto:` by the parser; it has to
 * render as a working link, while every other non-web scheme stays blocked.
 * Every address here is invented.
 */

import { afterEach, describe, expect, it } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';

const { default: Markdown } = await import('./Markdown.svelte');

let open: ReturnType<typeof mount> | null = null;

afterEach(() => {
	if (open) unmount(open);
	open = null;
	document.body.replaceChildren();
});

async function render(content: string) {
	open = mount(Markdown, { target: document.body, props: { content } });
	for (let i = 0; i < 4; i++) {
		await tick();
		await new Promise((r) => setTimeout(r, 0));
	}
	flushSync();
	return document.body;
}

describe('email addresses in Markdown', () => {
	it('renders a bare address as a mailto link, not as blocked text', async () => {
		const body = await render('Nick is on record at nick@example.com since the spring.');
		expect(body.textContent).not.toContain('[blocked]');
		const a = body.querySelector<HTMLAnchorElement>('a[href^="mailto:"]');
		expect(a?.getAttribute('href')).toBe('mailto:nick@example.com');
		expect(a?.textContent).toBe('nick@example.com');
		// Quiet like a link to the web, and no empty new tab in a browser.
		expect(a?.classList.contains('ref-link--quiet')).toBe(true);
		expect(a?.hasAttribute('target')).toBe(false);
	});

	it('renders a written mailto link', async () => {
		const body = await render('Write to [David](mailto:david.okafor@example.com).');
		expect(body.textContent).not.toContain('[blocked]');
		expect(body.querySelector('a')?.getAttribute('href')).toBe('mailto:david.okafor@example.com');
	});

	it('still blocks other schemes', async () => {
		const body = await render('[one](javascript:alert(1)) and [two](tel:+15125550100) and [three](file:///etc/hosts)');
		expect(body.querySelectorAll('a')).toHaveLength(0);
		expect(body.querySelectorAll('[data-streamdown-link-blocked]')).toHaveLength(3);
	});
});
