/**
 * What the Inbox shows: one list of the things whose next move is yours,
 * built from what the app already has. That is your open tasks, what your
 * server noticed (notes) and what your server needs from you (attention).
 * Your server's own tasks never come here. Each thing gets a ring, which says how soon it
 * matters, and a kind, which picks its mark. Every view of the Inbox reads
 * the one list.
 */
import type { AttentionItem, Note, Suggestion, Task, TaskLink, ProjectSuggestion, Waiting } from '$lib/api/client';
import { dueGroup, fromIsoDay, isoDay, taskDay, taskWhen } from '$lib/tasks/due';
import { recurrenceOf } from '$lib/tasks/recur';
import { remindLabel, reminderState, sameDay } from '$lib/tasks/reminders';
import { leftOn, SET_ASIDES, timesBack } from './reason-ends';
import type { Question } from './questions';

/** How soon a thing matters, nearest first. */
export const RINGS = ['Now', 'Today', 'This week', 'Later'] as const;
export type Ring = 0 | 1 | 2 | 3;

/**
 * What kind of thing it is:
 *   needs     it waits on you: your server needs something, or asks you
 *             a question
 *   insight   your server noticed something
 *   task      a task of yours
 */
export type ItemKind = 'needs' | 'insight' | 'task';

export interface InboxItem {
	key: string;
	kind: ItemKind;
	ring: Ring;
	title: string;
	/**
	 * A Myna icon that says what the thing is about, worn in place of its
	 * kind's mark: a pin for a question about a place, a warning for what
	 * your server needs. Unset, the kind's mark shows.
	 */
	glyph?: string;
	/** When it is for, or where it came from, in a few words. */
	meta: string;
	/** The active project it sits in, or null. */
	projectId: string | null;
	task?: Task;
	/**
	 * Set on a task you asked to be reminded of later, which is out of the
	 * Inbox until then. It is listed only when reminded things are shown.
	 */
	reminded?: { until: Date; label: string };
	/**
	 * Set on a task that waits to be sorted: one with no place yet
	 * (`needsTriage`). The List holds it under Triage.
	 */
	triage?: boolean;
	/** When a reminder brought the task back, which puts it first under Today. */
	cameBackAt?: Date;
	/** When you set it for later, before it came back. */
	cameBackFrom?: Date;
	/**
	 * Set on a task that asked from Now with no answer and went to Later on
	 * its own (`leftOn`): the day it left.
	 */
	setAside?: string;
	/**
	 * Set on the copy of such a task that Now lists under "Since
	 * yesterday", on the day it left.
	 */
	gone?: boolean;
	/** Set on a task in Now that has come back `SET_ASIDES` times, and asks what to do with it. */
	asking?: boolean;
	note?: Note;
	attention?: AttentionItem;
	question?: Question;
	suggestion?: ProjectSuggestion;
	/** A change your server suggests (`Suggestion`). */
	change?: Suggestion;
	/** A message, an email or an invite that waits on you (`Waiting`). */
	waiting?: Waiting;
	/** A task you finished, listed under Done. */
	done?: boolean;
}

/** Where a message, an email and an invite are answered, as the words on the way there. */
export const WAITING_OPEN: Record<Waiting['kind'], string> = { message: 'Open in Messages', email: 'Open in Mail', invite: 'Open in Calendar' };

/** The mark a message, an email and an invite wear. */
const WAITING_GLYPH: Record<Waiting['kind'], string> = {
	message: 'mynaui:message',
	email: 'mynaui:envelope',
	invite: 'mynaui:calendar',
};

/**
 * Something that waits on you, as a row: who it is from and what they
 * asked. Its home is the project the person is linked to, when it is active.
 */
export function waitingItem(w: Waiting, active: ReadonlySet<string>): InboxItem {
	return {
		key: `waiting:${w.key}`,
		kind: 'needs',
		ring: 1,
		title: w.title,
		glyph: WAITING_GLYPH[w.kind],
		meta: w.who,
		projectId: w.project_id && active.has(w.project_id) ? w.project_id : null,
		waiting: w,
	};
}

/** A task that repeats every day is for today on any day it is open, with nothing counted as missed. */
export function startsFresh(t: Task): boolean {
	const recurs = recurrenceOf(t);
	return !!recurs && recurs.every === 1 && recurs.unit === 'day';
}

