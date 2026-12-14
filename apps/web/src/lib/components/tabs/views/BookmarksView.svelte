<!--
	BookmarksView.svelte

	The Bookmarks room: everything you saved, from every door.

	People come here to find one thing they remember, to recognize things by
	sight while scrolling, and to open the original. So search is the widest
	control, every card shows the saved thing itself (lib/bookmarks/shape.ts),
	and saves are grouped by when you saved them: people remember a save by
	when, and the groups do the work pages of 25 used to.

	Wall and List show the same saves in the same groups. The List is for
	scanning, one line per save with no pictures. The Wall places each
	card in the shortest column, left to right, so date order holds across a
	row. More load as you scroll.

	The filters are the doors a save came through, with no counts on them:
	design.md bans counts, because someone in recovery sees every page.

	On the phone the header is the title and a Save a link button, which
	opens a sheet with the address field. Search and the Wall/List toggle
	share one row, the toggle as two icons. The filters stay on one row that
	scrolls sideways, the time headers stick to the top while you scroll,
	and List rows are Storage's Recently added rows: a picture, two lines
	and the day on the right.
-->

<script lang="ts">
	import { Button, Page, EmptyState, LoadingState } from '$lib';
	import Chip from '$lib/components/Chip.svelte';
	import SearchField from '$lib/components/SearchField.svelte';
	import PageHeading from '$lib/components/PageHeading.svelte';
	import Segmented from '$lib/components/Segmented.svelte';
	import BookmarkCard from '$lib/components/bookmarks/BookmarkCard.svelte';
	import BottomSheet from '$lib/components/mobile/BottomSheet.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import { mobileLayout } from '$lib/stores/mobileLayout.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { getAssistantProfile, updateUiPreferences } from '$lib/api/client';
	import {
		getBookmarksPage,
		saveBookmark,
		type BookmarkApi,
		type BookmarkDoor,
	} from '$lib/bookmarks/api';
	import {
		DOOR_FILTERS,
		dayLabel,
		estimateHeight,
		footerOf,
		groupBySave,
		intoColumns,
		rowOf,
		shapeOf,
	} from '$lib/bookmarks/shape';

	let { active: _active }: { tab?: unknown; active?: boolean } = $props();

	const PAGE_SIZE = 40;
	const GAP = 16;

	type View = 'wall' | 'list';
	const VIEWS: readonly { value: View; label: string; icon?: string }[] = [
		{ value: 'wall', label: 'Wall' },
		{ value: 'list', label: 'List' },
	];
	const ICON_VIEWS: readonly { value: View; label: string; icon?: string }[] = [
		{ value: 'wall', label: 'Wall', icon: 'mynaui:grid' },
		{ value: 'list', label: 'List', icon: 'mynaui:list' },
	];

	const phone = $derived(mobileLayout.isMobile);
	/** The phone's Save a link sheet. */
	let saveOpen = $state(false);

	let view = $state<View>('wall');
	let door = $state<BookmarkDoor | null>(null);
	let search = $state('');
	let query = $state('');

	let items = $state<BookmarkApi[]>([]);
	let total = $state(0);
	let loading = $state(true);
	let loadingMore = $state(false);
	let error = $state<string | null>(null);
	const hasMore = $derived(items.length < total);

	let url = $state('');
	let saving = $state(false);
	let saveError = $state<string | null>(null);

	let width = $state(0);
	const columns = $derived(width >= 1240 ? 4 : width >= 900 ? 3 : width >= 560 ? 2 : 1);
	const columnWidth = $derived(width ? (width - GAP * (columns - 1)) / columns : 320);
	const groups = $derived(groupBySave(items));

	// Wall or List is remembered per person, on the profile.
	$effect(() => {
		getAssistantProfile<{ ui_preferences?: Record<string, unknown> }>()
			.then((p) => {
				const saved = p?.ui_preferences?.bookmarks_view;
				if (saved === 'wall' || saved === 'list') view = saved;
			})
			// Unreadable: the Wall, which is the default anyway.
			.catch(() => {});
	});

	function pickView(next: View) {
		view = next;
		updateUiPreferences({ bookmarks_view: next }).catch(() => {});
	}

	// Typing settles for a moment before the server is asked.
	$effect(() => {
		const next = search.trim();
		const t = setTimeout(() => (query = next), 250);
		return () => clearTimeout(t);
	});

	// A new search or filter starts the list again. A response that arrives
	// after a newer request was sent is dropped.
	let generation = 0;
	$effect(() => {
		void query;
		void door;
		load(true);
	});

	async function load(reset: boolean) {
		const mine = reset ? ++generation : generation;
		if (reset) {
			loading = true;
			error = null;
		} else {
			loadingMore = true;
		}
		try {
			const page = await getBookmarksPage({
				offset: reset ? 0 : items.length,
				limit: PAGE_SIZE,
				search: query || undefined,
				door: door ?? undefined,
			});
			if (mine !== generation) return;
			// Offsets shift when a save arrives mid-scroll, so a page can repeat
			// a row already shown. Each row appears once.
			const have = new Set(reset ? [] : items.map((b) => b.id));
			const fresh = page.items.filter((b) => !have.has(b.id));
			items = reset ? page.items : [...items, ...fresh];
			total = page.total;
		} catch (e) {
			if (mine !== generation) return;
			error = e instanceof Error ? e.message : "Your server couldn't list your bookmarks. Try again.";
		} finally {
			if (mine === generation) {
				loading = false;
				loadingMore = false;
			}
		}
	}

	// Load the next page when the end of the list comes into view.
	function moreOnScroll(node: HTMLElement) {
		const io = new IntersectionObserver(
			(entries) => {
				if (entries.some((e) => e.isIntersecting) && hasMore && !loading && !loadingMore && !error) {
					load(false);
				}
			},
			{ rootMargin: '600px 0px' }
		);
		io.observe(node);
		return { destroy: () => io.disconnect() };
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		const candidate = url.trim();
		if (!candidate || saving) return;
		saving = true;
		saveError = null;
		try {
			// Accept a bare host the way a browser bar does.
			const withScheme = /^https?:\/\//i.test(candidate) ? candidate : `https://${candidate}`;
			await saveBookmark({ url: withScheme });
			url = '';
			saveOpen = false;
			load(true);
		} catch (err) {
			saveError = err instanceof Error ? err.message : "Your server couldn't save that link. Try again.";
		} finally {
			saving = false;
		}
	}

	const routeOf = (b: BookmarkApi) => `/bookmark/${b.id}`;

	/** A plain click opens the bookmark in a tab here; a modified click is the browser's. */
	function open(b: BookmarkApi, e: MouseEvent) {
		if (e.metaKey || e.ctrlKey || e.shiftKey || e.button !== 0) return;
		e.preventDefault();
		windowShellStore.open(routeOf(b));
	}

	/** A List row's picture on the phone: the saved picture, the author's, or the site's icon. */
	function thumbOf(b: BookmarkApi): string | null {
		const s = shapeOf(b);
		return s.picture ?? s.authorPicture ?? s.icon;
	}

	let failedThumbs = $state(new Set<string>());
	function thumbFailed(id: string) {
		failedThumbs = new Set(failedThumbs).add(id);
	}
