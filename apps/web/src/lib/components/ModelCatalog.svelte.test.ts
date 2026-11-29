/**
 * The model catalog's retention marks follow where the language roles go:
 * shown through Virtues AI, hidden while the person's ChatGPT plan holds
 * those roles, with a line saying who answers them instead.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

const client = vi.hoisted(() => ({
	getRecommendedModels: vi.fn(),
	getAssistantProfile: vi.fn(),
	getByoKey: vi.fn(),
	updateAssistantProfile: vi.fn(),
}));
vi.mock('$lib/api/client', () => client);

const plan = vi.hoisted(() => ({ getChatGptPlan: vi.fn() }));
vi.mock('$lib/api/chatgptPlan', () => plan);

const SIGNED_OUT = { connected: false, sign_in_ended: false, email: null, plan: null, models: [], slot_models: {} };
const MODELS = {
	data: [
		{ model_id: 'example/talker', display_name: 'Talker', provider: 'example', zdr: 'all', no_training: 'all' },
		{ model_id: 'example/keeper', display_name: 'Keeper', provider: 'example', zdr: 'none', no_training: 'none' },
	],
	slots: { standard: 'example/talker' },
};

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const text = () => (target.textContent ?? '').replace(/\s+/g, ' ');

async function settle() {
	for (let i = 0; i < 10; i++) await Promise.resolve();
	await new Promise((r) => setTimeout(r, 0));
	flushSync();
}

const { default: ModelCatalog } = await import('./ModelCatalog.svelte');
// The grid's rows fly in. With motion on, unmounting one mid-flight cancels
// its animation, which happy-dom reports as an unhandled rejection.
const { motion } = await import('$lib/stores/motion.svelte');
motion.set('reduce');

/** Mount the catalog. The store is one per app, so the models load once;
 *  where the plan stands is read again on every mount, as in the app. */
async function open() {
	mounted = mount(ModelCatalog, { target, props: {} });
	await settle();
}

beforeEach(() => {
	vi.clearAllMocks();
	client.getRecommendedModels.mockResolvedValue(MODELS);
	client.getAssistantProfile.mockResolvedValue({ standard_model_id: null });
	client.getByoKey.mockResolvedValue({ configured: false });
	plan.getChatGptPlan.mockResolvedValue(SIGNED_OUT);
	target = document.createElement('div');
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
});

describe('ModelCatalog retention marks', () => {
	it('shows them when the roles go through Virtues AI', async () => {
		await open();
		expect(text()).toContain('Talker');
		expect(text()).toContain('Retention');
		expect(text()).toContain('Not zero');
	});

	it('hides them while the ChatGPT plan answers the roles, and says who does', async () => {
		plan.getChatGptPlan.mockResolvedValue({
			...SIGNED_OUT,
			connected: true,
			slot_models: { standard: { slug: 'plan-sol', name: 'Sol' } },
		});
		await open();
		expect(text()).toContain('Talker');
		expect(text()).not.toContain('Retention');
		expect(text()).not.toContain('Not zero');
		expect(text()).toContain('Your ChatGPT plan answers chat, deep research and background work');
		expect(text()).not.toContain('Your own AI key is on');
	});

	it('hides them while an ended sign-in holds the roles', async () => {
		plan.getChatGptPlan.mockResolvedValue({ ...SIGNED_OUT, sign_in_ended: true });
		await open();
		expect(text()).not.toContain('Retention');
		expect(text()).toContain('Your ChatGPT sign-in has ended');
	});

	it("hides them when the server couldn't say where the plan stands", async () => {
		plan.getChatGptPlan.mockRejectedValue(Object.assign(new Error('Server error'), { status: 500 }));
		await open();
		expect(text()).toContain('Talker');
		expect(text()).not.toContain('Retention');
	});
});
