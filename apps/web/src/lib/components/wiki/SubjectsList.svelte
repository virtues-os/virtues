<!--
	SubjectsList: the people, places, organizations or objects beside a wiki
	page, A to Z by name, in the same rows as DaysList beside a day. A person
	has their picture or initials before the name. A quiet word at the end
	says what kind of person, place or organization it is, where your server
	knows. An object with no page written yet is quieter. While the veil is
	on, every name is blurred until you point at it.

	With `query` set the rows narrow to the names that have its words, the
	ones that start with them first. ↑ and ↓ move to the row above or below
	and open it.
-->
<script lang="ts">
	import { tick } from "svelte";
	import ListRow from "./ListRow.svelte";
	import PersonPicture from "./PersonPicture.svelte";
	import { glide } from "$lib/actions/glide";
	import { listOrganizations, listPeople, listPlaces, listThings } from "$lib/wiki/api";
	import { byName, kindLabel, matchName, mentions, subjectDetail, tellApart, type SubjectKind, type SubjectRow } from "$lib/wiki/subjectsList";
	import { veil } from "$lib/stores/veil.svelte";

	interface Props {
		kind: SubjectKind;
		/** The id of the subject whose page is beside the list, if it is one of these. */
		current: string | null;
		/** What you are searching for; empty while you are not. */
		query?: string;
		/** `step` is a move with the arrow keys, which takes the place of the page in Back. */
		onOpen: (id: string, step?: boolean) => void;
	}

	let { kind, current, query = "", onOpen }: Props = $props();

	let all = $state<SubjectRow[] | null>(null);
	let failed = $state(false);
	let body = $state<HTMLElement | null>(null);

	// Rows that share a name end in what tells them apart (`tellApart`): a
	// place's address, then its category, then how often it is mentioned.
	async function load(k: SubjectKind): Promise<SubjectRow[]> {
		switch (k) {
			case "person":
				return tellApart(
					(await listPeople()).map((p) => {
						const detail = subjectDetail(p.relationship_category, p.name);
						return { id: p.id, name: p.name, detail, picture: p.picture, page: true, alts: [detail, mentions(p.ref_count)] };
					}),
				);
			case "place":
				return tellApart(
					(await listPlaces()).map((p) => {
						const detail = subjectDetail(p.category, p.name);
						return { id: p.id, name: p.name, detail, picture: null, page: true, alts: [p.address?.trim() || null, detail, mentions(p.ref_count)] };
					}),
				);
			case "org":
				return tellApart(
					(await listOrganizations()).map((o) => {
						const detail = subjectDetail(o.organization_type, o.name);
						return { id: o.id, name: o.name, detail, picture: null, page: true, alts: [detail, subjectDetail(o.relationship_type, o.name), mentions(o.ref_count)] };
					}),
				);
			case "object":
				return tellApart(
					(await listThings()).map((t) => ({ id: t.id, name: t.title, detail: null, picture: null, page: t.has_article, alts: [t.summary?.trim() || null] })),
				);
		}
	}

	let attempt = $state(0);
	/** The list has taken long enough to load that a blank pane needs a word. */
	let slow = $state(false);
	$effect(() => {
		const k = kind;
		void attempt;
		let stale = false;
		all = null;
		failed = false;
		slow = false;
		const timer = setTimeout(() => (slow = true), 400);
		load(k)
			.then(async (rows) => {
				clearTimeout(timer);
				if (stale) return;
				all = byName(rows);
				await tick();
				reveal("center");
			})
			.catch((e) => {
				clearTimeout(timer);
				console.error(`Failed to load your ${kindLabel(k).toLowerCase()}:`, e);
				if (!stale) failed = true;
			});
		return () => {
			stale = true;
			clearTimeout(timer);
		};
	});

	const q = $derived(query.trim());
	const shown = $derived(all ? (q ? matchName(all, q) : all) : []);

	// The open subject stays in view.
	$effect(() => {
		current;
		void tick().then(() => reveal("nearest"));
	});

	/** Scroll the open subject into the list's view. Only the list scrolls. */
	function reveal(how: "center" | "nearest") {
		if (!body || !current || q) return;
		const row = body.querySelector<HTMLElement>(`[data-row="${current}"]`);
		if (!row) return;
		const top = row.offsetTop;
		const h = row.offsetHeight;
		if (how === "center") body.scrollTop = top - (body.clientHeight - h) / 2;
		else if (top < body.scrollTop) body.scrollTop = top - 8;
		else if (top + h > body.scrollTop + body.clientHeight) body.scrollTop = top + h - body.clientHeight + 8;
	}

	/** Return in the search field: the first name found. */
	export function submit() {
		if (shown[0]) onOpen(shown[0].id);
	}

	function keydown(e: KeyboardEvent) {
		if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
		if (e.metaKey || e.ctrlKey || e.altKey) return;
		if (shown.length === 0) return;
		e.preventDefault();
		const at = current ? shown.findIndex((r) => r.id === current) : -1;
		const next = shown[Math.max(0, Math.min(shown.length - 1, at < 0 ? 0 : at + (e.key === "ArrowDown" ? 1 : -1)))];
		if (next && next.id !== current) {
			onOpen(next.id, true);
			void tick().then(() => body?.querySelector<HTMLElement>(`[data-row="${next.id}"]`)?.focus({ preventScroll: true }));
		}
	}
</script>

{#if q && all}
	<p class="note" role="status">
		{#if shown.length === 0}No name has “{q}”{:else if shown.length === 1}1 name has “{q}”{:else}{shown.length} names have “{q}”{/if}
	</p>
{/if}

<!-- The rows are buttons; the arrow keys reach this from whichever one has focus. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="body" bind:this={body} onkeydown={keydown} use:glide={{ rows: ".trow", skip: (row) => row.classList.contains("on") }}>
	{#each shown as row (row.id)}
		{#if kind === "person"}
			<ListRow id={row.id} on={row.id === current} detail={row.detail} veiled={veil.hiding} onclick={() => onOpen(row.id)}>
				{#snippet leading()}<PersonPicture name={row.name} picture={row.picture} size={20} />{/snippet}
				{row.name}
			</ListRow>
		{:else}
			<ListRow id={row.id} on={row.id === current} tone={row.page ? null : "quiet"} detail={row.detail} veiled={veil.hiding} onclick={() => onOpen(row.id)}>
				{row.name}
			</ListRow>
		{/if}
	{/each}
	{#if failed}
		<p class="note">
			Your server couldn't load your {kindLabel(kind).toLowerCase()}.
			<button type="button" class="retry" onclick={() => attempt++}>Try again</button>
		</p>
	{:else if all === null && slow}
		<p class="note" role="status">Loading your {kindLabel(kind).toLowerCase()}…</p>
	{:else if all && all.length === 0}
		<p class="note">No {kindLabel(kind).toLowerCase()} yet. Your server adds them as it reads your records.</p>
	{/if}
</div>

<style>
	.body {
		position: relative;
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		scrollbar-width: none;
		padding: 4px 8px 24px;
		/* The last rows fade under the pane's foot. */
		-webkit-mask-image: linear-gradient(black calc(100% - 24px), transparent);
		mask-image: linear-gradient(black calc(100% - 24px), transparent);
	}
	.note {
		margin: 0;
		padding: 4px 20px 8px;
		font-size: var(--text-caption);
		line-height: 18px;
		color: var(--color-foreground-muted);
	}
	.retry {
		border: 0;
		padding: 0;
		background: none;
		font: inherit;
		color: var(--color-foreground);
		text-decoration: underline;
		cursor: pointer;
	}
</style>
