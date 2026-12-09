<script lang="ts">
	/**
	 * New task: you write the task, and the dialog reads what it can from
	 * it. "Pick up dry cleaning tomorrow, low priority" becomes the title
	 * "Pick up dry cleaning", due tomorrow, low priority: the words read are
	 * grayed in the title, and each becomes a chip on the bottom line, which
	 * opens its picker. "tomorrow 5pm" is a planned time, a day alone the
	 * due day, "30 min" or "an hour" the duration (`readTask`).
	 *
	 * A moment after you stop typing, your server guesses what needs the
	 * meaning of the words: the project, the person it names and how long
	 * it takes (`POST /api/tasks/guess`, one lite-slot call). Each guess is
	 * an outline chip, kept unless you change or remove it. What you typed
	 * or picked always wins over a guess.
	 *
	 * Only a property with a value has a chip. The + button adds one you did
	 * not type: a date, duration, priority, project or link. A chip opened
	 * from the page you were on (its project) is there from the start.
	 *
	 * Several at once: text pasted with line breaks becomes a list, one task
	 * a line (`readLines`), shown under the text as rows (`NewTaskRows`).
	 * Each line is read and guessed as a title is, for up to the first
	 * `MAX_GUESSED` lines. Shift+Return adds a line; a row can be left out.
	 * The opener's home or one you picked goes to every task.
	 *
	 * Return adds the task and closes; the toast after it can undo. Closing
	 * keeps the draft. The next open picks it up again; once it is empty,
	 * the next open starts fresh with the opener's home.
	 */
	import { ApiError, guessTask, type TaskGuess, type TaskLink, type TaskPriority } from '$lib/api/client';
	import CreateDialog from '$lib/components/create/CreateDialog.svelte';
	import CreateChip from '$lib/components/create/CreateChip.svelte';
	import CreatePlus from '$lib/components/create/CreatePlus.svelte';
	import NewTaskRows, { type Row, type RowChip } from '$lib/components/tasks/NewTaskRows.svelte';
	import DuePicker from '$lib/components/tasks/DuePicker.svelte';
	import HomeMenu from '$lib/components/tasks/HomeMenu.svelte';
	import MenuItem from '$lib/components/MenuItem.svelte';
	import RefPicker from '$lib/components/RefPicker.svelte';
	import { newTaskDialog } from '$lib/stores/newTask.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { tasksStore } from '$lib/stores/tasks.svelte';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { dueLabel, taskWhen } from '$lib/tasks/due';
	import { DURATION_CHOICES, durationLabel } from '$lib/tasks/duration';
	import { PRIORITY_CHOICES, priorityLabel } from '$lib/tasks/priority';
	import { readLines, readTask, type TaskRead } from '$lib/tasks/read';
	import { homePatch, linkFromUrl, sameLink, subjectIcon, subjectName } from '$lib/tasks/homes';
	import { PROJECT_ICON } from '$lib/utils/iconHelpers';
	import { toast } from 'svelte-sonner';
	import { untrack } from 'svelte';

	type When = { due_on: string | null; planned_at: string | null };

	interface Draft {
		title: string;
		notes: string;
		home: TaskLink | null;
		/** The home came from the opener or your pick (No project included), so no guess replaces it. */
		homeSet: boolean;
		/** You removed the person your server guessed. */
		personOff: boolean;
		/** A picked day, `'none'` for No date picked over a typed one, or null to use what the title says. */
		due: When | 'none' | null;
		/** A picked duration in minutes, `'none'` over a typed one, or null to use what the title says. */
		minutes: number | 'none' | null;
		/** A picked priority, `'none'` over a typed one, or null to use what the title says. */
		priority: TaskPriority | 'none' | null;
		also: TaskLink[];
		/** In a list, the rows you left out, by key. */
		left: string[];
		/** In a list, the guesses you removed, as `key|kind`. */
		dropped: string[];
	}

	function blank(home: TaskLink | null): Draft {
		return {
			title: '',
			notes: '',
			home,
			homeSet: home !== null,
			personOff: false,
			due: null,
			minutes: null,
			priority: null,
			also: [],
			left: [],
			dropped: [],
		};
	}

	let draft = $state<Draft>(blank(null));
	let saving = $state(false);

	// On each open, an empty draft takes the opener's home; one with words
	// in it is kept. Only the opening is tracked, not the draft itself.
	$effect(() => {
		if (!newTaskDialog.isOpen) return;
		untrack(() => {
			if (!draft.title.trim() && !draft.notes.trim()) draft = blank(newTaskDialog.home);
		});
	});

	/** What the title says, less what you picked yourself. */
	const read = $derived(
		readTask(draft.title, { due: draft.due !== null, priority: draft.priority !== null, minutes: draft.minutes !== null }),
	);
	const due = $derived(draft.due === 'none' ? null : (draft.due ?? read.due));
	const priority = $derived(draft.priority === 'none' ? null : (draft.priority ?? read.priority));
	const title = $derived(read.title);

	// ── several at once ──────────────────────────────────────────────────
	const isList = $derived(draft.title.includes('\n'));
	const many = $derived(isList ? readLines(draft.title) : null);

	// ── guesses ──────────────────────────────────────────────────────────
	/** Lines past this many in a list are added without guesses. */
	const MAX_GUESSED = 12;
	/** Each answer by the words it was asked for, so a line is asked once however the list changes. */
	let guesses = $state<Record<string, TaskGuess>>({});
	/** Asked and not answered yet. */
	const asking = new Set<string>();
	/** The model did not answer for the text as it stands. */
	let guessFailed = $state(false);

	const worthGuessing = (text: string) => text.length >= 4 && /\p{L}/u.test(text);

	// Asked 700ms after typing stops: each title not asked before, the list's lines together.
	$effect(() => {
		const texts = (many ? many.lines.slice(0, MAX_GUESSED).map((l) => l.read.title) : [title]).filter(
			(t) => worthGuessing(t) && !(t in guesses) && !asking.has(t),
		);
		if (!newTaskDialog.isOpen || !texts.length) return;
		let stale = false;
		const timer = setTimeout(() => {
			for (const text of texts) {
				asking.add(text);
				guessTask(text)
					.then((got) => {
						guesses = { ...guesses, [text]: got };
						if (!stale) guessFailed = false;
					})
					.catch((e) => {
						// absent-ok: a server without the route (404) has no guesses, and the dialog works without them.
						if (!stale) guessFailed = !(e instanceof ApiError && e.status === 404);
					})
					.finally(() => asking.delete(text));
			}
		}, 700);
		return () => {
			stale = true;
			clearTimeout(timer);
		};
	});
	const got = $derived(guesses[title] ?? null);

	const guessedHome = $derived<TaskLink | null>(
		got?.project_id && projectStore.projects.some((p) => p.id === got.project_id) ? { kind: 'project', id: got.project_id } : null,
	);
	const home = $derived(draft.homeSet ? draft.home : guessedHome);
	const homeGuessed = $derived(!draft.homeSet && !!guessedHome);

	const minutes = $derived(draft.minutes === 'none' ? null : (draft.minutes ?? read.minutes ?? got?.minutes ?? null));
	const minutesGuessed = $derived(draft.minutes === null && !read.minutes && !!got?.minutes);

	const guessedPerson = $derived.by(() => {
		const link = got?.person_url ? linkFromUrl(got.person_url) : null;
		if (!link || draft.personOff || sameLink(link, home) || draft.also.some((l) => sameLink(l, link))) return null;
		return { link, name: got!.person_name ?? subjectName(link) };
	});

	const homeProject = $derived(home?.kind === 'project' ? projectStore.projects.find((p) => p.id === home!.id) : undefined);

	/** "Due tomorrow", "Due Friday"; a planned time reads as rows show it, "Tomorrow 5:00 PM". */
	function whenLabel(when: When): string {
		if (when.planned_at) return taskWhen(when);
		const day = dueLabel(when.due_on!, null);
		return `Due ${day === 'Today' || day === 'Tomorrow' ? day.toLowerCase() : day}`;
	}

	// ── the list's rows ──────────────────────────────────────────────────
	interface ListTask {
		/** The line's title and which of its kind it is: "Buy tape#0". */
		key: string;
		read: TaskRead;
		home: TaskLink | null;
		homeGuessed: boolean;
		minutes: number | null;
		minutesGuessed: boolean;
		person: { link: TaskLink; name: string } | null;
	}

	const listTasks = $derived.by<ListTask[]>(() => {
		if (!many) return [];
		const seen = new Map<string, number>();
		return many.lines.map(({ read }) => {
			const n = seen.get(read.title) ?? 0;
			seen.set(read.title, n + 1);
			const key = `${read.title}#${n}`;
			const g = guesses[read.title] ?? null;
			const off = (kind: RowChip['kind']) => draft.dropped.includes(`${key}|${kind}`);
			const guessedHome: TaskLink | null =
				!draft.homeSet && !off('home') && g?.project_id && projectStore.projects.some((p) => p.id === g.project_id)
					? { kind: 'project', id: g.project_id }
					: null;
			const home = draft.homeSet ? draft.home : guessedHome;
			const guessedMinutes = !read.minutes && !off('minutes') ? (g?.minutes ?? null) : null;
			const personLink = !off('person') && g?.person_url ? linkFromUrl(g.person_url) : null;
			const person = personLink && !sameLink(personLink, home) ? { link: personLink, name: g?.person_name ?? subjectName(personLink) } : null;
			return {
				key,
				read,
				home,
				homeGuessed: !!guessedHome,
				minutes: read.minutes ?? guessedMinutes,
				minutesGuessed: !!guessedMinutes,
				person,
			};
		});
	});
	const keptTasks = $derived(listTasks.filter((t) => !draft.left.includes(t.key)));

	function homeChip(link: TaskLink, guessed: boolean): RowChip {
		const project = link.kind === 'project' ? projectStore.projects.find((p) => p.id === link.id) : undefined;
		return {
			kind: 'home',
			icon: project ? project.icon || PROJECT_ICON : subjectIcon(link.kind),
			label: subjectName(link),
			color: project ? projectColor(project) : null,
			guessed,
		};
	}

	const rows = $derived<Row[]>(
		listTasks.map((t) => ({
			key: t.key,
			title: t.read.title,
			left: draft.left.includes(t.key),
			chips: [
				t.read.due ? { kind: 'when', icon: 'mynaui:calendar', label: whenLabel(t.read.due) } : null,
				t.home ? homeChip(t.home, t.homeGuessed) : null,
				t.read.priority ? { kind: 'priority', icon: 'mynaui:flag', label: priorityLabel(t.read.priority) } : null,
				t.minutes ? { kind: 'minutes', icon: 'mynaui:clock-circle', label: durationLabel(t.minutes), guessed: t.minutesGuessed } : null,
				t.person ? { kind: 'person', icon: subjectIcon('person'), label: t.person.name, guessed: true } : null,
			].filter((c): c is RowChip => c !== null),
		})),
	);

	function leave(key: string) {
		draft.left = draft.left.includes(key) ? draft.left.filter((k) => k !== key) : [...draft.left, key];
	}

	function dropGuess(key: string, kind: RowChip['kind']) {
		draft.dropped = [...draft.dropped, `${key}|${kind}`];
	}

	// ── chips, and the + that adds one ───────────────────────────────────
	type Prop = 'home' | 'due' | 'minutes' | 'priority';
	/** A property being added from +: its chip shows, open, until you pick or close it. */
	let adding = $state<Prop | null>(null);
	let homeOpen = $state(false);
	let dueOpen = $state(false);
	let minutesOpen = $state(false);
	let priorityOpen = $state(false);
	let plusOpen = $state(false);

	const isOpen = (p: Prop) => ({ home: homeOpen, due: dueOpen, minutes: minutesOpen, priority: priorityOpen })[p];

	// A chip added from + goes again when its picker closes with nothing picked.
	$effect(() => {
		if (adding && !isOpen(adding)) adding = null;
	});

	function add(p: Prop) {
		plusOpen = false;
		adding = p;
		if (p === 'home') homeOpen = true;
		else if (p === 'due') dueOpen = true;
		else if (p === 'minutes') minutesOpen = true;
		else priorityOpen = true;
	}

	const missing = $derived(
		[
			{ prop: 'due', label: 'Date', icon: 'mynaui:calendar', unset: !due },
			{ prop: 'minutes', label: 'Duration', icon: 'mynaui:clock-circle', unset: !minutes },
			{ prop: 'priority', label: 'Priority', icon: 'mynaui:flag', unset: !priority },
			{ prop: 'home', label: 'Project', icon: 'atlas:projects', unset: !home },
		].filter((m) => m.unset && adding !== m.prop) as { prop: Prop; label: string; icon: string }[],
	);

	function pickHome(link: TaskLink | null) {
		draft.home = link;
		draft.homeSet = true;
		draft.also = draft.also.filter((l) => !sameLink(l, link));
		homeOpen = false;
	}

	// ── searches (a person, place or org as home; anything as a link) ────
	let search = $state<{ for: 'home' | 'also'; at: { x: number; y: number } } | null>(null);
	let homeChipEl = $state<HTMLElement | null>(null);
	let plusEl = $state<HTMLElement | null>(null);

	/** Open a search under a chip, never at the pointer, so the keyboard gets it in the right place too. */
	function searchUnder(el: HTMLElement | null, kind: 'home' | 'also') {
		const r = el?.getBoundingClientRect();
		search = { for: kind, at: { x: r?.left ?? 0, y: (r?.bottom ?? 0) + 4 } };
	}

	function found(entity: { url: string }) {
		const kind = search?.for;
		search = null;
		const link = linkFromUrl(entity.url);
		if (!link) return;
		if (kind === 'home') pickHome(link);
		else if (!draft.also.some((l) => sameLink(l, link)) && !sameLink(link, home)) draft.also = [...draft.also, link];
	}

	// ── create ───────────────────────────────────────────────────────────
	async function create() {
		if (isList) return createMany();
		if (!title || saving) return;
		saving = true;
		const kept = $state.snapshot(draft) as Draft;
		const also = guessedPerson ? [...draft.also, guessedPerson.link] : draft.also;
		try {
			const made = await tasksStore.create({
				title,
				notes: draft.notes.trim() || null,
				due_on: due?.due_on ?? null,
				planned_at: due?.planned_at ?? null,
				duration_minutes: minutes,
				...(priority ? { priority } : {}),
				...homePatch(home),
				also_about: also,
			});
			const where = [home ? subjectName(home) : null, due ? whenLabel(due).replace(/^Due/, 'due') : null]
				.filter(Boolean)
				.join(', ');
			toast(where ? `Added ${made.title} · ${where}` : `Added ${made.title}`, {
				action: { label: 'Undo', onClick: () => undo([made.id], kept) },
			});
			draft = blank(null);
			newTaskDialog.close();
		} catch (e) {
			toast.error("Your server couldn't add that task", {
				description: e instanceof Error ? e.message : 'Try again',
			});
		} finally {
			saving = false;
		}
	}

	/** Each kept line as its own task, one after another. One that fails stays in the dialog to try again. */
	async function createMany() {
		if (!keptTasks.length || saving) return;
		saving = true;
		const kept = $state.snapshot(draft) as Draft;
		const made: { id: string; key: string }[] = [];
		const failed: string[] = [];
		for (const t of keptTasks) {
			try {
				const task = await tasksStore.create({
					title: t.read.title,
					notes: null,
					due_on: t.read.due?.due_on ?? null,
					planned_at: t.read.due?.planned_at ?? null,
					duration_minutes: t.minutes,
					...(t.read.priority ? { priority: t.read.priority } : {}),
					...homePatch(t.home),
					also_about: t.person ? [t.person.link] : [],
				});
				made.push({ id: task.id, key: t.key });
			} catch (e) {
				console.error('[NewTaskDialog] adding a task from the list failed:', e);
				failed.push(t.read.title);
			}
		}
		saving = false;
		const ids = made.map((m) => m.id);
		if (made.length) {
			toast(`Added ${made.length} ${made.length === 1 ? 'task' : 'tasks'}`, { action: { label: 'Undo', onClick: () => undo(ids, kept) } });
		}
		if (failed.length) {
			// What was added is left out of the list, so trying again adds only the rest.
			draft.left = [...draft.left, ...made.map((m) => m.key)];
			toast.error(failed.length === 1 ? `Your server couldn't add "${failed[0]}"` : `Your server couldn't add ${failed.length} of the tasks`, {
				description: 'They are still in New task. Try again',
			});
			return;
		}
		draft = blank(null);
		newTaskDialog.close();
	}

	/** Take the tasks back and reopen the dialog with what you wrote. */
	async function undo(ids: string[], kept: Draft) {
		try {
			for (const id of ids) await tasksStore.remove(id);
			draft = kept;
			newTaskDialog.open({ home: kept.homeSet ? kept.home : null });
		} catch (e) {
			toast.error("Your server couldn't undo that", { description: e instanceof Error ? e.message : 'Try again' });
		}
	}
