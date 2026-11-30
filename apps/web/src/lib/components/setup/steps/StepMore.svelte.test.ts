/**
 * Connections, against an invented source catalog: each row connects the
 * way its source does, a failure is said in the step's words, and leaving
 * starts the server's setup pass and records how the step was left. A
 * server that refuses the pass (no AI yet) or the acknowledgement does not
 * hold anyone on the step.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

const api = vi.hoisted(() => ({
	listSourceCatalog: vi.fn(async (): Promise<unknown[]> => []),
	listCredentials: vi.fn(async (): Promise<unknown[]> => []),
	startSetupPass: vi.fn(async () => ({})),
}));
vi.mock('$lib/api/client', async (orig) => ({ ...(await orig<Record<string, unknown>>()), ...api }));

const gettingStarted = vi.hoisted(() => ({ skip: vi.fn(async () => {}) }));
vi.mock('$lib/stores/gettingStarted.svelte', async (orig) => ({
	...(await orig<Record<string, unknown>>()),
	gettingStarted,
}));

const fakeSetup = vi.hoisted(() => ({ pass: vi.fn() }));
vi.mock('../setup.svelte', async (orig) => ({ ...(await orig<Record<string, unknown>>()), setup: fakeSetup }));

// The forms a row opens are not under test here; each records what it was given.
const forms = vi.hoisted(() => ({
	apiKey: null as null | { open: boolean; source: { id: string } | null },
	importing: [] as string[],
}));
vi.mock('$lib/components/sources/ApiKeyConnectModal.svelte', () => ({
	default: (_anchor: unknown, props: { open: boolean; source: { id: string } | null }) => {
		forms.apiKey = props;
	},
}));
vi.mock('$lib/components/sources/ImportCard.svelte', () => ({
	default: (_anchor: unknown, props: { sourceId: string }) => {
		forms.importing.push(props.sourceId);
	},
}));
// `connectsLaterInSetup` stays the real rule.
const dispatch = vi.hoisted(() => ({ connectIntent: vi.fn(), reloadOnReturn: vi.fn() }));
vi.mock('$lib/components/sources/connectDispatch', async (orig) => ({
	...(await orig<Record<string, unknown>>()),
	...dispatch,
}));

const { default: StepMore } = await import('./StepMore.svelte');

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const text = () => (target.textContent ?? '').replace(/\s+/g, ' ');
const button = (name: string) =>
	[...target.querySelectorAll('button')].find(
		(b) => (b.getAttribute('aria-label') ?? b.textContent?.replace(/\s+/g, ' ').trim()) === name,
	) as
		| HTMLButtonElement
		| undefined;

function source(id: string, name: string, extra: Record<string, unknown> = {}) {
	return {
		id,
		name,
		icon: null,
		description: `${name} things.`,
		auth_kind: 'via_proxy',
		credential_count: 0,
		fields: [],
		provides: [],
		...extra,
	};
}

async function open(catalog: unknown[] = []) {
	api.listSourceCatalog.mockResolvedValue(catalog);
	const onnext = vi.fn();
	mounted = mount(StepMore, { target, props: { onnext } });
	await vi.waitFor(() => expect(text()).not.toContain('Reading what your server can connect to'));
	flushSync();
	return onnext;
}

beforeEach(() => {
	vi.clearAllMocks();
	forms.apiKey = null;
	forms.importing = [];
	api.listSourceCatalog.mockResolvedValue([]);
	api.listCredentials.mockResolvedValue([]);
	api.startSetupPass.mockResolvedValue({});
	gettingStarted.skip.mockResolvedValue(undefined);
	target = document.createElement('div');
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
});

describe('leaving Connections', () => {
	it('starts the setup pass and goes on by Skip, even when the server refuses it', async () => {
		api.startSetupPass.mockRejectedValue(new Error('400: AI is not connected'));
		const info = vi.spyOn(console, 'info').mockImplementation(() => {});
		const onnext = await open();

		button('Skip for now')!.click();
		await vi.waitFor(() => expect(onnext).toHaveBeenCalledTimes(1));

		expect(api.startSetupPass).toHaveBeenCalledTimes(1);
		expect(gettingStarted.skip).toHaveBeenCalledWith('connect_world', true);
		expect(fakeSetup.pass).toHaveBeenCalledWith('more', 'skipped');
		await vi.waitFor(() => expect(info).toHaveBeenCalled());
		info.mockRestore();
	});

	it('records Continue as continued once something is connected', async () => {
		const onnext = await open([source('google', 'Google', { credential_count: 1 })]);

		button('Continue')!.click();
		await vi.waitFor(() => expect(onnext).toHaveBeenCalledTimes(1));
		expect(fakeSetup.pass).toHaveBeenCalledWith('more', 'continued');
	});

	it('goes on when the server does not take the acknowledgement', async () => {
		gettingStarted.skip.mockRejectedValue(new Error('503'));
		const info = vi.spyOn(console, 'info').mockImplementation(() => {});
		const onnext = await open();

		button('Skip for now')!.click();
		await vi.waitFor(() => expect(onnext).toHaveBeenCalledTimes(1));
		expect(fakeSetup.pass).toHaveBeenCalledWith('more', 'skipped');
		expect(target.querySelector('[role="alert"]')).toBeNull();
		info.mockRestore();
	});
});

describe('connecting a row', () => {
	it('opens the key form for a source signed in with a key', async () => {
		const fathom = source('fathom', 'Fathom', { auth_kind: 'api_key' });
		dispatch.connectIntent.mockResolvedValue({ kind: 'api_key', source: fathom });
		await open([fathom]);
		expect(forms.apiKey?.open).toBe(false);

		button('Connect Fathom')!.click();
		await vi.waitFor(() => expect(forms.apiKey?.open).toBe(true));
		expect(forms.apiKey?.source?.id).toBe('fathom');
	});

	it('opens the import form under the row of a data download, and closes it', async () => {
		dispatch.connectIntent.mockResolvedValue({ kind: 'import', sourceId: 'amazon' });
		await open([source('amazon', 'Amazon', { auth_kind: 'api_key' })]);

		button('Connect Amazon')!.click();
		await vi.waitFor(() => expect(forms.importing).toEqual(['amazon']));
		flushSync();
		expect(button('Connect Amazon')).toBeUndefined();

		button('Close')!.click();
		flushSync();
		expect(button('Connect Amazon')).toBeTruthy();
	});

	it('reads the catalog again when a sign-in in the system browser comes back', async () => {
		dispatch.connectIntent.mockResolvedValue({ kind: 'oauth', external: true });
		await open([source('notion', 'Notion')]);

		button('Connect Notion')!.click();
		await vi.waitFor(() => expect(dispatch.reloadOnReturn).toHaveBeenCalledTimes(1));
		expect(dispatch.connectIntent).toHaveBeenCalledWith(expect.objectContaining({ id: 'notion' }), {
			next: '/onboarding/more',
		});
		api.listSourceCatalog.mockClear();
		(dispatch.reloadOnReturn.mock.calls[0][0] as () => void)();
		expect(api.listSourceCatalog).toHaveBeenCalledTimes(1);
	});

	it('leaves a source signed in at its site for later, with no Connect button', async () => {
		const login = { url: 'https://instagram.example.com/login', cookies: ['session'] };
		await open([source('instagram', 'Instagram', { auth_kind: 'api_key', fields: ['session'], login })]);

		expect(target.querySelector('.more-row')?.textContent).toContain('Set this one up later in Virtues');
		expect(button('Connect Instagram')).toBeUndefined();
		expect(dispatch.connectIntent).not.toHaveBeenCalled();
	});

	it("says a failed connect in the step's words and logs the server's", async () => {
		const error = vi.spyOn(console, 'error').mockImplementation(() => {});
		dispatch.connectIntent.mockResolvedValue({ kind: 'error', message: '502 Bad Gateway from the proxy' });
		await open([source('notion', 'Notion')]);

		button('Connect Notion')!.click();
		await vi.waitFor(() =>
			expect(target.querySelector('[role="alert"]')?.textContent).toBe(
				"Your server couldn't start connecting Notion. Check your connection and try again.",
			),
		);
		expect(text()).not.toContain('Bad Gateway');
		expect(error).toHaveBeenCalled();
		error.mockRestore();
	});
});

describe('a connected row', () => {
	function account(provider: string, name: string, extra: Record<string, unknown> = {}) {
		return { id: `cred_${name}`, provider, name, auth_type: 'oauth', status: 'active', is_active: true, ...extra };
	}

	it('names its accounts and starts a fresh sign-in for another', async () => {
		api.listCredentials.mockResolvedValue([
			account('google', 'nick@example.com'),
			account('google', 'david.okafor@example.com'),
			account('google', 'old@example.com', { is_active: false }),
		]);
		dispatch.connectIntent.mockResolvedValue({ kind: 'oauth', external: true });
		await open([source('google', 'Google', { credential_count: 2 })]);

		const row = target.querySelector('.more-row')?.textContent ?? '';
		const accounts = [...target.querySelectorAll('.more-row .more-account')].map((a) => a.textContent);
		expect(accounts).toEqual(['nick@example.com', 'david.okafor@example.com']);
		expect(row).not.toContain('old@example.com');
		expect(row).not.toContain('Google things.');
		expect(button('Connect Google')).toBeUndefined();

		button('Add another Google account')!.click();
		await vi.waitFor(() => expect(dispatch.connectIntent).toHaveBeenCalledTimes(1));
		expect(dispatch.connectIntent).toHaveBeenCalledWith(expect.objectContaining({ id: 'google' }), {
			next: '/onboarding/more',
		});
	});

	it('offers another key for a key source, and says what it is when its name only repeats the source', async () => {
		api.listCredentials.mockResolvedValue([account('fathom', 'Fathom')]);
		const fathom = source('fathom', 'Fathom', { auth_kind: 'api_key', credential_count: 1 });
		dispatch.connectIntent.mockResolvedValue({ kind: 'api_key', source: fathom });
		await open([fathom]);
		expect(target.querySelector('.more-row')?.textContent).toContain('Fathom things.');

		button('Add another Fathom account')!.click();
		await vi.waitFor(() => expect(forms.apiKey?.open).toBe(true));
	});

	it('offers no second account for a data download', async () => {
		await open([source('amazon', 'Amazon', { auth_kind: 'api_key', credential_count: 1 })]);
		expect(text()).toContain('Connected');
		expect(button('Add another Amazon account')).toBeUndefined();
	});

	it('offers no second account for a source signed in at its site', async () => {
		const login = { url: 'https://instagram.example.com/login', cookies: ['session'] };
		await open([source('instagram', 'Instagram', { auth_kind: 'api_key', credential_count: 1, login })]);
		expect(text()).toContain('Connected');
		expect(text()).not.toContain('Set this one up later');
		expect(button('Add another Instagram account')).toBeUndefined();
	});
});

describe('the marks', () => {
	it('leads every row with its source mark', async () => {
		await open([source('google', 'Google'), source('notion', 'Notion'), source('plaid', 'Bank', { icon: 'ri:bank-card-line' })]);
		expect(target.querySelectorAll('.more-row .more-tile')).toHaveLength(3);
	});
});

describe('the kinds of connection', () => {
	it('shows one kind at a time, and what connected sources give the server', async () => {
		await open([
			source('mac', 'Mac'),
			source('google', 'Google', { credential_count: 1, provides: ['Emails', 'Calendar events'] }),
			source('fathom', 'Fathom', { auth_kind: 'api_key' }),
			source('amazon', 'Amazon', { auth_kind: 'api_key' }),
		]);

		const radios = [...target.querySelectorAll<HTMLButtonElement>('[role="radio"]')];
		expect(radios.map((r) => r.textContent?.trim())).toEqual(['Accounts', 'Meetings', 'Data downloads']);
		const rows = () => [...target.querySelectorAll('.more-name')].map((n) => n.textContent);
		expect(rows()).toEqual(['Google']);
		expect(text()).toContain('Connected');
		expect(target.querySelector('[aria-label="What your server reads"]')?.textContent).toContain('Emails, Calendar events');

		radios[1].click();
		flushSync();
		expect(rows()).toEqual(['Fathom']);
		expect(button('Connect Fathom')).toBeTruthy();
		expect(button('Continue')).toBeTruthy();
	});

	it('leaves the second column out before anything is connected', async () => {
		await open([source('notion', 'Notion')]);
		expect(target.querySelector('[role="radiogroup"]')).toBeNull();
		expect(target.querySelector('[aria-label="What your server reads"]')).toBeNull();
	});
});