</script>

{#snippet saveRow()}
	<form class="save-row" onsubmit={save}>
		<input
			class="save-input"
			type="text"
			bind:value={url}
			placeholder="Save a link…"
			aria-label="Link to save"
			disabled={saving}
		/>
		<Button variant="secondary" type="submit" loading={saving} disabled={!url.trim()}>Save</Button>
	</form>
{/snippet}
{#snippet saveButton()}
	<Button
		variant="secondary"
		onclick={() => {
			saveError = null;
			saveOpen = true;
		}}
	>
		<Icon icon="mynaui:plus" width={16} />
		Save a link
	</Button>
{/snippet}
{#snippet heading()}
	<!-- The page keeps its own title on the desktop too, as Projects does. -->
	{#if phone}
		<PageHeading title="Bookmarks" actions={saveButton} />
	{:else}
		<PageHeading
			title="Bookmarks"
			description="Everything you saved, from every app you connected."
			actions={saveRow}
		/>
	{/if}
{/snippet}

<Page title="Bookmarks" maxWidth="full" {heading}>

	{#if saveError && !phone}
		<p class="save-error" role="alert">{saveError}</p>
	{/if}

	<div class="controls" class:phone>
		<div class="search">
			<SearchField bind:value={search} placeholder={phone ? 'What do you remember?' : 'Search by what you remember'} />
		</div>
		<Segmented label="View" value={view} options={phone ? ICON_VIEWS : VIEWS} onchange={pickView} />
	</div>
	<div class="doors" class:phone role="group" aria-label="Where it came from">
		{#each DOOR_FILTERS as f (f.label)}
			<Chip selected={door === f.door} onclick={() => (door = f.door)}>{f.label}</Chip>
		{/each}
	</div>

	<div class="shelf" bind:clientWidth={width}>
		{#if loading}
			<LoadingState message="Opening your bookmarks…" />
		{:else if error}
			<EmptyState icon="mynaui:danger-circle" message={error}>
				{#snippet actions()}<Button variant="secondary" onclick={() => load(true)}>Try again</Button>{/snippet}
			</EmptyState>
		{:else if items.length === 0}
			<EmptyState
				icon="mynaui:bookmark"
				message={query
					? `Nothing you saved matches "${query}". Try a word from the page, the post or your note.`
					: door
						? 'Nothing has come through this door yet.'
						: 'Nothing saved yet. Paste a link above, or connect a browser in Sources.'}
			/>
		{:else}
			{#each groups as group, gi (group.label + gi)}
				<section class="group">
					<h2 class="group-title" class:phone>{group.label}</h2>
					{#if view === 'wall'}
						<div class="wall" style:--columns={columns}>
							{#each intoColumns(group.items, columns, (b) => estimateHeight(b, columnWidth)) as column, ci (ci)}
								<div class="column">
									{#each column as b (b.id)}
										<BookmarkCard bookmark={b} href={routeOf(b)} onopen={(e) => open(b, e)} />
									{/each}
								</div>
							{/each}
						</div>
					{:else if phone}
						<ul class="list">
							{#each group.items as b (b.id)}
								{@const r = rowOf(b)}
								{@const thumb = failedThumbs.has(b.id) ? null : thumbOf(b)}
								<li>
									<a class="item" href={routeOf(b)} onclick={(e) => open(b, e)}>
										<span class="thumb" class:picture={!!thumb}>
											{#if thumb}
												<img src={thumb} alt="" loading="lazy" onerror={() => thumbFailed(b.id)} />
											{:else}
												<Icon icon="mynaui:bookmark" width={18} />
											{/if}
										</span>
										<span class="item-text">
											<span class="item-name">{r.title}</span>
											{#if r.meta}<span class="item-where">{r.meta}</span>{/if}
										</span>
										<span class="item-when">{dayLabel(b.saved_at)}</span>
									</a>
								</li>
							{/each}
						</ul>
					{:else}
						<ul class="list">
							{#each group.items as b (b.id)}
								{@const s = shapeOf(b)}
								<li>
									<a class="row" href={routeOf(b)} onclick={(e) => open(b, e)}>
										<span class="row-main">
											<span class="row-title" class:serif={s.kind !== 'address'}>{s.headline ?? 'Saved picture'}</span>
											<span class="row-meta">{[s.handle ?? s.site, s.kept].filter(Boolean).join(' · ')}</span>
										</span>
										<span class="row-foot">{footerOf(b)}</span>
									</a>
								</li>
							{/each}
						</ul>
					{/if}
				</section>
			{/each}
			{#if hasMore}
				<div class="more" use:moreOnScroll>
					{#if loadingMore}<LoadingState />{/if}
				</div>
			{/if}
		{/if}
	</div>
</Page>

{#if saveOpen}
	<BottomSheet label="Save a link" onClose={() => (saveOpen = false)}>
		<form class="save-sheet" onsubmit={save}>
			<h2 class="save-sheet-title">Save a link</h2>
			<!-- svelte-ignore a11y_autofocus -->
			<input
				class="save-input"
				type="text"
				inputmode="url"
				autocapitalize="off"
				autocomplete="off"
				bind:value={url}
				placeholder="Paste or type an address"
				aria-label="Link to save"
				disabled={saving}
				autofocus
			/>
			{#if saveError}<p class="save-error" role="alert">{saveError}</p>{/if}
			<div class="save-sheet-actions">
				<Button variant="ghost" type="button" onclick={() => (saveOpen = false)} disabled={saving}>Cancel</Button>
				<Button type="submit" loading={saving} disabled={!url.trim()}>Save</Button>
			</div>
		</form>
	</BottomSheet>
{/if}

<style>
	.save-row {
		display: flex;
		gap: 8px;
	}

	.save-input {
		width: 200px;
		height: var(--control-h);
		box-sizing: border-box;
		padding: 0 12px;
		font: inherit;
		font-size: var(--text-label);
		color: var(--color-foreground);
		background: var(--color-surface);
		border: 1px solid var(--color-border-field);
		border-radius: var(--radius-lg);
	}

	.save-input::placeholder {
		color: var(--color-foreground-subtle);
	}

	.save-error {
		margin: 0 0 12px;
		font-size: var(--text-small);
		color: var(--color-error);
	}

	.controls {
		display: flex;
		align-items: center;
		gap: 16px;
	}

	.search {
		flex: 1;
		max-width: 640px;
	}

	.controls > :global(:last-child) {
		margin-left: auto;
	}

	.doors {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
		margin-top: 16px;
	}

	.shelf {
		margin-top: 8px;
	}

	.group-title {
		margin: 32px 0 16px;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-heading);
		color: var(--color-foreground);
	}

	.wall {
		display: grid;
		grid-template-columns: repeat(var(--columns), minmax(0, 1fr));
		gap: 16px;
		align-items: start;
	}

	.column {
		display: flex;
		flex-direction: column;
		gap: 16px;
		min-width: 0;
	}

	.list {
		margin: 0;
		padding: 0;
		list-style: none;
	}

	.row {
		display: flex;
		align-items: center;
		gap: 12px;
		min-height: 52px;
		padding: 4px 8px;
		border-radius: var(--radius-md);
		color: var(--color-foreground);
		text-decoration: none;
	}

	.row:hover {
		background: var(--hover-bg);
	}

	.row-main {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}

	.row-title {
		font-size: var(--text-label);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.row-title.serif {
		font-family: var(--font-serif-ui);
		font-size: var(--text-body);
	}

	.row-meta,
	.row-foot {
		font-size: var(--text-small);
		color: var(--color-foreground-subtle);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.more {
		min-height: 48px;
	}

	/* ── The phone ── */
	.controls.phone {
		gap: 8px;
	}

	.controls.phone .search {
		max-width: none;
	}

	/* One row that scrolls sideways, out to the screen's edges, so the
	   filters never push the bookmarks down. 20px is Page's phone gutter. */
	.doors.phone {
		flex-wrap: nowrap;
		overflow-x: auto;
		margin: 12px -20px 0;
		padding: 0 20px;
		scrollbar-width: none;
	}

	.doors.phone::-webkit-scrollbar {
		display: none;
	}

	.doors.phone > :global(*) {
		flex: none;
	}

	/* The week or month stays in view while you scroll, at the foot of the
	   shell's floating bar. The view starts 20px above that foot
	   (MobileShell, `.view.under-bar`). */
	.group-title.phone {
		position: sticky;
		top: 20px;
		z-index: 1;
		margin: 24px -20px 8px;
		padding: 8px 20px;
		background: var(--color-page);
	}

	/* Storage's Recently added row (StorageFront.svelte), on the 8pt grid. */
	.item {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 12px 0;
		border-bottom: 1px solid var(--color-border-subtle);
		color: var(--color-foreground);
		text-decoration: none;
		-webkit-tap-highlight-color: transparent;
	}

	.item:active .item-name {
		color: var(--color-foreground-muted);
	}

	.thumb {
		display: flex;
		align-items: center;
		justify-content: center;
		width: 44px;
		height: 44px;
		flex: none;
		border-radius: var(--radius-md);
		overflow: hidden;
		background: var(--color-background-hover);
		color: var(--color-foreground-muted);
	}

	.thumb.picture {
		border: 1px solid var(--color-border);
		background: var(--color-surface);
	}

	.thumb img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}

	.item-text {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}

	.item-name {
		font-size: 0.9375rem;
		line-height: 1.3;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.item-where,
	.item-when {
		font-size: 0.8125rem;
		color: var(--color-foreground-subtle);
	}

	.item-where {
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.item-when {
		flex: none;
	}

	.save-sheet {
		display: flex;
		flex-direction: column;
		gap: 12px;
		padding: 4px 4px 0;
	}

	.save-sheet-title {
		margin: 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: 22px;
		color: var(--color-foreground);
	}

	.save-sheet .save-input {
		width: 100%;
		height: 44px;
		font-size: 1rem;
	}

	.save-sheet .save-error {
		margin: 0;
	}

	.save-sheet-actions {
		display: flex;
		justify-content: flex-end;
		gap: 8px;
	}
</style>
