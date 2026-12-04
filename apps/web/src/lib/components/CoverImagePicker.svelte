<script lang="ts">
	/**
	 * The dialog that picks a cover for a page or a project: a photo search
	 * with the photos large enough to judge.
	 *
	 * Searches Unsplash through your server (api/unsplash.rs, then
	 * virtues-api). A photo you pick is saved as its Unsplash URL, as
	 * Unsplash's terms ask, so nothing is downloaded.
	 */
	import { untrack } from 'svelte';
	import Icon from './Icon.svelte';
	import Modal from './Modal.svelte';
	import Button from './Button.svelte';
	import { searchUnsplash as searchUnsplashApi, ApiError } from '$lib/api/client';

	interface Props {
		open: boolean;
		/** Current cover URL */
		value?: string | null;
		/** Called when a cover is selected (url string) or removed (null) */
		onSelect: (url: string | null) => void;
		/** Close the dialog */
		close: () => void;
	}

	let { open, value = null, onSelect, close }: Props = $props();

	/** Topics one click away, above the photos. The first fills the picker as it opens. */
	const UNSPLASH_TOPICS = ['Landscape', 'Nature', 'Abstract', 'Texture', 'Architecture', 'Ocean', 'Space'];
	const PER_PAGE = 24;

	interface UnsplashPhoto {
		id: string;
		description: string | null;
		urls: { raw: string; full: string; regular: string; small: string; thumb: string };
		user: { name: string; username: string };
		width: number;
		height: number;
	}
	let unsplashQuery = $state('');
	/** The query the photos below are for: typed, or a topic. */
	let shownQuery = $state('');
	let unsplashResults = $state<UnsplashPhoto[]>([]);
	let unsplashLoading = $state(false);
	let loadingMore = $state(false);
	let unsplashError = $state<string | null>(null);
	let page = 1;
	let totalPages = 1;
	/** Bumped by each new search, so an older answer that arrives late is dropped. */
	let searchSeq = 0;
	let unsplashSearchTimeout: ReturnType<typeof setTimeout> | null = null;
	let searchInputEl = $state<HTMLInputElement>();

	// Each time it opens: the search field takes the keys, and the first
	// topic fills the grid unless an earlier search is still shown.
	$effect(() => {
		if (!open) return;
		setTimeout(() => searchInputEl?.focus(), 0);
		untrack(() => {
			if (unsplashResults.length === 0) void searchUnsplash(unsplashQuery || UNSPLASH_TOPICS[0]);
		});
	});

	function selectTopic(topic: string) {
		unsplashQuery = '';
		void searchUnsplash(topic);
	}

	function errorText(e: unknown): string {
		if (e instanceof ApiError) {
			const err = e.body as { error?: { code?: string; message?: string } | string } | undefined;
			const errObj = err && typeof err.error === 'object' ? err.error : null;
			// Don't leak backend config errors — show a friendly, actionable line.
			if (errObj?.code === 'service_not_configured' || e.status >= 500) return "Photo search isn't available right now. Try again later.";
			return errObj?.message || (typeof err?.error === 'string' ? err.error : null) || 'Search failed. Try again.';
		}
		return e instanceof Error ? e.message : 'Search failed. Try again.';
	}

	async function fetchPage(query: string, n: number) {
		return searchUnsplashApi<{ results?: UnsplashPhoto[]; total_pages?: number }>({ query, page: n, per_page: PER_PAGE });
	}

	async function searchUnsplash(raw: string) {
		const query = raw.trim() || UNSPLASH_TOPICS[0];
		const seq = ++searchSeq;
		shownQuery = query;
		unsplashLoading = true;
		unsplashError = null;
		try {
			const data = await fetchPage(query, 1);
			if (seq !== searchSeq) return;
			unsplashResults = data.results || [];
			page = 1;
			totalPages = data.total_pages ?? 1;
		} catch (e) {
			if (seq !== searchSeq) return;
			unsplashError = errorText(e);
			unsplashResults = [];
		} finally {
			if (seq === searchSeq) unsplashLoading = false;
		}
	}

	/** The next page of the same search, when the grid is scrolled near its end. */
	async function loadMore() {
		if (loadingMore || unsplashLoading || page >= totalPages) return;
		const seq = searchSeq;
		loadingMore = true;
		try {
			const data = await fetchPage(shownQuery, page + 1);
			if (seq !== searchSeq) return;
			const seen = new Set(unsplashResults.map((p) => p.id));
			unsplashResults = [...unsplashResults, ...(data.results || []).filter((p) => !seen.has(p.id))];
			page += 1;
			totalPages = data.total_pages ?? totalPages;
		} catch {
			// The photos already shown stay; scrolling again tries the page again.
		} finally {
			loadingMore = false;
		}
	}

	function onGridScroll(e: Event) {
		const el = e.currentTarget as HTMLElement;
		if (el.scrollTop + el.clientHeight > el.scrollHeight - 160) void loadMore();
	}

	function handleUnsplashInput() {
		if (unsplashSearchTimeout) clearTimeout(unsplashSearchTimeout);
		unsplashSearchTimeout = setTimeout(() => {
			void searchUnsplash(unsplashQuery);
		}, 400);
	}

	function handleKeydown(e: KeyboardEvent) {
		if (e.key !== 'Enter') return;
		e.preventDefault();
		if (unsplashSearchTimeout) clearTimeout(unsplashSearchTimeout);
		void searchUnsplash(unsplashQuery);
	}

	function selectUnsplashPhoto(photo: UnsplashPhoto) {
		// Use the regular size (1080px wide) — hotlinked per Unsplash requirements
		onSelect(photo.urls.regular);
		close();
	}

	// Remove handler
	function handleRemove() {
		onSelect(null);
		close();
	}