/**
 * Whether a task in Now is left from a day gone by: its day has passed, a
 * reminder did not bring it back today, and it is not waiting to be sorted.
 */
function fromEarlier(it: InboxItem, now: Date): boolean {
	if (!it.task || it.triage || startsFresh(it.task)) return false;
	const day = taskDay(it.task);
	if (day === isoDay(now) || (it.cameBackAt && sameDay(it.cameBackAt, now))) return false;
	return !!it.cameBackAt || (!!day && day < isoDay(now));
}

/**
 * Now: only what waits on you now, in one list with no headings. Each thing
 * leaves once you act on it, and lives on in its home.
 *
 *   1. Your tasks for today: one a reminder brought back today, one planned
 *      or due today, and one you typed with no place yet (Triage).
 *   2. People waiting on you: messages, mail and invites.
 *   3. What your server raised: what it noticed, what it asks, what it
 *      suggests.
 *   4. Your tasks from a day gone by, the most recent day first.
 *   5. What your server needs to keep running.
 *   6. The tasks that left Now on their own overnight (`setAside`), listed
 *      for the one day as copies marked `gone`. They are in Later.
 *
 * Today's tasks keep the order `buildItems` gives, and the rest are newest
 * first. A thing set for later, or for a day still to come, is in Later.
 */
export function inboxItems(
	src: {
		items: InboxItem[];
		questions: InboxItem[];
		suggestions: InboxItem[];
		waiting: InboxItem[];
	},
	now: Date = new Date(),
): InboxItem[] {
	const tasks = src.items.filter((it) => it.task && !it.reminded && !it.setAside && (it.ring <= 1 || it.triage));
	const left = src.items.filter((it) => it.setAside === isoDay(now)).map((it) => ({ ...it, gone: true }));
	const earlier = tasks.filter((it) => fromEarlier(it, now)).reverse();
	const today = tasks.filter((it) => !fromEarlier(it, now));
	const noticed = src.items.filter((it) => it.note);
	const upkeep = src.items.filter((it) => it.attention);
	return [...today, ...src.waiting, ...noticed, ...src.questions, ...src.suggestions, ...earlier, ...upkeep, ...left];
}

/** The first row of Now left from a day gone by, which "From earlier" sits above. */
export function earlierStart(rows: InboxItem[], now: Date = new Date()): string | null {
	return rows.find((it) => !it.gone && fromEarlier(it, now))?.key ?? null;
}

/** The first row of Now that left it overnight, which "Since yesterday" sits above. */
export function goneStart(rows: InboxItem[]): string | null {
	return rows.find((it) => it.gone)?.key ?? null;
}

/**
 * Later: the tasks that are not for now. That is one you set for later,
 * until it comes back, one whose day has not come, and one that asked from
 * Now with no answer (`setAside`). The soonest is first. A task with no day
 * and one that left Now on its own have no time to come, and are last.
 * `items` must hold the tasks set for later (`buildItems` with
 * `showReminded`).
 */
export function laterItems(items: InboxItem[]): InboxItem[] {
	const at = (it: InboxItem): number => {
		if (it.reminded) return it.reminded.until.getTime();
		if (it.setAside) return Infinity;
		if (it.task?.planned_at) return new Date(it.task.planned_at).getTime();
		const day = it.task ? taskDay(it.task) : null;
		return day ? fromIsoDay(day).getTime() : Infinity;
	};
	return items
		.filter((it) => it.task && (it.reminded || it.setAside || (it.ring >= 2 && !it.triage)))
		.map((it, i) => ({ it, i, at: at(it) }))
		.sort((a, b) => (a.at === b.at ? a.i - b.i : a.at < b.at ? -1 : 1))
		.map((x) => x.it);
}

/**
 * The icon a thing your server needs wears: a page for something a skill
 * wrote, a magnifier while search is rebuilt, and a warning for anything
 * that went wrong.
 */
function attentionGlyph(a: AttentionItem): string {
	if (a.kind === 'skill_new') return 'mynaui:file-text';
	if (a.kind === 'search') return 'mynaui:search';
	return 'mynaui:danger-triangle';
}

/**
 * What the Inbox's List shows, chosen from the tabs at its top:
 *   now     what waits on you now (`inboxItems`), the List's default
 *   later   the tasks that are not for now (`laterItems`)
 *   done    the tasks you finished, newest first
 * It is in the route (`/inbox?filter=later`), so a link can open any of
 * them.
 */
