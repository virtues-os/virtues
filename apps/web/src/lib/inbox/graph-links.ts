/**
 * The person or the place an Inbox thing is about, for the Graph view.
 * Every link here is one the data already has.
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
	if (t.project_id) homes.push({ kind: 'project', id: t.project_id });
	if (t.person_id) homes.push({ kind: 'person', id: t.person_id });
	if (t.place_id) homes.push({ kind: 'place', id: t.place_id });
	if (t.org_id) homes.push({ kind: 'org', id: t.org_id });
	if (t.object_id) homes.push({ kind: 'object', id: t.object_id });
	return [...homes, ...(t.also_about ?? [])];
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
