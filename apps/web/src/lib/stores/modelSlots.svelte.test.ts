/**
 * The model store's view of the ChatGPT plan: which state each server answer
 * reads as, and when the catalog may show Virtues AI's retention facts.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest';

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

/** A fresh store: it is a module singleton. */
async function store() {
	vi.resetModules();
	return (await import('./modelSlots.svelte')).modelSlots;
}

beforeEach(() => {
	vi.clearAllMocks();
	client.getRecommendedModels.mockResolvedValue({ data: [], slots: {} });
	client.getAssistantProfile.mockResolvedValue({ standard_model_id: null });
	client.getByoKey.mockResolvedValue({ configured: false });
	plan.getChatGptPlan.mockResolvedValue(SIGNED_OUT);
});

describe('modelSlots and the ChatGPT plan', () => {
	it('shows the retention facts only once it knows no plan holds the roles', async () => {
		const slots = await store();
		await slots.load();
		expect(slots.plan).toBe('unknown');
		expect(slots.showsVirtuesPosture).toBe(false);

		await slots.loadPlan();
		expect(slots.plan).toBe('none');
		expect(slots.showsVirtuesPosture).toBe(true);
	});

	it('hides them while the plan answers, and names its models', async () => {
		plan.getChatGptPlan.mockResolvedValue({
			...SIGNED_OUT,
			connected: true,
			email: 'nick@example.com',
			models: ['plan-sol'],
			slot_models: { standard: { slug: 'plan-sol', name: 'Sol' } },
		});
		const slots = await store();
		await slots.load();
		await slots.loadPlan();
		expect(slots.plan).toBe('answering');
		expect(slots.planModels.standard?.name).toBe('Sol');
		expect(slots.showsVirtuesPosture).toBe(false);
	});

	it('hides them while an ended sign-in still holds the roles', async () => {
		plan.getChatGptPlan.mockResolvedValue({ ...SIGNED_OUT, sign_in_ended: true });
		const slots = await store();
		await slots.loadPlan();
		expect(slots.plan).toBe('ended');
		expect(slots.planModels).toEqual({});
		expect(slots.showsVirtuesPosture).toBe(false);
	});

	it('reads a server without the route as no plan, and any other failure as unknown', async () => {
		plan.getChatGptPlan.mockRejectedValue(Object.assign(new Error('Not Found'), { status: 404 }));
		let slots = await store();
		await slots.loadPlan();
		expect(slots.plan).toBe('none');
		expect(slots.showsVirtuesPosture).toBe(true);

		plan.getChatGptPlan.mockRejectedValue(Object.assign(new Error('Server error'), { status: 500 }));
		slots = await store();
		await slots.loadPlan();
		expect(slots.plan).toBe('unknown');
		expect(slots.showsVirtuesPosture).toBe(false);
	});

	it('hides them on a box with its own AI key whatever the plan', async () => {
		client.getByoKey.mockResolvedValue({ configured: true });
		const slots = await store();
		await slots.load();
		await slots.loadPlan();
		expect(slots.plan).toBe('none');
		expect(slots.showsVirtuesPosture).toBe(false);
	});

	it('keeps the newest read when two overlap', async () => {
		let answerFirst!: (v: unknown) => void;
		plan.getChatGptPlan
			.mockReturnValueOnce(new Promise((r) => (answerFirst = r)))
			.mockResolvedValueOnce({ ...SIGNED_OUT, connected: true });
		const slots = await store();
		const first = slots.loadPlan();
		await slots.loadPlan();
		answerFirst(SIGNED_OUT);
		await first;
		expect(slots.plan).toBe('answering');
	});
});
