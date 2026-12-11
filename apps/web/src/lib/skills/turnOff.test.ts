import { describe, expect, it, vi } from 'vitest';

const asked: unknown[] = [];
vi.mock('$lib/stores/dialog.svelte', () => ({
	confirmAction: (q: unknown) => {
		asked.push(q);
		return Promise.resolve(false);
	},
}));

const { mayTurnOff, turnOffQuestion } = await import('./turnOff');

const skill = (over: Record<string, unknown>) =>
	({ name: 'Charts', kind: 'skill', description: 'Every chart a reply or a page can draw.', origin: 'system', schedule: null, triggers: [], ...over }) as Parameters<typeof mayTurnOff>[0];

describe('turning a skill off', () => {
	it('turns off one of yours without asking', async () => {
		asked.length = 0;
		expect(await mayTurnOff(skill({ origin: 'ai' }))).toBe(true);
		expect(await mayTurnOff(skill({ origin: 'user', kind: 'server_task' }))).toBe(true);
		expect(asked).toEqual([]);
	});

	it('asks before one that came with your server, and goes by the answer', async () => {
		asked.length = 0;
		expect(await mayTurnOff(skill({}), 'charts')).toBe(false);
		expect(asked).toHaveLength(1);
	});

	it('says what stops: the slash name for a chat skill, the schedule for one that starts itself, and what the task does for a server task', () => {
		expect(turnOffQuestion(skill({}), 'charts')).toMatchObject({
			title: 'Turn off Charts?',
			body: 'Your assistant stops using it, and /charts leaves the menu in a chat. What it already made stays. You can turn it back on at any time.',
			confirmLabel: 'Turn off',
			cancelLabel: 'Keep it on',
		});
		expect(turnOffQuestion(skill({})).body).toMatch(/^Your assistant stops using it\. What it already made stays\./);
		expect(turnOffQuestion(skill({ name: 'Week in review', schedule: '0 0 16 * * 5' })).body).toMatch(/^It stops running on its own, and your assistant stops using it\./);
		const task = skill({ name: 'Embedding index', kind: 'server_task', description: 'Keeps search working on meaning' });
		expect(turnOffQuestion(task).body).toBe(
			'Keeps search working on meaning. That stops while it is off, and the pages, search and answers that use it get nothing new. What it already made stays. You can turn it back on at any time.'
		);
		expect(turnOffQuestion({ ...task, description: null }).body).toMatch(/^It stops running while it is off/);
	});
});
