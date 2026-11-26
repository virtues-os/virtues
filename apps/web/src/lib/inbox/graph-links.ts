/**
 * What an Inbox thing is linked to, for the Graph view: the person or the
 * place it is about, and the other things in the Inbox it shares a link
 * with. Every link here is one the data already has. There is no semantic
 * search behind it.
 */
import type { TaskLink } from '$lib/api/client';
import type { InboxItem } from './items';

const taskIdOf = (subject: string) => subject.match(/^\/task\/([^/?#]+)/)?.[1] ?? null;

/**
 * Every link a task has: its home, then what else it is about. A task has
 * at most one home field set. The fields are read here rather than through
 * tasks/homes, which loads the stores and so cannot run in a unit test.
 */
function taskLinks(it: InboxItem): TaskLink[] {
	const t = it.task;
	if (!t) return [];
	const homes: TaskLink[] = [];
	if (t.thread_id) homes.push({ kind: 'thread', id: t.thread_id });
	if (t.person_id) homes.push({ kind: 'person', id: t.person_id });
	if (t.place_id) homes.push({ kind: 'place', id: t.place_id });
	if (t.org_id) homes.push({ kind: 'org', id: t.org_id });
	if (t.thing_id) homes.push({ kind: 'thing', id: t.thing_id });
	return [...homes, ...(t.also_about ?? [])];
}

/** Every link a note names directly (`/person/…`, `/place/…`, `/thread/…`). */
function noteLinks(it: InboxItem): TaskLink[] {
	const out: TaskLink[] = [];
	for (const s of it.note?.subjects ?? []) {
		const m = s.match(/^\/(thread|person|place|org|thing)\/([^/?#]+)/);
		if (m) out.push({ kind: m[1] as TaskLink['kind'], id: m[2] });
	}
	return out;
}

/**
 * The first person or place a thing is about. For a task that is its home,
 * then what else it is about. For a note it is one the note names, or the
 * one a task it names is about. This is the rule the List's People and
 * Places arrangements follow (items.ts).
 */
// TODO(2026-11-25): migrate to items.ts's linkOf and noteLink once that file exports them.
export function subjectOf(it: InboxItem, kind: 'person' | 'place', among: InboxItem[]): TaskLink | null {
	if (it.task) return taskLinks(it).find((l) => l.kind === kind) ?? null;
	for (const subject of it.note?.subjects ?? []) {
		const direct = subject.match(new RegExp(`^/${kind}/([^/?#]+)`));
		if (direct) return { kind, id: direct[1] };
		const task = taskIdOf(subject);
		const named = task ? among.find((other) => other.task?.id === task) : undefined;
		const link = named ? subjectOf(named, kind, among) : null;
		if (link) return link;
	}
	return null;
}

/** Why two things are linked. */
export type LinkReason = 'about' | 'shared' | 'thread';

export interface Linked {
	item: InboxItem;
	reason: LinkReason;
}

const linkKey = (l: TaskLink) => `${l.kind}:${l.id}`;

/**
 * The things linked to `it`, closest link first, up to `limit`:
 *
 *   about    a note about this task, or the task this note is about
 *   shared   a thing that names the same person, place, thing,
 *            organization or thread as this one
 *   thread   a thing in the same thread, soonest first
 *
 * `threadIdOf` gives the thread a thing is drawn in.
 */
export function linkedTo(it: InboxItem, items: InboxItem[], threadIdOf: (it: InboxItem) => string | null, limit = 5): Linked[] {
	const out: Linked[] = [];
	const seen = new Set([it.key]);
	const add = (other: InboxItem, reason: LinkReason) => {
		if (seen.has(other.key) || out.length >= limit) return;
		seen.add(other.key);
		out.push({ item: other, reason });
	};

	const tasksNamed = new Set((it.note?.subjects ?? []).map(taskIdOf).filter((id): id is string => !!id));
	for (const other of items) {
		if (other.task && tasksNamed.has(other.task.id)) add(other, 'about');
		if (it.task && (other.note?.subjects ?? []).some((s) => taskIdOf(s) === it.task!.id)) add(other, 'about');
	}

	// The thread it is drawn in is the last reason, so it is left out here.
	const thread = threadIdOf(it);
	const named = (x: InboxItem) => [...taskLinks(x), ...noteLinks(x)].filter((l) => !(l.kind === 'thread' && l.id === thread));
	const mine = new Set(named(it).map(linkKey));
	if (mine.size) {
		for (const other of items) {
			if (named(other).some((l) => mine.has(linkKey(l)))) add(other, 'shared');
		}
	}

	if (thread) {
		const order = new Map(items.map((x, i) => [x.key, i]));
		const same = items.filter((other) => threadIdOf(other) === thread);
		same.sort((a, b) => a.ring - b.ring || (order.get(a.key) ?? 0) - (order.get(b.key) ?? 0));
		for (const other of same) add(other, 'thread');
	}
	return out;
}