export const FILTERS = ['now', 'later', 'done'] as const;
export type InboxFilter = (typeof FILTERS)[number];
export const FILTER_LABEL: Record<InboxFilter, string> = { now: 'Now', later: 'Later', done: 'Done' };

/** How many days back Done lists before "See all". */
export const DONE_DAYS = 7;

/**
 * The kind pills over Now. Virtues holds what your server
 * raises: what it noticed, what it asks, what it suggests, and what only
 * you can fix.
 */
export const PILLS = ['all', 'tasks', 'messages', 'email', 'invites', 'virtues'] as const;
export type InboxPill = (typeof PILLS)[number];
export const PILL_LABEL: Record<InboxPill, string> = {
	all: 'All',
	tasks: 'Tasks',
	messages: 'Messages',
	email: 'Email',
	invites: 'Invites',
	virtues: 'Virtues',
};

/** The pill a row is under, besides All. */
export function pillOf(it: InboxItem): Exclude<InboxPill, 'all'> {
	if (it.task) return 'tasks';
	if (it.waiting) return it.waiting.kind === 'message' ? 'messages' : it.waiting.kind === 'email' ? 'email' : 'invites';
	return 'virtues';
}

/** A finished task as a row under Done. It says the day you finished it. */
export function doneItem(t: Task, active: ReadonlySet<string>): InboxItem {
	const at = t.closed_at ? new Date(t.closed_at) : null;
	const year = at && at.getFullYear() !== new Date().getFullYear() ? ('numeric' as const) : undefined;
	return {
		key: `task:${t.id}`,
		kind: 'task',
		ring: 3,
		title: t.title,
		meta: at ? at.toLocaleDateString('en-US', { month: 'short', day: 'numeric', year }) : '',
		projectId: t.project_id && active.has(t.project_id) ? t.project_id : null,
		task: t,
		done: true,
	};
}

/**
 * A question from your server as a thing in the list. It waits on you, so
 * it wears that mark. Only the List draws it.
 */
export function questionItem(q: Question): InboxItem {
	const glyph = q.place.ask === 'home' ? 'mynaui:map-pin-house' : 'mynaui:map-pin';
	return { key: `ask:${q.key}`, kind: 'needs', ring: 0, title: q.text, glyph, meta: q.about, projectId: null, question: q };
}

/**
 * A project your server suggests as a thing in the list. It wears the
 * project's icon and says what it is where a task says when it is for.
 * Only the List draws it.
 */
export function suggestionItem(s: ProjectSuggestion): InboxItem {
	return { key: `suggest:${s.id}`, kind: 'insight', ring: 2, title: s.name, glyph: 'mynaui:layers-three', meta: 'Suggested project', projectId: null, suggestion: s };
}

/** The mark a suggested change wears, by what accepting it does. */
const CHANGE_GLYPH: Record<Suggestion['kind'], string> = {
	task: 'virtues:star',
	who: 'mynaui:question-circle',
	description: 'mynaui:x-circle',
};

/**
 * A change your server suggests, as a thing in the list. A suggested task
 * shows only the task's title: its star already says it is a suggestion,
 * and the detail keeps the sentence that says where it came from. Other kinds
 * show their sentence. Where a task says when it is for, it names its project;
 * a suggestion about no project says nothing there. Only the List draws it.
 */
export function changeItem(s: Suggestion): InboxItem {
	const title = (s.kind === 'task' && s.payload.title?.trim()) || s.sentence;
	return { key: `change:${s.id}`, kind: 'insight', ring: 2, title, glyph: CHANGE_GLYPH[s.kind], meta: s.project_name ?? '', projectId: s.project_id, change: s };
}

/** How many rows a section of the List shows before "Show all". */
export const SECTION_SHOWN = 8;

/** How the list groups your own things. */
export const ARRANGEMENTS = ['time', 'threads', 'people', 'places'] as const;
export type Arrangement = (typeof ARRANGEMENTS)[number];
export const ARRANGE_LABEL: Record<Arrangement, string> = { time: 'Time', threads: 'Projects', people: 'People', places: 'Places' };

/**
 * The first section in every arrangement: what nobody has decided about
 * yet. It holds your server's questions, the projects it suggests, and
 * tasks with no place. Each leaves once you decide.
 */
export const TRIAGE_SECTION = 'Triage';

/**
 * A task with no place yet: no home, no day (due or planned) and no reminder, and you have
 * not said it is fine as it is (`is_triaged`). A server older than that
 * field does not send it, and its tasks count as sorted.
 */