</script>

<CreateDialog
	open={newTaskDialog.isOpen}
	onClose={() => newTaskDialog.close()}
	label="New task"
	bind:title={draft.title}
	titlePlaceholder="What needs doing?"
	marks={many ? many.marks : read.marks}
	pasteLines
	bind:body={draft.notes}
	bodyPlaceholder="Add a description"
	canCreate={isList ? keptTasks.length > 0 : !!title}
	{saving}
	note={guessFailed ? "Your server's model didn't answer, so only the words you typed exactly were read." : null}
	createLabel={isList ? `Add ${keptTasks.length} ${keptTasks.length === 1 ? 'task' : 'tasks'}` : 'Add task'}
	createText={isList ? `Add ${keptTasks.length}` : null}
	onCreate={create}
>
	{#snippet list()}
		<NewTaskRows {rows} onLeave={leave} onDropGuess={dropGuess} />
	{/snippet}

	{#snippet chips()}
		{#if !isList}
			{#if due || adding === 'due'}
				<CreateChip
					bind:open={dueOpen}
					icon="mynaui:calendar"
					label={due ? whenLabel(due) : 'Date'}
					quiet={!due}
					surface={false}
				>
					{#snippet menu({ close })}
						<DuePicker
							due_on={due?.due_on ?? null}
							planned_at={due?.planned_at ?? null}
							onPick={(patch) => {
								const next = { due_on: due?.due_on ?? null, planned_at: due?.planned_at ?? null, ...patch };
								// No date wins over a date typed in the title.
								draft.due = next.due_on || next.planned_at ? next : 'none';
								close();
							}}
						/>
					{/snippet}
				</CreateChip>
			{/if}

			{#if home || adding === 'home'}
				<span class="chip-anchor" bind:this={homeChipEl}>
					<CreateChip
						bind:open={homeOpen}
						icon={homeProject ? homeProject.icon || PROJECT_ICON : home ? subjectIcon(home.kind) : 'atlas:projects'}
						color={homeProject ? projectColor(homeProject) : null}
						label={home ? subjectName(home) : 'Project'}
						quiet={!home}
						guessed={homeGuessed}
					>
						{#snippet menu()}
							<HomeMenu
								value={home}
								onPick={pickHome}
								onSearch={() => {
									homeOpen = false;
									searchUnder(homeChipEl, 'home');
								}}
							/>
						{/snippet}
					</CreateChip>
				</span>
			{/if}

			{#if priority || adding === 'priority'}
				<CreateChip bind:open={priorityOpen} icon="mynaui:flag" label={priority ? priorityLabel(priority) : 'Priority'} quiet={!priority}>
					{#snippet menu({ close })}
						{#each PRIORITY_CHOICES as choice (choice)}
							<MenuItem
								role="menuitemradio"
								checked={priority === choice}
								label={priorityLabel(choice)}
								onclick={() => {
									draft.priority = choice;
									close();
								}}
							/>
						{/each}
						{#if priority}
							<MenuItem
								label="No priority"
								onclick={() => {
									// No priority wins over one typed in the title.
									draft.priority = 'none';
									close();
								}}
							/>
						{/if}
					{/snippet}
				</CreateChip>
			{/if}

			{#if minutes || adding === 'minutes'}
				<CreateChip
					bind:open={minutesOpen}
					icon="mynaui:clock-circle"
					label={minutes ? durationLabel(minutes) : 'Duration'}
					quiet={!minutes}
					guessed={minutesGuessed}
				>
					{#snippet menu({ close })}
						{#each DURATION_CHOICES as choice (choice)}
							<MenuItem
								role="menuitemradio"
								checked={minutes === choice}
								label={durationLabel(choice)}
								onclick={() => {
									draft.minutes = choice;
									close();
								}}
							/>
						{/each}
						{#if minutes}
							<MenuItem
								label="No duration"
								onclick={() => {
									draft.minutes = 'none';
									close();
								}}
							/>
						{/if}
					{/snippet}
				</CreateChip>
			{/if}

			{#if guessedPerson}
				<CreateChip icon={subjectIcon('person')} label={guessedPerson.name} guessed>
					{#snippet menu({ close })}
						<MenuItem
							role="menuitemcheckbox"
							icon={subjectIcon('person')}
							checked
							label={`Linked to ${guessedPerson.name}`}
							onclick={() => {
								draft.personOff = true;
								close();
							}}
						/>
					{/snippet}
				</CreateChip>
			{/if}

			{#if draft.also.length}
				<CreateChip icon="mynaui:link" label={`Linked to ${draft.also.map((l) => subjectName(l)).join(', ')}`}>
					{#snippet menu({ close })}
						{#each draft.also as link (link.kind + link.id)}
							<MenuItem
								role="menuitemcheckbox"
								icon={subjectIcon(link.kind)}
								checked
								label={subjectName(link)}
								onclick={() => (draft.also = draft.also.filter((l) => !sameLink(l, link)))}
							/>
						{/each}
						<MenuItem
							icon="mynaui:plus"
							label="Add…"
							onclick={() => {
								close();
								searchUnder(plusEl, 'also');
							}}
						/>
					{/snippet}
				</CreateChip>
			{/if}

			<CreatePlus label="Add a date, duration, priority, project or link" bind:open={plusOpen} bind:anchor={plusEl}>
				{#snippet items({ close })}
					{#each missing as m (m.prop)}
						<MenuItem icon={m.icon} label={m.label} onclick={() => add(m.prop)} />
					{/each}
					<MenuItem
						icon="mynaui:link"
						label="Link"
						onclick={() => {
							close();
							searchUnder(plusEl, 'also');
						}}
					/>
				{/snippet}
			</CreatePlus>

		{/if}

		<!-- Inside the dialog, so it stacks over it as the chips' pickers do. -->
		{#if search}
			<RefPicker
				mode="single"
				position={search.at}
				placeholder={search.for === 'home' ? 'Find a person, place or organization…' : 'Find a project, person, place, organization or object…'}
				filter={(e) => {
					const link = linkFromUrl(e.url);
					if (!link) return false;
					return search?.for === 'home' ? link.kind === 'person' || link.kind === 'place' || link.kind === 'org' : true;
				}}
				onSelect={found}
				onClose={() => (search = null)}
			/>
		{/if}
	{/snippet}
</CreateDialog>

<style>
	.chip-anchor {
		display: inline-flex;
	}
</style>
