import { describe, expect, it } from 'vitest';
import type { Waiting } from '$lib/api/client';
import { dontBringChoices } from './rules';

const waiting = (over: Partial<Waiting>): Waiting => ({
	key: 'message:c_run:m2',
	kind: 'message',
	who: 'Maya',
	person_id: 'person_maya',
	sender: '+15125550101',
	title: 'Does Sunday still work?',
	occurred_at: '2026-03-12T09:00:00Z',
	project_id: 'thr_run',
	why: 'Here because Maya asked you something and you have not replied.',
	brought: false,
	open_url: null,
	turns: [],
	preview: null,
	ended_at: null,
	all_day: false,
	location: null,
	...over,
});

describe("the Inbox's Don't bring choices", () => {
	it('offers the person, the project and the whole kind, narrowest first', () => {
		expect(dontBringChoices(waiting({}), 'Marathon in April')).toEqual([
			{ label: "Don't bring messages from Maya", rule: { kind: 'message', person_id: 'person_maya' } },
			{ label: "Don't bring messages for Marathon in April", rule: { kind: 'message', project_id: 'thr_run' } },
			{ label: "Don't bring messages waiting on a reply", rule: { kind: 'message' } },
		]);
	});

	it('names the sender when the person is unknown, and leaves out a project it cannot name', () => {
		const w = waiting({ kind: 'email', who: 'David Okafor', person_id: null, sender: 'david@example.com', project_id: null });
		expect(dontBringChoices(w, null).map((c) => c.rule)).toEqual([{ kind: 'email', sender: 'david@example.com' }, { kind: 'email' }]);
		expect(dontBringChoices(waiting({ kind: 'invite', person_id: null, sender: '', project_id: null }), null).map((c) => c.label)).toEqual([
			"Don't bring invites",
		]);
	});

	it('offers mail you asked to bring only its sender, since nothing broader keeps it out', () => {
		const w = waiting({ kind: 'email', who: 'Ana Ruiz', person_id: 'p_ana', sender: 'ana@example.com', brought: true });
		expect(dontBringChoices(w, 'Kitchen').map((c) => c.label)).toEqual(["Don't bring mail from Ana Ruiz"]);
	});
});