export function needsTriage(t: Task): boolean {
	if (t.is_triaged !== false) return false;
	const home = t.project_id || t.object_id || t.person_id || t.place_id || t.org_id;
	return !home && !taskDay(t) && (t.reminders ?? []).length === 0;
}
/**
 * The last section in every arrangement: what your server needs to keep
 * running. It shows one row until you ask for the rest.
 */
export const UPKEEP_SECTION = 'Your server';
/** How many rows the upkeep section shows before "Show all". */
export const UPKEEP_SHOWN = 1;
/**
 * Where a thing with no project, no person or no place goes, after the
 * named sections of its arrangement. It holds tasks and what your server
 * noticed alike.
 */
export const NO_PROJECT = 'No project';
export const NO_PERSON = 'No person';
export const NO_PLACE = 'No place';

/**
 * A section of the List under its heading: the rows it shows, and how many
 * it holds in all. `project` is set when the heading is a project, and
 * `subject` when it is a person or a place. Each opens from its heading.
 * `cap` is how many rows it shows before "Show all", when that is not
 * `SECTION_SHOWN`. `fold` gives the line under a capped section its own
 * words: what opens the rest (`more`), and what is true of the rows it
 * hides (`note`), which is said first when `noteFirst` is set.
 */
export type ListSection = {
	key: string;
	name: string;
	rows: InboxItem[];
	total: number;
	project?: string;
	subject?: TaskLink;
	cap?: number;
	fold?: { more: string; note: string; noteFirst?: boolean };
	/** A small label drawn above the row with this key: "From earlier". */
	breaks?: Record<string, string>;
};

/** Something a row offers when you point at it, in a word or two: "Open", "Add", "Not now". */
export type RowAct = { label: string; run: () => void };

/**
 * Each section's first rows (`cap`, or `SECTION_SHOWN`), or all of them for
 * a section whose key is in `open`, so a long day does not push the next
 * heading off the page. A section with no rows is left out.
 */
export function capSections(full: Omit<ListSection, 'total'>[], open: ReadonlySet<string>): ListSection[] {
	return full
		.filter((s) => s.rows.length > 0)
		.map((s) => ({ ...s, total: s.rows.length, rows: open.has(s.key) ? s.rows : s.rows.slice(0, s.cap ?? SECTION_SHOWN) }));
}

/** The first person or place a task is tied to: its home, then what else it is about. */
function linkOf(t: Task, kind: 'person' | 'place'): TaskLink | null {
	const home = kind === 'person' ? t.person_id : t.place_id;
	return home ? { kind, id: home } : ((t.also_about ?? []).find((l) => l.kind === kind) ?? null);
}

/**
 * The person or place something your server noticed is about: one it names
 * (`/person/…`, `/place/…`), or the one a task it names is tied to. A
 * project has no person or place of its own, so a note about a project alone
 * has none.
 */
