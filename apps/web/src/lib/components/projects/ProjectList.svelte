<script lang="ts">
	/**
	 * What a project holds, as one list with no headers. Kind pills sit on
	 * top (All, Tasks, Pages, Chats, Files, Links, Records; a pill hides when
	 * the project has nothing of its kind) with search at their end, then
	 * the options button and New (`add`: a task, page, chat, files or a link).
	 *
	 * All lists, in order: the tasks your server suggests for the project,
	 * its open tasks, everything you made or added (pages, chats, files,
	 * links), then the latest few records your server filed here. The rest of
	 * those are under Records. The people, places and organizations a project
	 * links are not rows here: the Links property names them.
	 *
	 * Records is a timeline (`timeGroups`): what is still ahead, then this
	 * week, last week and each earlier month, newest first. Each record has
	 * its date in the margin, its name and a line of its own words. It looks
	 * like the day page's event timeline. It has one form and one order, so
	 * the options button is hidden there and nothing is dragged into place.
	 *
	 * Story shows when the project's story has sections (`story`, from
	 * `$lib/projects/story`). Each section has its heading, the dates of the
	 * records it rests on, and its paragraphs. A sentence that rests on
	 * records is pressed to show them under its paragraph, and each one
	 * opens. The abstract is in the page's heading, not here.
	 *
	 * A suggested task (`changes`) is a row with "Suggested by Virtues",
	 * which opens what it rests on, then Add and Not now. Nothing changes
	 * until you accept. A row your server filed carries the star, with why
	 * it was added in its hover, and Remove.
	 *
	 * How it is shown comes from the options button after search
	 * (`projectViewPrefs`): as lines or as icons, in your order or newest
	 * first, and with finished tasks or without. Tasks stay lines in every
	 * view, since a task is checked off and an icon is opened.
	 *
	 * Your order is `app_project_items.sort_order`, highest first: a new thing
	 * arrives at the top, a chat with no row of its own sits at the end, and a
	 * row you drag (or move with Alt and an arrow key) stays where you put
	 * it. While you drag, the rows part to show where it would land (`preview`),
	 * and letting go keeps that order. A moved row goes to its new place at
	 * once, and it and the rows it passes glide there (`glide`), in lines and
	 * in icons. Newest first has no order to keep, so nothing moves there.
	 *
	 * Space peeks at the row you are pointing at or have focused: its first
	 * words, from `GET /api/projects/:id/previews`, with Open. Search (`/`)
	 * narrows the tasks and the rows by name and by first words, marks the
	 * match, shows a line of a record that matched in its body, and ends with
	 * a row that searches everything you have.
	 *
	 * A row can be dragged out, onto a project in the sidebar or into a page.
	 * Its menu opens it, peeks, marks a page as your draft or a source, files
	 * it in another project, or takes it out of this one.
	 */
	import { tick, type Snippet } from 'svelte';
	import type { ItemPreview, ProjectDetail, ProjectItemRole, Suggestion } from '$lib/api/client';
	import { getProjectPreviews, reextractDriveFile } from '$lib/api/client';
	import { boxApiVersion } from '$lib/boxApi';
	import { backendUrl } from '$lib/config/backend';
	import Icon from '$lib/components/Icon.svelte';
	import MenuItem from '$lib/components/MenuItem.svelte';
	import SearchField from '$lib/components/SearchField.svelte';
	import { Popover } from '$lib/floating';
	import VirtuesMark from '$lib/components/projects/VirtuesMark.svelte';
	import { IconButton, TextAction } from '$lib';
	import { projectStore } from '$lib/stores/project.svelte';
	import { contextMenu } from '$lib/stores/contextMenu.svelte';
	import type { ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import { search } from '$lib/stores/search.svelte';
	import { flip } from '$lib/utils/transitions';
	import { dueLabel } from '$lib/tasks/due';
	import { tasksStore } from '$lib/stores/tasks.svelte';
	import { projectViewPrefs, type ShowKind } from '$lib/projects/viewPrefs.svelte';
	import { timeGroups } from '$lib/projects/timeline';
	import type { ParsedStory, StorySection, StorySentence } from '$lib/projects/story';
	import { getProjectMenuItems } from '$lib/utils/contextMenuItems';
	import { memberIcon, memberName, removeFromProject, startRefDrag } from '$lib/utils/projectActions';
	import { toast } from 'svelte-sonner';

	let {
		project,
		readonly = false,
		active = false,
		changes = [],
		story = null,
		storyAt,
		onAcceptChange,
		onSetAsideChange,
		tasks,
		add,
		onOpen,
		onReorderDrag,
	}: {
		project: ProjectDetail;
		readonly?: boolean;
		/** This tab is the one in front, so its keys are the list's. */
		active?: boolean;
		/** The changes your server suggests for this project. */
		changes?: Suggestion[];
		/** The project's story, when it has one. */
		story?: ParsedStory | null;
		/** When the story was last written. */
		storyAt?: string;
		onAcceptChange?: (change: Suggestion) => void;
		onSetAsideChange?: (change: Suggestion) => void;
		/** The project's task list, given the text being looked for. */
		tasks?: Snippet<[string]>;
		/** New, at the end of the bar over the list: what you can add to the project. */
		add?: Snippet;
		onOpen: (url: string) => void;
		/** Says when a row is being dragged to reorder, so the page does not offer to add it. */
		onReorderDrag?: (active: boolean) => void;
	} = $props();

	interface Row {
		url: string;
		/** Where it opens. A recorded conversation opens on its day's page, since it has no page of its own. */
		open: string;
		title: string;
		kind: string;
		group: string;
		icon: string;
		/** The time the row is dated by. */
		at: string;
		role?: string;
		status?: string;
		/** Has a row in `app_project_items`, so it takes part in the order. */
		ordered: boolean;
		/** Your server filed it here, rather than you. */
		gathered: boolean;
		/** Why your server filed it here, when it says. */
		filedBecause?: string;
	}

	/** What a member is, from its route: its word, and the group it is listed in. */
	function kindOf(url: string): [string, string] {
		if (url.startsWith('/chat/')) return ['Chat', 'Chats'];
		if (url.startsWith('/conversation/')) return ['Conversation', 'Conversations'];
		if (url.startsWith('/browsing/')) return ['Browsing', 'Browsing'];
		if (url.startsWith('/record/calendar_event/')) return ['Event', 'Events'];
		if (url.startsWith('/record/communication_message/') || url.startsWith('/record/communication_email/')) return ['Message', 'Messages'];
		if (url.startsWith('/record/')) return ['Record', 'Records'];
		if (/^https?:\/\//.test(url)) return ['Link', 'Links'];
		const kinds: Record<string, [string, string]> = {
			page: ['Page', 'Pages'],
			drive: ['File', 'Files'],
			person: ['Person', 'People'],
			place: ['Place', 'Places'],
			org: ['Organization', 'Organizations'],
			object: ['Object', 'Objects'],
			day: ['Day', 'Days'],
		};
		return kinds[url.split('/')[1] ?? ''] ?? ['Added', 'Other'];
	}
	/** In a project a file is one thing among pages and links, so it wears a sheet, and a picture wears a picture. */
	function fileIcon(name: string): string {
		return PICTURE.test(name) ? 'mynaui:image' : 'mynaui:file';
	}
	const PICTURE = /\.(png|jpe?g|gif|webp|avif)$/i;
	/** The groups Records lists: what happened, from your sources. */
	const RECORDS = new Set(['Conversations', 'Browsing', 'Events', 'Messages', 'Records']);
	/** The groups each pill lists; All lists every group. */
	const SHOWN: Record<ShowKind, string[] | null> = {
		all: null,
		tasks: [],
		pages: ['Pages'],
		chats: ['Chats'],
		files: ['Files'],
		links: ['Links'],
		records: [...RECORDS],
		story: [],
	};
	const PILLS: { id: ShowKind; label: string }[] = [
		{ id: 'all', label: 'All' },
		{ id: 'tasks', label: 'Tasks' },
		{ id: 'pages', label: 'Pages' },
		{ id: 'chats', label: 'Chats' },
		{ id: 'files', label: 'Files' },
		{ id: 'links', label: 'Links' },
		{ id: 'records', label: 'Records' },
		{ id: 'story', label: 'Story' },
	];
	/** How many of the records your server filed All shows, newest first. */
	const GATHERED_IN_ALL = 3;

	/** Which kinds are listed. It starts at All each time the page opens. */
	let show = $state<ShowKind>('all');

	let statusOverride = $state<Record<string, string>>({});

	/** The groups the header's line names, which this table leaves out. */
	const IN_THE_LINE = new Set(['People', 'Places', 'Organizations', 'Objects']);

	/** Everything the project holds, in your order. The order is kept across all of it. */
	const allRows = $derived.by<Row[]>(() => {
		const chats = new Map((project.chats ?? []).map((c) => [`/chat/${c.id}`, c]));
		const ordered = [...project.items]
			.sort((a, b) => b.sort_order - a.sort_order || b.added_at.localeCompare(a.added_at))
			.map((i): Row => {
				const chat = chats.get(i.url);
				const [kind, group] = kindOf(i.url);
				return {
					url: i.url,
					open: i.open_url ?? i.url,
					title: chat ? chat.title || 'Untitled chat' : memberName(i),
					kind,
					group,
					icon: chat ? 'atlas:chats' : kind === 'File' ? fileIcon(memberName(i)) : memberIcon(i.url),
					at: chat?.created_at ?? i.occurred_at ?? i.added_at,
					role: i.role,
					status: statusOverride[i.url] ?? i.status ?? undefined,
					ordered: true,
					gathered: i.added_by === 'model' || i.added_by === 'magnet',
					filedBecause: i.reason?.replace(/\.+$/, '') || undefined,
				};
			});
		const listed = new Set(ordered.map((r) => r.url));
		const loose = (project.chats ?? [])
			.filter((c) => !listed.has(`/chat/${c.id}`))
			.map((c): Row => ({
				url: `/chat/${c.id}`,
				open: `/chat/${c.id}`,
				title: c.title || 'Untitled chat',
				kind: 'Chat',
				group: 'Chats',
				icon: 'atlas:chats',
				at: c.created_at ?? c.last_message_at,
				ordered: false,
				gathered: false,
			}));
		if (preview) {
			// The order being tried while a row is in the air.
			const at = new Map(preview.map((url, i) => [url, i]));
			ordered.sort((a, b) => (at.get(a.url) ?? Infinity) - (at.get(b.url) ?? Infinity));
		}
		return [...ordered, ...loose];
	});
	/** What the table lists. */
	const rows = $derived(allRows.filter((r) => !IN_THE_LINE.has(r.group)));

	// ── the first words of each thing ──────────────────────────────────────
	let previews = $state<Record<string, ItemPreview>>({});
	$effect(() => {
		void project.items.length;
		void (project.chats ?? []).length;
		const id = project.id;
		boxApiVersion()
			// The route came with API 7; an older server has no previews to give.
			.then((v) => ((v ?? 0) >= 7 ? getProjectPreviews(id) : {}))
			.then((p) => {
				if (id === project.id) previews = p;
			})
			.catch((e) => {
				// An aid, not the content: peek and find do without it.
				console.error('[ProjectList] previews failed:', e);
				previews = {};
			});
	});

	// ── search ─────────────────────────────────────────────────────────────
	let query = $state('');
	let findEl = $state<HTMLInputElement | null>(null);
	const q = $derived(query.trim().toLowerCase());

	/** Where a row answers the query: in its name, or in its first words. */
	function whereOf(r: Row): { snippet: string | null } | null {
		if (!q) return { snippet: null };
		const inTitle = r.title.toLowerCase().includes(q);
		const p = previews[r.url];
		const body = p ? [p.title, p.question, p.text].filter(Boolean).join(' ') : '';
		const at = body.toLowerCase().indexOf(q);
		if (!inTitle && at < 0) return null;
		if (inTitle || at < 0) return { snippet: null };
		const from = Math.max(0, at - 24);
		const to = Math.min(body.length, at + q.length + 32);
		return { snippet: `${from > 0 ? '…' : ''}${body.slice(from, to).replace(/\s+/g, ' ')}${to < body.length ? '…' : ''}` };
	}

	/** A string cut at each match, so the match can be marked. */
	function marked(text: string): { text: string; hit: boolean }[] {
		if (!q) return [{ text, hit: false }];
		const out: { text: string; hit: boolean }[] = [];
		const lower = text.toLowerCase();
		let i = 0;
		for (;;) {
			const at = lower.indexOf(q, i);
			if (at < 0) break;
			if (at > i) out.push({ text: text.slice(i, at), hit: false });
			out.push({ text: text.slice(at, at + q.length), hit: true });
			i = at + q.length;
		}
		if (i < text.length) out.push({ text: text.slice(i), hit: false });
		return out;
	}

	// ── what is listed, and in what order ──────────────────────────────────
	const arrange = $derived(projectViewPrefs.arrange);
	/** Records your server filed. All keeps only the newest few, after what you made. */
	const isGathered = (r: Row) => r.gathered && RECORDS.has(r.group);
	const kept = $derived.by(() => {
		const groups = SHOWN[show];
		return rows.filter((r) => (groups === null || groups.includes(r.group)) && whereOf(r) !== null);
	});
	/** Records, grouped by when they happened. Null under every other pill. */
	const timeline = $derived(show === 'records' ? timeGroups(kept) : null);
	const shown = $derived.by(() => {
		if (timeline) return timeline.flatMap((g) => g.rows);
		const sorted = arrange === 'recent' ? [...kept].sort((a, b) => b.at.localeCompare(a.at)) : kept;
		if (show !== 'all' || q) return sorted;
		const latest = sorted
			.filter(isGathered)
			.sort((a, b) => b.at.localeCompare(a.at))
			.slice(0, GATHERED_IN_ALL);
		return [...sorted.filter((r) => !isGathered(r)), ...latest];
	});
	const showTasks = $derived(show === 'all' || show === 'tasks');

	// What your server suggests.
	// Only a task has a project; a question about a name has none.
	const taskChanges = $derived(readonly ? [] : changes.filter((c) => c.kind === 'task'));
	/** The project has open tasks here, or ones your server suggests. */
	const hasTasks = $derived(
		(tasksStore.loaded ? tasksStore.open.some((t) => t.project_id === project.id) : (project.tasks?.length ?? 0) > 0) ||
			(project.tasks_also_about?.length ?? 0) > 0 ||
			taskChanges.length > 0 ||
			projectViewPrefs.finished,
	);
	/** A task's name answers the search, so the list does not say nothing matched. */
	const taskHit = $derived(
		!!q && showTasks && tasksStore.open.some((t) => t.project_id === project.id && t.title.toLowerCase().includes(q)),
	);
	// ── the story ──────────────────────────────────────────────────────────
	const hasStory = $derived((story?.sections.length ?? 0) > 0);
	$effect(() => {
		// The story is read, not searched or listed: a search goes to All, and
		// a story that has gone takes its pill with it.
		if (show === 'story' && (q || !hasStory)) show = 'all';
	});
	/** A record's row by its page, whatever exchange of a conversation the project's link names. */
	const rowBySource = $derived(new Map(allRows.map((r) => [r.url.split('?')[0], r])));
	/** The dates of the records a section rests on: "Feb 9", or "Feb 9 to Feb 15". */
	function spanOf(section: StorySection): string | null {
		const days = section.paragraphs
			.flat()
			.flatMap((s) => s.sources)
			.map((url) => rowBySource.get(url)?.at)
			.filter((at): at is string => !!at)
			.sort();
		if (days.length === 0) return null;
		const first = day(days[0]);
		const last = day(days[days.length - 1]);
		if (first === last) return first;
		// Two days of one year say the year once: "Feb 3 to Feb 8, 2027".
		const sameYear = new Date(days[0]).getFullYear() === new Date(days[days.length - 1]).getFullYear();
		return `${sameYear ? monthDay(days[0]) : first} to ${last}`;
	}
	/** The sentence whose records are shown, as "section.paragraph.sentence". */
	let picked = $state<string | null>(null);
	$effect(() => {
		if (show !== 'story') picked = null;
	});
	function pick(key: string) {
		picked = picked === key ? null : key;
	}
	function sentenceKey(e: KeyboardEvent, key: string) {
		if (e.key === 'Enter' || e.key === ' ') {
			e.preventDefault();
			pick(key);
		} else if (e.key === 'Escape' && picked === key) {
			e.preventDefault();
			picked = null;
		}
	}

	/** A pill shows only when the project has something of its kind. */
	const pills = $derived(
		PILLS.filter((p) => {
			if (p.id === 'story') return hasStory;
			if (p.id === 'all' || p.id === show) return true;
			if (p.id === 'tasks') return hasTasks;
			const groups = SHOWN[p.id] ?? [];
			return rows.some((r) => groups.includes(r.group));
		}),
	);

	// ── a row's words ──────────────────────────────────────────────────────
	function day(iso: string): string {
		const d = new Date(iso);
		const sameYear = d.getFullYear() === new Date().getFullYear();
		return d.toLocaleDateString('en-US', { month: 'short', day: 'numeric', year: sameYear ? undefined : 'numeric' });
	}
	/** A date for the timeline's margin, which has no room for a year. The group's name gives the year of an earlier one. */
	function monthDay(iso: string): string {
		return new Date(iso).toLocaleDateString('en-US', { month: 'short', day: 'numeric' });
	}
	/** What is said after a name, quietly: a draft, or how reading a file is going. */
	function aside(r: Row): string | null {
		if (r.role === 'manuscript') return 'Your draft';
		if (r.status === 'pending' || r.status === 'extracting') return 'Reading…';
		if (r.status === 'no_text') return 'No text layer';
		return null;
	}

	/** A record's own words on one line: the line the search matched, or its first words. */
	function wordsOf(r: Row): string | null {
		const snippet = whereOf(r)?.snippet;
		if (snippet) return snippet;
		const p = previews[r.url];
		const text = (p?.text || p?.question || '').replace(/\s+/g, ' ').trim();
		return text && text !== r.title ? text.slice(0, 200) : null;
	}

	/** A file that is a picture shows itself, as it does on a desktop. */
	function pictureOf(r: Row): string | null {
		if (r.kind !== 'File' || !PICTURE.test(r.title)) return null;
		const id = r.url.split('/')[2];
		return id ? backendUrl(`/api/drive/files/${id}/download`) : null;
	}
	/** A file's type, from its name: PDF, DOCX, CSV. */
	function extOf(r: Row): string | null {
		return r.kind === 'File' ? (r.title.match(/\.([a-z0-9]{2,4})$/i)?.[1]?.toUpperCase() ?? null) : null;
	}

	async function retry(url: string) {
		const fileId = url.split('/')[2];
		if (!fileId) return;
		try {
			await reextractDriveFile(fileId);
			statusOverride = { ...statusOverride, [url]: 'pending' };
		} catch (e) {
			console.error('[ProjectList] reading the file again failed:', e);
			toast.error("Your server couldn't read that file again", { description: 'Try again in a moment' });
		}
	}

	async function setRole(url: string, role: ProjectItemRole) {
		try {
			await projectStore.setItemRole(project.id, url, role);
		} catch (e) {
			console.error('[ProjectList] role change failed:', e);
			toast.error("Your server couldn't change that", { description: 'Nothing changed. Try again' });
		}
	}

	function menu(r: Row, e: MouseEvent) {
		e.preventDefault();
		const items: ContextMenuItem[] = [
			{ id: 'open', label: 'Open', icon: 'mynaui:external-link', action: () => onOpen(r.open) },
			{ id: 'peek', label: 'Peek', icon: 'mynaui:eye', action: () => (peeking = r.url) },
		];
		if (r.url.startsWith('/page/') && !readonly) {
			const draft = r.role === 'manuscript';
			items.push({
				id: 'draft',
				label: draft ? 'Use as a source' : 'Mark as your draft',
				description: draft ? 'Chats here can draw on it again' : "Chats here won't cite it back to you",
				icon: draft ? 'mynaui:book-open' : 'mynaui:pen',
				dividerBefore: true,
				action: () => setRole(r.url, draft ? 'library' : 'manuscript'),
			});
		}
		items.push(
			...getProjectMenuItems(r.url).map((i) => ({
				...i,
				submenu: i.submenu?.filter((s) => s.id !== 'remove-from-project'),
			})),
		);
		if (!readonly) {
			items.push({
				id: 'remove',
				label: 'Remove from project',
				icon: 'mynaui:x',
				dividerBefore: true,
				variant: 'destructive',
				action: () => void removeFromProject(project, r.url),
			});
		}
		contextMenu.show({ x: e.clientX, y: e.clientY }, items);
	}

	// ── your order ─────────────────────────────────────────────────────────
	/**
	 * How a row travels when the order changes. A longer trip takes a little
	 * longer, between 160 and 320ms, so a row moved across the list does not
	 * flash past. `flip` is still for someone who asked for less motion.
	 */
	const glide = (node: Element, rects: { from: DOMRect; to: DOMRect }) =>
		flip(node, rects, { duration: (distance) => Math.min(320, Math.max(160, 120 + distance * 0.4)) });

	let dragging = $state<string | null>(null);
	/**
	 * The order being tried while a row is in the air: every ordered url, in
	 * the order shown. The rows part as it changes, and a drop keeps it. Null
	 * when nothing is being moved, or the pointer has left the list.
	 */
	let preview = $state<string[] | null>(null);
	/** A change is not made again until the rows it moved have had time to travel. */
	let settleUntil = 0;
	const SETTLE_MS = 120;
	const icons = $derived(projectViewPrefs.showAs === 'icons');
	const canOrder = $derived(!readonly && !q && arrange !== 'recent' && show !== 'records');

	async function saveOrder(urls: string[]) {
		try {
			// Shown highest first, stored lowest first.
			await projectStore.reorderItems(project.id, [...urls].reverse());
		} catch (e) {
			console.error('[ProjectList] reorder failed:', e);
			toast.error("Your server couldn't keep that order", { description: 'Try moving it again' });
		}
	}
	/** Every ordered url, in the order shown. */
	const orderedUrls = () => allRows.filter((r) => r.ordered).map((r) => r.url);
	/** Put `url` just before or after `target` in your order. */
	function place(url: string, target: string, after: boolean) {
		if (url === target) return;
		const urls = orderedUrls();
		const from = urls.indexOf(url);
		if (from < 0) return;
		urls.splice(from, 1);
		const to = urls.indexOf(target);
		if (to < 0) return;
		urls.splice(after ? to + 1 : to, 0, url);
		void saveOrder(urls);
	}

	function onDragStart(e: DragEvent, r: Row) {
		startRefDrag(e, r.url, r.title);
		if (r.ordered && canOrder) {
			dragging = r.url;
			onReorderDrag?.(true);
		}
	}
	function endDrag() {
		dragging = null;
		preview = null;
		onReorderDrag?.(false);
	}
	/**
	 * The row in the air is over `r`. Once the pointer is past `r`'s middle
	 * in the direction of travel, `r` gives way and the row takes its place.
	 * The row then sits under the pointer, so nothing moves again until the
	 * pointer reaches the next row's middle.
	 */
	function onDragOver(e: DragEvent, r: Row) {
		const moving = allRows.find((x) => x.url === dragging);
		if (!dragging || !moving) return;
		// The list takes the drop wherever the pointer is, its own place included.
		e.preventDefault();
		e.stopPropagation();
		if (e.dataTransfer) e.dataTransfer.dropEffect = 'link';
		if (r.url === dragging || !r.ordered) return;
		if (performance.now() < settleUntil) return;
		const urls = orderedUrls();
		const from = urls.indexOf(dragging);
		const to = urls.indexOf(r.url);
		if (from < 0 || to < 0) return;
		const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
		// Icons run across, rows run down.
		const past = icons ? e.clientX >= box.left + box.width / 2 : e.clientY >= box.top + box.height / 2;
		if (from < to ? !past : past) return;
		urls.splice(from, 1);
		urls.splice(to, 0, dragging);
		preview = urls;
		settleUntil = performance.now() + SETTLE_MS;
	}
	/** Over the list but between rows: the drop is still the list's. */
	function onListOver(e: DragEvent) {
		if (!dragging) return;
		e.preventDefault();
		e.stopPropagation();
		if (e.dataTransfer) e.dataTransfer.dropEffect = 'link';
	}
	/**
	 * The pointer left the list with the row, so the list goes back to how it
	 * was. Leaving one row for the next also fires this, so the pointer's own
	 * place decides: the element it moved to is not told in every browser.
	 */
	function onListLeave(e: DragEvent) {
		if (!dragging || !preview) return;
		const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const inside = e.clientX >= box.left && e.clientX <= box.right && e.clientY >= box.top && e.clientY <= box.bottom;
		if (!inside) preview = null;
	}
	function onDrop(e: DragEvent) {
		if (!dragging) return;
		e.preventDefault();
		e.stopPropagation();
		// The store takes the order before its save, so the rows stay where they are.
		if (preview) void saveOrder(preview);
		endDrag();
	}

	// ── keys, and the peek ─────────────────────────────────────────────────
	/** The row the pointer is on, so Space can peek at it without a click. */
	let hovered = $state<string | null>(null);
	let peeking = $state<string | null>(null);
	const peekRow = $derived(peeking ? (shown.find((r) => r.url === peeking) ?? null) : null);
	let listEl: HTMLElement | undefined = $state();

	function focusRow(url: string) {
		listEl?.querySelector<HTMLElement>(`[data-url="${CSS.escape(url)}"]`)?.focus();
	}

	function rowKey(e: KeyboardEvent, r: Row, peers: Row[]) {
		// While the peek is open its keys are the window's, wherever focus is.
		if (peeking) return;
		if (e.key === ' ') {
			// A button's own Space would open the row; here it peeks. The window's
			// handler skips a key that was already taken, so the peek opens here.
			e.preventDefault();
			peeking = r.url;
			return;
		}
		const i = peers.findIndex((x) => x.url === r.url);
		const back = e.key === 'ArrowUp' || e.key === 'ArrowLeft';
		const forward = e.key === 'ArrowDown' || e.key === 'ArrowRight';
		if (!back && !forward) return;
		const target = peers[i + (forward ? 1 : -1)];
		if (!target) return;
		e.preventDefault();
		if (e.altKey) {
			if (canOrder && r.ordered && target.ordered) {
				place(r.url, target.url, forward);
				// Moving a row in the page drops its focus; it is given back, so
				// the same key moves the row again.
				void tick().then(() => focusRow(r.url));
			}
			return;
		}
		focusRow(target.url);
	}

	function windowKey(e: KeyboardEvent) {
		if (!active || e.defaultPrevented) return;
		const t = e.target as HTMLElement | null;
		const typing = !!t && (t.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(t.tagName));
		if (peeking) {
			const i = shown.findIndex((r) => r.url === peeking);
			if (e.key === ' ' || e.key === 'Escape') {
				e.preventDefault();
				const back = peeking;
				peeking = null;
				focusRow(back);
			} else if (e.key === 'Enter') {
				e.preventDefault();
				const url = peekRow?.open ?? peeking;
				peeking = null;
				onOpen(url);
			} else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
				e.preventDefault();
				const next = shown[i + (e.key === 'ArrowDown' ? 1 : -1)];
				if (next) peeking = next.url;
			}
			return;
		}
		if (typing || e.metaKey || e.ctrlKey || e.altKey) return;
		if (e.key === '/') {
			e.preventDefault();
			findEl?.focus();
		} else if (e.key === ' ') {
			const focused = (document.activeElement as HTMLElement | null)?.dataset?.url ?? null;
			const url = focused && shown.some((r) => r.url === focused) ? focused : hovered;
			if (!url) return;
			e.preventDefault();
			peeking = url;
		}
	}
	/** A button fires its click when Space comes up; a peek must not open the row. */
	function rowKeyUp(e: KeyboardEvent) {
		if (e.key === ' ') e.preventDefault();
	}

	/** The suggestion whose reasons are open under it. */
	let whyOpen = $state<string | null>(null);
</script>

<svelte:window onkeydown={windowKey} />

<div class="list" bind:this={listEl}>
	<div class="bar">
		<!-- All alone chooses nothing, so the pills wait for a second kind. Their place is kept, so search stays at the end. -->
		<div class="pills" role="tablist" aria-label="Kind">
			{#if pills.length > 1}
				{#each pills as p (p.id)}
					<button type="button" role="tab" class="kind" aria-selected={show === p.id} onclick={() => (show = p.id)}>{p.label}</button>
				{/each}
			{/if}
		</div>
		<div class="search">
			<SearchField
				bind:value={query}
				bind:input={findEl}
				placeholder="Search this project"
				aria-keyshortcuts="/"
				onkeydown={(e) => {
					// Esc clears what you typed; with nothing typed it lets go of the field.
					if (e.key === 'Escape' && !query) findEl?.blur();
				}}
			/>
		</div>
		<!-- Records has one form and one order. The button keeps its place, so search does not move. -->
		<span class="options" class:gone={show === 'records' || show === 'story'}>
		<Popover placement="bottom-end" offset={4}>
			{#snippet trigger({ open, toggle }: { open: boolean; toggle: () => void })}
				<IconButton icon="mynaui:filter" label="List options" expanded={open} haspopup="menu" disabled={show === 'records' || show === 'story'} onclick={toggle} />
			{/snippet}
			{#snippet children()}
				<div class="menu" role="menu" aria-label="List options">
					<MenuItem role="menuitemradio" icon="mynaui:list" checked={projectViewPrefs.showAs === 'lines'} label="As lines"
						onclick={() => projectViewPrefs.set({ showAs: 'lines' })} />
					<MenuItem role="menuitemradio" icon="mynaui:grid" checked={projectViewPrefs.showAs === 'icons'} label="As icons"
						onclick={() => projectViewPrefs.set({ showAs: 'icons' })} />
					<div class="menu-gap"></div>
					<MenuItem role="menuitemradio" checked={projectViewPrefs.arrange === 'order'} label="In your order"
						onclick={() => projectViewPrefs.set({ arrange: 'order' })} />
					<MenuItem role="menuitemradio" checked={projectViewPrefs.arrange === 'recent'} label="Newest first"
						onclick={() => projectViewPrefs.set({ arrange: 'recent' })} />
					<div class="menu-gap"></div>
					<MenuItem
						role="menuitemcheckbox"
						checked={projectViewPrefs.finished}
						label="Finished tasks"
						onclick={() => projectViewPrefs.set({ finished: !projectViewPrefs.finished })}
					/>
				</div>
			{/snippet}
		</Popover>
		</span>
		{#if add && !readonly}
			<span class="add">{@render add()}</span>
		{/if}
	</div>

	{#if showTasks}
		<section class="tasks" aria-label="Tasks">
			{#if !q}
				{#each taskChanges as c (c.id)}{@render change(c)}{/each}
			{/if}
			{@render tasks?.(q ? query.trim() : '')}
		</section>
	{/if}

	{#if show === 'story' && story}
		<article class="story" aria-label="Story">
			{#each story.sections as section, si (si)}
				{@const span = spanOf(section)}
				<section>
					{#if span}<div class="span">{span}</div>{/if}
					<h3 class="story-h">{section.heading}</h3>
					{#each section.paragraphs as paragraph, pi (pi)}
						{@render storyParagraph(paragraph, `${si}.${pi}`)}
					{/each}
				</section>
			{/each}
			{#if storyAt}<p class="story-foot">Last added to on {day(storyAt)}.</p>{/if}
		</article>
	{:else if show === 'tasks'}
		<!-- Only the tasks were asked for. -->
	{:else if rows.length === 0 && !q}
		{#if !readonly && !hasTasks}
			<p class="empty">Drop a file here, paste a link, or use Add. Chats here answer from what you add.</p>
		{/if}
	{:else if shown.length === 0 && !taskHit}
		<p class="empty">{q ? `Nothing in this project matches “${query.trim()}”.` : 'Nothing of that kind is in this project.'}</p>
	{:else if timeline}
		<div class="timeline">
			{#each timeline as g (g.label)}
				<section aria-label={g.label}>
					<h3 class="when">{g.label}</h3>
					<ul class="entries">
						{#each g.rows as r (r.url)}
							<li>{@render entry(r, shown)}</li>
						{/each}
					</ul>
				</section>
			{/each}
		</div>
	{:else if icons}
		<ul class="icons" aria-label="In this project" ondragover={onListOver} ondragleave={onListLeave} ondrop={onDrop}>
			{#each shown as r (r.url)}
				{@const picture = pictureOf(r)}
				{@const ext = extOf(r)}
				<li
					class:dragging={dragging === r.url}
					animate:glide
				>
					<button
						type="button"
						class="cell"
						data-url={r.url}
						draggable="true"
						ondragstart={(e) => onDragStart(e, r)}
						ondragend={endDrag}
						ondragover={(e) => onDragOver(e, r)}
						ondrop={onDrop}
						onmouseenter={() => (hovered = r.url)}
						onmouseleave={() => (hovered = null)}
						onclick={() => onOpen(r.open)}
						oncontextmenu={(e) => menu(r, e)}
						onkeydown={(e) => rowKey(e, r, shown)}
						onkeyup={rowKeyUp}
					>
						<span class="art" aria-hidden="true">
							{#if picture}
								<img class="picture" src={picture} alt="" loading="lazy" draggable="false" />
							{:else if r.kind === 'Page' || r.kind === 'File'}
								<svg class="paper" viewBox="0 0 52 64" width="52" height="64">
									<path class="leaf" d="M7 1.5h26.5L48.5 16.5V58a4.5 4.5 0 0 1-4.5 4.5H8A4.5 4.5 0 0 1 3.5 58V5A3.5 3.5 0 0 1 7 1.5z" />
									<path class="fold" d="M33.5 1.5V12a4.5 4.5 0 0 0 4.5 4.5h10.5" />
									{#if ext}
										<text class="ext" x="26" y="46" text-anchor="middle">{ext}</text>
									{:else}
										<path class="lines" d="M12 27h28M12 34h28M12 41h28M12 48h16" />
									{/if}
								</svg>
							{:else}
								<span class="tile"><Icon icon={r.icon} width="24" /></span>
							{/if}
						</span>
						<span class="cap">{#each marked(r.title) as part}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}</span>
						{#if aside(r)}<span class="cap2">{aside(r)}</span>{/if}
						{#if r.gathered}<span class="cell-star"><VirtuesMark label="Added by Virtues" /></span>{/if}
					</button>
				</li>
			{/each}
		</ul>
	{:else}
		<ul class="rows" aria-label="In this project" ondragover={onListOver} ondragleave={onListLeave} ondrop={onDrop}>
			{#each shown as r (r.url)}
				<li
					class:dragging={dragging === r.url}
					class:snippet={!!whereOf(r)?.snippet}
					animate:glide
				>
					{@render line(r, shown)}
				</li>
			{/each}
		</ul>
	{/if}

	{#if q}
		<button type="button" class="row everywhere" onclick={() => search.show(query.trim())}>
			<Icon icon="mynaui:search" width="16" />
			<span>Search everything for “{query.trim()}”</span>
		</button>
	{/if}
</div>

<!-- A task your server suggests: an empty ring, its name, the mark that
     opens what it rests on, then Add and Not now. -->
{#snippet change(c: Suggestion)}
	<div class="srv">
		<span class="ring" aria-hidden="true"></span>
		<span class="t" title={c.sentence}>{c.payload.title ?? c.sentence}</span>
		<button type="button" class="by" aria-expanded={whyOpen === c.id} onclick={() => (whyOpen = whyOpen === c.id ? null : c.id)}>
			<VirtuesMark /><span class="by-words">Suggested by Virtues</span>
		</button>
		<button type="button" class="pill" onclick={() => onAcceptChange?.(c)}>Add</button>
		<button type="button" class="pill q" onclick={() => onSetAsideChange?.(c)}>Not now</button>
		{#if c.payload.due_on}<span class="m">{dueLabel(c.payload.due_on, null)}</span>{/if}
	</div>
	{#if whyOpen === c.id}
		<div class="why">
			<p>{c.sentence}</p>
			{#if c.evidence.length > 0}
				<ul aria-label="What it rests on">
					{#each c.evidence as e, i (i)}
						<li><button type="button" class="src" onclick={() => onOpen(e.route)}>{e.text}</button></li>
					{/each}
				</ul>
			{/if}
		</div>
	{/if}
{/snippet}

<!-- What sits in a line's <li>. The <li> itself is written in each list,
     since a row can only glide as the direct child of its keyed list. The
     date and Remove sit beside the row's button, since a button cannot
     hold another. -->
{#snippet line(r: Row, peers: Row[])}
	{@const where = whereOf(r)}
	<button
		type="button"
		class="row"
		data-url={r.url}
		draggable="true"
		ondragstart={(e) => onDragStart(e, r)}
		ondragend={endDrag}
		ondragover={(e) => onDragOver(e, r)}
		ondrop={onDrop}
		onmouseenter={() => (hovered = r.url)}
		onmouseleave={() => (hovered = null)}
		onclick={() => onOpen(r.open)}
		oncontextmenu={(e) => menu(r, e)}
		onkeydown={(e) => rowKey(e, r, peers)}
		onkeyup={rowKeyUp}
		aria-keyshortcuts={r.ordered && canOrder ? 'Alt+ArrowUp Alt+ArrowDown' : undefined}
	>
		<Icon icon={r.icon} width="16" />
		<span class="t"
			><span class="name">{#each marked(r.title) as part}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}{#if !where?.snippet && aside(r)}<span class="sub"
						>{aside(r)}</span
					>{/if}</span
			>{#if where?.snippet}<span class="snip"
					>{#each marked(where.snippet) as part}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}</span
				>{/if}</span
		>
		{#if r.gathered}
			<span class="star" data-tip={r.filedBecause ? `Added by Virtues: ${r.filedBecause}` : 'Added by Virtues'}
				><VirtuesMark label="Added by Virtues" /></span
			>
		{/if}
	</button>
	{#if r.status === 'failed'}
		<span class="retry">Reading failed. <TextAction inline onclick={() => retry(r.url)}>Try again</TextAction></span>
	{:else if r.gathered && !readonly}
		<span class="remove"><TextAction inline onclick={() => void removeFromProject(project, r.url)}>Remove</TextAction></span>
	{/if}
	<span class="m">{day(r.at)}</span>
{/snippet}

<!-- A paragraph of the story. A sentence that rests on records is pressed
     to show them under the paragraph, where each one opens. -->
{#snippet storyParagraph(paragraph: StorySentence[], key: string)}
	{@const open = paragraph.findIndex((_, i) => picked === `${key}.${i}`)}
	<p class="story-p">
		{#each paragraph as sentence, i (i)}
			{#if sentence.sources.length > 0}
				<span
					class="sentence"
					class:picked={open === i}
					role="button"
					tabindex="0"
					aria-expanded={open === i}
					onclick={() => pick(`${key}.${i}`)}
					onkeydown={(e) => sentenceKey(e, `${key}.${i}`)}>{sentence.text}</span
				>{' '}
			{:else}
				{sentence.text}{' '}
			{/if}
		{/each}
	</p>
	{#if open >= 0}
		<div class="sources" role="group" aria-label="The records this sentence rests on">
			{#each paragraph[open].sources as url (url)}
				{@const r = rowBySource.get(url)}
				<button type="button" class="source" onclick={() => onOpen(r?.open ?? url)}>
					<Icon icon={r?.icon ?? memberIcon(url)} width="14" />
					<span class="source-name">{r?.title ?? 'A record no longer in this project'}</span>
					{#if r}<span class="source-day">{day(r.at)}</span>{/if}
				</button>
			{/each}
		</div>
	{/if}
{/snippet}

<!-- A record on the timeline: its date in the margin, a ring on the line,
     then its name over a line of its own words. -->
{#snippet entry(r: Row, peers: Row[])}
	{@const words = wordsOf(r)}
	<span class="date" title={day(r.at)}>{monthDay(r.at)}</span>
	<span class="rail" aria-hidden="true"><span class="dot"></span></span>
	<div class="body">
		<button
			type="button"
			class="row entry"
			data-url={r.url}
			draggable="true"
			ondragstart={(e) => onDragStart(e, r)}
			ondragend={endDrag}
			onmouseenter={() => (hovered = r.url)}
			onmouseleave={() => (hovered = null)}
			onclick={() => onOpen(r.open)}
			oncontextmenu={(e) => menu(r, e)}
			onkeydown={(e) => rowKey(e, r, peers)}
			onkeyup={rowKeyUp}
		>
			<Icon icon={r.icon} width="16" />
			<span class="t"
				><span class="name">{#each marked(r.title) as part}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}</span
				>{#if words}<span class="snip"
						>{#each marked(words) as part}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}</span
					>{/if}</span
			>
		</button>
		{#if r.gathered && !readonly}
			<span class="remove"><TextAction inline onclick={() => void removeFromProject(project, r.url)}>Remove</TextAction></span>
		{/if}
	</div>
{/snippet}

{#if peekRow}
	{@const p = previews[peekRow.url]}
	{@const picture = pictureOf(peekRow)}
	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	<div class="veil" onclick={() => (peeking = null)}>
		<div class="sheet" role="dialog" tabindex="-1" aria-label={peekRow.title} onclick={(e) => e.stopPropagation()}>
			<div class="sheet-head">
				<Icon icon={peekRow.icon} width="16" />
				<span class="sheet-kind">{peekRow.kind} · {aside(peekRow) ?? day(peekRow.at)}</span>
				<span class="sheet-keys">Space closes · ↑ ↓ moves</span>
				<button
					type="button"
					class="open"
					onclick={() => {
						const url = peekRow.open;
						peeking = null;
						onOpen(url);
					}}>Open</button
				>
			</div>
			<div class="sheet-body">
				<h3>{p?.title ?? peekRow.title}</h3>
				{#if picture}
					<img class="sheet-picture" src={picture} alt="" />
				{:else}
					{#if p?.question}<p class="asked">{p.question}</p>{/if}
					{#if p?.text}
						{#each p.text.split('\n').filter(Boolean).slice(0, 8) as para}
							<p>{para}</p>
						{/each}
					{:else}
						<p class="none">
							{peekRow.status === 'pending' || peekRow.status === 'extracting'
								? 'Your server is still reading this.'
								: 'Open it to see what is inside.'}
						</p>
					{/if}
				{/if}
				{#if peekRow.gathered}
					<p class="because">Added by Virtues{peekRow.filedBecause ? `: ${peekRow.filedBecause}` : ''}.</p>
				{/if}
			</div>
		</div>
	</div>
{/if}

<style>
	.list {
		margin-top: 24px;
	}
	/* The kind pills, with search at their end. */
	.bar {
		display: flex;
		align-items: center;
		gap: 12px;
		margin-bottom: 8px;
	}
	.pills {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 4px;
		flex: 1 1 auto;
		min-width: 0;
	}
	.kind {
		height: 24px;
		padding: 0 12px;
		border: 0;
		border-radius: var(--radius-full);
		background: transparent;
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.kind:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}
	.kind[aria-selected='true'] {
		background: var(--fill-bg);
		color: var(--color-foreground);
	}
	/* Search is the app's search field, at a fixed width beside the pills.
	   In a narrow column it takes the row under them. */
	.search {
		display: flex;
		flex: 0 1 216px;
		min-width: 0;
	}
	.options,
	.bar :global(.popover-trigger) {
		display: inline-flex;
		flex: none;
	}
	.options.gone {
		visibility: hidden;
	}
	.add {
		display: inline-flex;
		flex: none;
		margin-left: -8px;
	}
	.menu {
		display: flex;
		flex-direction: column;
		min-width: 200px;
		padding: 4px;
	}
	.menu-gap {
		height: 4px;
	}
	@container (max-width: 560px) {
		.bar {
			flex-wrap: wrap;
		}
		.pills {
			flex-basis: 100%;
		}
		.search {
			flex: 1 1 160px;
		}
		/* Search has its own row here, so the hidden button gives its place back. */
		.options.gone {
			display: none;
		}
	}
	.empty {
		margin: 8px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}

	.rows {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	/* A line: the row's button, then Remove when it has one, then the date.
	   The line takes the hover, so the date is part of the row. */
	.rows li {
		position: relative;
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 0 -12px;
		padding-right: 12px;
		border-radius: var(--radius-md);
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.rows li:hover,
	.rows li:has(.row:focus-visible) {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	/* The row in the air dims where it stands, and comes back as it lands. */
	.rows li,
	.icons li {
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}
	.rows li.dragging,
	.icons li.dragging {
		opacity: 0.4;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 12px;
		flex: 1 1 auto;
		min-width: 0;
		height: 36px;
		padding: 0 12px;
		border: 0;
		border-radius: var(--radius-md);
		background: transparent;
		font: inherit;
		text-align: left;
		color: var(--color-foreground);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.rows .row {
		padding-right: 0;
	}
	.everywhere:hover,
	.everywhere:focus-visible {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.row :global(svg) {
		flex: none;
		color: var(--color-foreground-muted);
	}
	.t {
		display: flex;
		flex-direction: column;
		flex: 1 1 auto;
		min-width: 0;
	}
	.name,
	.srv .t {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-family: var(--font-body);
		font-size: var(--text-body);
		line-height: 24px;
	}
	/* A record that matched in its body shows the line it matched in. */
	.snip {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--text-small);
		line-height: 18px;
		color: var(--color-foreground-muted);
	}
	.rows li.snippet .row {
		align-items: flex-start;
		height: auto;
		padding-top: 4px;
		padding-bottom: 4px;
	}
	.rows li.snippet .row > :global(svg) {
		margin-top: 4px;
	}
	/* The star on a row your server filed; Remove waits until you point at the row. */
	.star {
		display: inline-flex;
		flex: none;
	}
	.remove {
		display: none;
		flex: none;
		font-size: var(--text-small);
	}
	.rows li:hover .remove,
	.rows li:focus-within .remove {
		display: inline-flex;
	}
	/* Records as a timeline: the date in the margin and one line down the
	   column with a ring at each record, as the day page's events have. */
	.timeline section + section {
		margin-top: 24px;
	}
	.when {
		/* Over the names: the date column, the line's column, the row's inset. */
		margin: 8px 0 4px 88px;
		font-family: var(--font-sans);
		font-weight: 400;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-muted);
	}
	.entries {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.entries li {
		display: flex;
		align-items: stretch;
	}
	.date {
		flex: 0 0 52px;
		padding-top: 8px;
		text-align: right;
		white-space: nowrap;
		font-size: var(--text-small);
		line-height: 24px;
		font-variant-numeric: tabular-nums;
		color: var(--color-foreground-muted);
	}
	/* The line runs through each ring, and stops at a group's first and last. */
	.rail {
		display: flex;
		flex: 0 0 24px;
		flex-direction: column;
		align-items: center;
	}
	.rail::before,
	.rail::after {
		content: '';
		width: 1px;
		background: var(--color-border);
	}
	.rail::before {
		flex: 0 0 16px;
	}
	.rail::after {
		flex: 1 1 auto;
	}
	.entries li:first-child .rail::before,
	.entries li:last-child .rail::after {
		background: transparent;
	}
	.dot {
		flex: none;
		width: 8px;
		height: 8px;
		box-sizing: border-box;
		border: 1.5px solid var(--color-foreground-subtle);
		border-radius: var(--radius-full);
	}
	.body {
		display: flex;
		align-items: flex-start;
		gap: 8px;
		flex: 1 1 auto;
		min-width: 0;
		padding-right: 12px;
		border-radius: var(--radius-md);
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.body:hover,
	.body:has(.row:focus-visible) {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.row.entry {
		align-items: flex-start;
		height: auto;
		padding: 8px 0 8px 12px;
	}
	.row.entry > :global(svg) {
		margin-top: 4px;
	}
	.entry .snip {
		line-height: 20px;
	}
	.body .remove {
		margin-top: 8px;
		line-height: 24px;
	}
	.body:hover .remove,
	.body:focus-within .remove {
		display: inline-flex;
	}
	/* The story: sections of prose, each under its heading and the dates of
	   the records it rests on. */
	.story section + section {
		margin-top: 32px;
	}
	.story section:first-child {
		margin-top: 12px;
	}
	.span {
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-muted);
	}
	.story-h {
		margin: 4px 0 0;
		font-family: var(--font-heading);
		font-weight: 400;
		font-size: var(--text-heading);
		line-height: 32px;
		color: var(--color-foreground);
	}
	.story-p {
		margin: 12px 0 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-lead);
		line-height: 28px;
		color: var(--color-foreground);
	}
	/* A sentence with records behind it takes a tint when pointed at, and
	   keeps it while its records are shown. */
	.sentence {
		border-radius: var(--radius-sm);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.sentence:hover,
	.sentence:focus-visible {
		background: color-mix(in srgb, var(--color-primary) 6%, transparent);
		transition-duration: var(--motion-hover-in);
	}
	.sentence.picked {
		background: color-mix(in srgb, var(--color-primary) 12%, transparent);
	}
	.sources {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
		margin: 8px 0 0;
	}
	.source {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		max-width: 100%;
		height: 28px;
		padding: 0 12px 0 8px;
		border: 0;
		border-radius: var(--radius-full);
		background: var(--fill-bg);
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.source:hover,
	.source:focus-visible {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.source :global(svg) {
		flex: none;
		color: var(--color-foreground-muted);
	}
	.source-name {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.source-day {
		flex: none;
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
	}
	.story-foot {
		margin: 32px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.sub {
		margin-left: 8px;
		font-family: var(--font-sans);
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
	.m {
		flex: none;
		min-width: 52px;
		text-align: right;
		font-size: var(--text-small);
		font-variant-numeric: tabular-nums;
		color: var(--color-foreground-muted);
	}
	mark {
		background: transparent;
		color: var(--color-primary);
		text-decoration: underline;
		text-decoration-thickness: 1.5px;
		text-underline-offset: 3px;
	}
	.retry {
		flex: none;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	.everywhere {
		width: calc(100% + 24px);
		margin: 8px -12px 0;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}

	/* A task your server suggests: an empty ring like a task's, its name in
	   muted ink, the mark, then Add and Not now. It leads the tasks. */
	.srv {
		display: flex;
		align-items: center;
		gap: 12px;
		height: 36px;
		margin: 0 -12px;
		padding: 0 12px;
	}
	.srv .t {
		display: block;
		color: var(--color-foreground-muted);
	}
	.ring {
		display: grid;
		place-items: center;
		flex: none;
		width: 16px;
		height: 16px;
	}
	.ring::before {
		content: '';
		width: 12px;
		height: 12px;
		box-sizing: border-box;
		border: 1.25px solid var(--color-foreground-muted);
		border-radius: var(--radius-full);
	}
	.by {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		flex: none;
		padding: 0;
		border: 0;
		background: transparent;
		font: inherit;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
		cursor: pointer;
	}
	.by:hover,
	.by[aria-expanded='true'] {
		color: var(--color-foreground);
	}
	/* Why a suggestion was made: its sentence, and the records it rests on. */
	.why {
		margin: 0 0 8px 28px;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.why p {
		margin: 0 0 4px;
	}
	.why ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.src {
		padding: 0;
		border: 0;
		background: transparent;
		font: inherit;
		text-align: left;
		color: var(--color-primary);
		cursor: pointer;
	}
	.src:hover,
	.src:focus-visible {
		text-decoration: underline;
		text-underline-offset: 3px;
	}
	.pill {
		display: inline-flex;
		align-items: center;
		flex: none;
		height: 24px;
		padding: 0 12px;
		border: 0;
		border-radius: var(--radius-full);
		background: color-mix(in srgb, var(--color-primary) 10%, transparent);
		font: inherit;
		font-size: var(--text-caption);
		color: var(--color-primary);
		cursor: pointer;
	}
	.pill:hover,
	.pill:focus-visible {
		background: color-mix(in srgb, var(--color-primary) 18%, transparent);
	}
	.pill.q {
		background: var(--fill-bg);
		color: var(--color-foreground-muted);
	}
	.pill.q:hover,
	.pill.q:focus-visible {
		color: var(--color-foreground);
	}
	/* In a narrow column the mark says it alone. */
	@container (max-width: 560px) {
		.by-words {
			display: none;
		}
	}

	/* Icons: each thing as it would sit in a folder on a desktop. */
	.icons {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(120px, 1fr));
		gap: 8px 4px;
		list-style: none;
		margin: 8px -12px 0;
		padding: 0;
	}
	.icons li {
		position: relative;
		min-width: 0;
	}
	.cell-star {
		position: absolute;
		top: 8px;
		right: 8px;
	}
	.cell {
		display: flex;
		flex-direction: column;
		align-items: center;
		width: 100%;
		padding: 12px 8px;
		border: 0;
		border-radius: var(--radius-lg);
		background: transparent;
		font: inherit;
		text-align: center;
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.cell:hover,
	.cell:focus-visible {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.art {
		display: grid;
		place-items: center;
		height: 64px;
	}
	.paper .leaf {
		fill: var(--color-page);
		stroke: color-mix(in srgb, var(--color-foreground) 28%, transparent);
		stroke-width: 1;
	}
	.paper .fold,
	.paper .lines {
		fill: none;
		stroke: color-mix(in srgb, var(--color-foreground) 28%, transparent);
		stroke-width: 1;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	.paper .lines {
		stroke: color-mix(in srgb, var(--color-foreground) 18%, transparent);
		stroke-width: 1.5;
	}
	.paper .ext {
		fill: var(--color-foreground-muted);
		font-family: var(--font-sans);
		font-size: 11px;
		letter-spacing: 0.04em;
	}
	.tile {
		display: grid;
		place-items: center;
		width: 56px;
		height: 56px;
		border-radius: var(--radius-xl);
		background: var(--fill-bg);
		color: var(--color-foreground-muted);
	}
	.picture {
		max-width: 80px;
		height: 60px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-sm);
		object-fit: cover;
	}
	.cap {
		display: -webkit-box;
		max-width: 100%;
		margin-top: 8px;
		overflow: hidden;
		overflow-wrap: anywhere;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		font-family: var(--font-body);
		font-size: var(--text-body);
		line-height: 20px;
		color: var(--color-foreground);
	}
	.cap2 {
		margin-top: 4px;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}

	/* The peek: the thing's first words on a sheet over the page. */
	.veil {
		position: fixed;
		inset: 0;
		z-index: 40;
		display: grid;
		place-items: center;
		padding: 24px;
		background: color-mix(in srgb, var(--color-page) 60%, transparent);
	}
	.sheet {
		width: min(640px, 100%);
		max-height: min(560px, 100%);
		display: flex;
		flex-direction: column;
		border-radius: var(--radius-xl);
		background: var(--color-surface);
		box-shadow: var(--shadow-float);
		overflow: hidden;
	}
	.sheet-head {
		display: flex;
		align-items: center;
		gap: 8px;
		min-height: 48px;
		padding: 0 12px 0 20px;
		border-bottom: 1px solid var(--color-border);
		color: var(--color-foreground-muted);
	}
	.sheet-kind {
		flex: 1 1 auto;
		font-size: var(--text-small);
		color: var(--color-foreground);
	}
	.sheet-keys {
		font-size: var(--text-caption);
	}
	.open {
		height: 28px;
		margin-left: 8px;
		padding: 0 12px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-md);
		background: transparent;
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground);
		cursor: pointer;
	}
	.open:hover {
		background: var(--hover-bg);
	}
	.sheet-body {
		padding: 24px 40px 32px;
		overflow-y: auto;
	}
	.sheet-body h3 {
		margin: 0 0 12px;
		font-family: var(--font-heading);
		font-weight: 400;
		font-size: var(--text-heading);
		line-height: 32px;
		color: var(--color-foreground);
	}
	.sheet-body p {
		margin: 0 0 12px;
		font-family: var(--font-body);
		font-size: var(--text-lead);
		line-height: 28px;
		color: var(--color-foreground);
	}
	.sheet-body .asked,
	.sheet-body .none {
		color: var(--color-foreground-muted);
	}
	.sheet-picture {
		max-width: 100%;
		border-radius: var(--radius-sm);
	}
	/* Why your server added it, under its words. */
	.sheet-body .because {
		margin: 16px 0 0;
		font-family: var(--font-sans);
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}

	/* Narrow (a phone, or one side of a split): rows take a thumb. */
	@container (max-width: 700px) {
		.row {
			height: 44px;
		}
		/* The server's sentence takes its own line, with its pills under it. */
		.srv {
			flex-wrap: wrap;
			height: auto;
			padding: 8px 12px;
			row-gap: 8px;
		}
		.srv .t {
			flex-basis: calc(100% - 28px);
			white-space: normal;
		}
		.icons {
			grid-template-columns: repeat(3, minmax(0, 1fr));
		}
		.sheet-keys {
			display: none;
		}
		.sheet-body {
			padding: 20px 20px 24px;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.row,
		.cell,
		.body,
		.sentence,
		.source,
		.rows li,
		.icons li {
			transition: none;
		}
	}
</style>