</script>

<Modal {open} onClose={close} title="Cover" width="2xl">
	<div class="cover-picker">
		<input
			type="text"
			bind:value={unsplashQuery}
			bind:this={searchInputEl}
			placeholder="Search photos"
			aria-label="Search photos"
			class="unsplash-search"
			oninput={handleUnsplashInput}
			onkeydown={handleKeydown}
		/>
		<div class="topics">
			{#each UNSPLASH_TOPICS as topic}
				<button type="button" class="topic" class:active={!unsplashQuery.trim() && shownQuery === topic} onclick={() => selectTopic(topic)}>
					{topic}
				</button>
			{/each}
		</div>

		{#if unsplashLoading && unsplashResults.length === 0}
			<div class="unsplash-status">
				<Icon icon="mynaui:spinner" width="20" />
				<span>Searching</span>
			</div>
		{:else if unsplashError}
			<div class="unsplash-status error">
				<Icon icon="mynaui:danger-circle" width="16" />
				<span>{unsplashError}</span>
			</div>
		{:else if unsplashResults.length > 0}
			<div class="photo-grid" class:refreshing={unsplashLoading} onscroll={onGridScroll}>
				{#each unsplashResults as photo (photo.id)}
					<button
						type="button"
						class="photo-item"
						class:current={value === photo.urls.regular}
						onclick={() => selectUnsplashPhoto(photo)}
						title={photo.description || `Photo by ${photo.user.name} on Unsplash`}
					>
						<img src={photo.urls.small} alt={photo.description || `Photo by ${photo.user.name}`} loading="lazy" />
						<span class="photo-credit">{photo.user.name}</span>
					</button>
				{/each}
			</div>
		{:else}
			<div class="unsplash-status">
				<span>No photos for "{shownQuery}". Try another word.</span>
			</div>
		{/if}

		<div class="foot">
			<span class="source">Photos from Unsplash</span>
			{#if value}
				<Button variant="ghost" icon="mynaui:trash" onclick={handleRemove}>Remove cover</Button>
			{/if}
		</div>
	</div>
</Modal>

<style>
	.cover-picker {
		display: flex;
		flex-direction: column;
		gap: 12px;
	}

	.unsplash-search {
		width: 100%;
		height: 40px;
		padding: 0 12px;
		font: inherit;
		font-size: var(--text-body);
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		background: var(--color-background);
		color: var(--color-foreground);
		outline: none;
		box-sizing: border-box;
	}

	.unsplash-search::placeholder {
		color: var(--color-foreground-subtle);
	}

	.unsplash-search:focus {
		border-color: var(--color-primary);
	}

	.unsplash-status {
		display: flex;
		align-items: center;
		justify-content: center;
		gap: 8px;
		min-height: 240px;
		color: var(--color-foreground-muted);
		font-size: var(--text-label);
	}

	.unsplash-status.error {
		color: var(--color-error);
	}

	.topics {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}

	.topic {
		height: 28px;
		padding: 0 12px;
		font: inherit;
		font-size: var(--text-small);
		border: 1px solid var(--color-border);
		border-radius: var(--radius-full);
		background: none;
		color: var(--color-foreground-muted);
		cursor: pointer;
	}

	.topic:hover {
		color: var(--color-foreground);
	}

	.topic.active {
		color: var(--color-foreground);
		background: var(--fill-bg);
		border-color: transparent;
	}

	/* Each row is as tall as its photos, and the grid scrolls inside the dialog. */
	.photo-grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
		grid-auto-rows: max-content;
		align-content: start;
		gap: 8px;
		max-height: min(56vh, 560px);
		overflow-y: auto;
		transition: opacity 120ms;
	}

	.photo-grid.refreshing {
		opacity: 0.55;
	}

	/* The frame gets its height from its own width (the padding), and the
	   photo fills it. A frame sized by `aspect-ratio` collapsed in WebKit
	   inside this scrolling grid, which drew the photos over one another. */
	.photo-item {
		position: relative;
		display: block;
		width: 100%;
		height: 0;
		padding: 0 0 56%;
		border: none;
		border-radius: var(--radius-md);
		overflow: hidden;
		cursor: pointer;
		background: var(--fill-bg);
	}

	.photo-item img {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		object-fit: cover;
		display: block;
	}

	.photo-credit {
		position: absolute;
		bottom: 0;
		left: 0;
		right: 0;
		padding: 16px 8px 6px;
		font-size: var(--text-caption);
		color: white;
		background: linear-gradient(transparent, rgba(0, 0, 0, 0.6));
		opacity: 0;
		transition: opacity 150ms;
		text-align: left;
		pointer-events: none;
	}

	.photo-item.current {
		outline: 2px solid var(--color-primary);
		outline-offset: -2px;
	}

	.photo-item:hover .photo-credit {
		opacity: 1;
	}

	.foot {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		min-height: 34px;
	}

	.source {
		font-size: var(--text-caption);
		color: var(--color-foreground-subtle);
	}

	@media (prefers-reduced-motion: reduce) {
		.photo-grid,
		.photo-credit {
			transition: none;
		}
	}
</style>