function noteLink(n: Note, kind: 'person' | 'place', among: InboxItem[]): TaskLink | null {
	for (const subject of n.subjects) {
		const direct = subject.match(new RegExp(`^/${kind}/([^/?#]+)`));
		if (direct) return { kind, id: direct[1] };
		const task = subject.match(/^\/task\/([^/?#]+)/);
		const named = task && among.find((it) => it.task?.id === task[1])?.task;
		const link = named ? linkOf(named, kind) : null;
		if (link) return link;
	}
	return null;
}

/**
 * A project's tasks in the order you gave them, which is each task's
 * `sort_order`. Tasks that share a number keep the order they came in,
 * nearest first.
 */
function byOrder(rows: InboxItem[]): InboxItem[] {
	return [...rows].sort((a, b) => (a.task?.sort_order ?? 0) - (b.task?.sort_order ?? 0));
}

/**
 * The `sort_order` to save after one task is moved, by task id. `order` is
 * the section's tasks in their new order.
 *
 * When the neighbors' numbers leave room, only the moved task changes: it
 * goes halfway between them, or one past the end. When they do not (two
 * tasks share a number), every task in the section is numbered again from
 * the lowest number it had, and the ones whose number changes are returned.
 */
export function reorderValues(order: { id: string; sort_order: number }[], movedId: string): Map<string, number> {
	const at = order.findIndex((t) => t.id === movedId);
	const out = new Map<string, number>();
	if (at < 0) return out;
	const prev = order[at - 1]?.sort_order;
	const next = order[at + 1]?.sort_order;
	if (prev === undefined && next === undefined) return out;
	if (prev === undefined) out.set(movedId, next! - 1);
	else if (next === undefined) out.set(movedId, prev + 1);
	else if (prev < next) out.set(movedId, (prev + next) / 2);
	else {
		const base = Math.min(...order.map((t) => t.sort_order));
		order.forEach((t, i) => {
			if (t.sort_order !== base + i) out.set(t.id, base + i);
		});
	}
	if (out.get(movedId) === order[at].sort_order) out.delete(movedId);
	return out;
}

/**
 * The Inbox's List, section by section.
 *
 * "Triage" is first in every arrangement: your server's questions, then
 * the projects it suggests, then the tasks that wait to be sorted. Your own things follow, grouped as `arrange` says: your sorted
 * tasks, and what your server noticed, which is read and asks nothing.
 * "Your server" is last in every arrangement: what your server needs to
 * keep running, one row until you open it.
 *
 *   time     Today, This week, Later. Today holds anything for today or
 *            earlier.
 *   projects  one section per project, in the order `threads` gives, then
 *            what is in no project. Inside each, tasks keep the order you
 *            gave them (`byOrder`).
 *   people   one section per person, by name, then "No person"
 *   places   one section per place, by name, then "No place"
 *            What your server noticed goes with the person or place it
 *            is about (`noteLink`), and otherwise in that last section.
 *
 * `nameOf` gives a person's or a place's name. Each section shows up to
 * `SECTION_SHOWN` rows until its key is in `open`.
 */
export function listSections(src: {
	items: InboxItem[];
	questions: InboxItem[];
	/** The projects your server suggests. */
	suggestions?: InboxItem[];
	arrange: Arrangement;
	/** The projects to show sections for, in the order they are listed. */
	projects: { id: string; name: string }[];
	nameOf: (link: TaskLink) => string;
	open: ReadonlySet<string>;
}): ListSection[] {
	const { items, arrange } = src;
	const triage = [...src.questions, ...(src.suggestions ?? []), ...items.filter((it) => it.triage)];
	const yours = items.filter((it) => (it.task && !it.triage) || it.note);
	const out: Omit<ListSection, 'total'>[] = [{ key: 'triage', name: TRIAGE_SECTION, rows: triage }];

	if (arrange === 'time') {
		out.push(
			{ key: 'time:today', name: 'Today', rows: yours.filter((it) => it.ring <= 1) },
			{ key: 'time:week', name: RINGS[2], rows: yours.filter((it) => it.ring === 2) },
			{ key: 'time:later', name: RINGS[3], rows: yours.filter((it) => it.ring === 3) },
		);
	} else if (arrange === 'threads') {
		for (const t of src.projects) {
			out.push({ key: `project:${t.id}`, name: t.name, project: t.id, rows: byOrder(yours.filter((it) => it.projectId === t.id)) });
		}
		const shown = new Set(src.projects.map((t) => t.id));
		out.push({ key: 'project:', name: NO_PROJECT, rows: byOrder(yours.filter((it) => !it.projectId || !shown.has(it.projectId))) });
	} else {
		const kind = arrange === 'people' ? 'person' : 'place';
		const by = new Map<string, { name: string; link: TaskLink; rows: InboxItem[] }>();
		const none: InboxItem[] = [];
		for (const it of yours) {
			const link = it.task ? linkOf(it.task, kind) : it.note ? noteLink(it.note, kind, yours) : null;
			if (!link) {
				none.push(it);
				continue;
			}
			const group = by.get(link.id) ?? { name: src.nameOf(link), link, rows: [] };
			group.rows.push(it);
			by.set(link.id, group);
		}
		for (const [id, g] of [...by].sort((a, b) => a[1].name.localeCompare(b[1].name))) {
			out.push({ key: `${kind}:${id}`, name: g.name, subject: g.link, rows: g.rows });
		}
		out.push({ key: `${kind}:`, name: arrange === 'people' ? NO_PERSON : NO_PLACE, rows: none });
	}
	out.push({ key: 'upkeep', name: UPKEEP_SECTION, rows: items.filter((it) => it.attention), cap: UPKEEP_SHOWN });
	return capSections(out, src.open);
}


const KIND_ORDER: Record<ItemKind, number> = { needs: 0, insight: 1, task: 2 };

/** A task sits on the ring of its day: the day it is planned for, else the day it is due. */
export function taskRing(t: Pick<Task, 'due_on'> & { planned_at?: string | null }, now: Date): Ring {
	const group = dueGroup(taskDay(t), now);
	return group === 'today' ? 1 : group === 'tomorrow' || group === 'week' ? 2 : 3;
}

/** A note sits on the ring of the day it stops mattering. */
export function noteRing(n: Pick<Note, 'until'>, now: Date): Ring {
	const until = new Date(n.until).getTime();
	if (Number.isNaN(until)) return 2;
	const endOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime();
	// This week ends on Sunday, as it does for a task (`dueGroup`), and
	// always takes in tomorrow.
	const toSunday = (7 - now.getDay()) % 7;
	const endOfWeek = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1 + Math.max(toSunday, 1)).getTime();
	return until <= endOfToday ? 1 : until <= endOfWeek ? 2 : 3;
}

/** The project a note is listed under: its first project, or its first task's project. */
function noteProject(n: Note, tasks: Task[]): string | null {
	for (const subject of n.subjects) {
		const project = subject.match(/^\/project\/([^/?#]+)/);
		if (project) return project[1];
		const task = subject.match(/^\/task\/([^/?#]+)/);
		const home = task && tasks.find((t) => t.id === task[1])?.project_id;
		if (home) return home;
	}
	return null;
}

export function buildItems(src: {
	tasks: Task[];
	notes: Note[];
	attention: AttentionItem[];
	/** Ids of the active projects. A thing in any other project shows with no project. */
	active: ReadonlySet<string>;
	/** List the tasks you asked to be reminded of later too, marked as such. */
	showReminded?: boolean;
	now?: Date;
}): InboxItem[] {
	const now = src.now ?? new Date();
	const home = (id: string | null) => (id && src.active.has(id) ? id : null);
	const items: InboxItem[] = [];
	for (const a of src.attention) {
		items.push({ key: `attention:${a.key}`, kind: 'needs', ring: 0, title: a.title, glyph: attentionGlyph(a), meta: 'Your server', projectId: null, attention: a });
	}
	for (const n of src.notes) {
		items.push({ key: `note:${n.key}`, kind: 'insight', ring: noteRing(n, now), title: n.title || n.text, meta: n.when, projectId: home(noteProject(n, src.tasks)), note: n });
	}
	for (const t of src.tasks) {
		const reminders = reminderState(t, now);
		if (reminders.hiddenUntil && !src.showReminded) continue;
		const ring = taskRing(t, now);
		const triage = needsTriage(t);
		// Only a task that is in Now can run out of days there, or ask what to do with it.
		const inNow = !reminders.hiddenUntil && (ring <= 1 || !!reminders.cameBackAt || triage);
		const setAside = inNow ? leftOn(t, reminders.cameBackAt, now) : null;
		items.push({
			key: `task:${t.id}`,
			kind: 'task',
			// A task a reminder brought back is for today.
			ring: reminders.cameBackAt && ring > 1 ? 1 : ring,
			reminded: reminders.hiddenUntil ? { until: reminders.hiddenUntil, label: remindLabel(reminders.hiddenUntil, now) } : undefined,
			triage: triage || undefined,
			cameBackAt: reminders.cameBackAt ?? undefined,
			cameBackFrom: reminders.cameBackFrom ?? undefined,
			setAside: setAside ?? undefined,
			asking: (inNow && !setAside && !!reminders.cameBackAt && timesBack(t, now) >= SET_ASIDES) || undefined,
			title: t.title,
			meta: taskWhen(t, now) || 'No date',
			projectId: home(t.project_id),
			task: t,
		});
	}
	// Nearest first. What a reminder just brought back leads its day. On one
	// day a thing with a time comes before one without, in time order.
	return items.sort(
		(a, b) =>
			a.ring - b.ring ||
			(b.cameBackAt?.getTime() ?? 0) - (a.cameBackAt?.getTime() ?? 0) ||
			KIND_ORDER[a.kind] - KIND_ORDER[b.kind] ||
			((a.task && taskDay(a.task)) ?? '9').localeCompare((b.task && taskDay(b.task)) ?? '9') ||
			(a.task?.planned_at ?? '9').localeCompare(b.task?.planned_at ?? '9') ||
			a.title.localeCompare(b.title),
	);
}
