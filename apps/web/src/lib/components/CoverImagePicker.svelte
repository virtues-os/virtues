<script lang="ts">
	/**
	 * CoverImagePicker - cover image search, inside a Popover.
	 *
	 * Searches Unsplash through your server (api/unsplash.rs, then
	 * virtues-api). A photo you pick is saved as its Unsplash URL, as
	 * Unsplash's terms ask, so nothing is downloaded.
	 */
	import { onMount } from 'svelte';
	import Icon from './Icon.svelte';
	import Button from './Button.svelte';
	import MenuItem from './MenuItem.svelte';
	import { searchUnsplash as searchUnsplashApi, ApiError } from '$lib/api/client';

	interface Props {
		/** Current cover URL */
		value?: string | null;
		/** Called when a cover is selected (url string) or removed (null) */
		onSelect: (url: string | null) => void;
		/** Close the popover */
		close: () => void;
	}

	let { value = null, onSelect, close }: Props = $props();

	// Topic suggestions for the empty state
	const UNSPLASH_TOPICS = ['Nature', 'Abstract', 'Gradient', 'Landscape', 'Texture', 'Architecture'];

	interface UnsplashPhoto {
		id: string;
		description: string | null;
		urls: { raw: string; full: string; regular: string; small: string; thumb: string };
		user: { name: string; username: string };
		width: number;
		height: number;
	}
	let unsplashQuery = $state('');
	let unsplashResults = $state<UnsplashPhoto[]>([]);
	let unsplashLoading = $state(false);
	let unsplashError = $state<string | null>(null);
	let unsplashSearchTimeout: ReturnType<typeof setTimeout> | null = null;
	let searchInputEl = $state<HTMLInputElement>();

	onMount(() => {
		// After the popover has placed itself, so focus does not scroll the page.
		setTimeout(() => searchInputEl?.focus(), 0);
	});

	function selectTopic(topic: string) {
		unsplashQuery = topic;
		searchUnsplash(topic);
	}

	async function searchUnsplash(query: string) {
		if (!query.trim()) {
			unsplashResults = [];
			return;
		}
		unsplashLoading = true;
		unsplashError = null;
		try {
			const data = await searchUnsplashApi<{ results?: UnsplashPhoto[] }>({
				query: query.trim(),
				per_page: 16
			});
			unsplashResults = data.results || [];
		} catch (e) {
			if (e instanceof ApiError) {
				const err = e.body as { error?: { code?: string; message?: string } | string } | undefined;
				const errObj = err && typeof err.error === 'object' ? err.error : null;
				// Don't leak backend config errors — show a friendly, actionable line.
				if (errObj?.code === 'service_not_configured' || e.status === 503) {
					unsplashError = 'Image search is temporarily unavailable.';
				} else {
					unsplashError =
						errObj?.message ||
						(typeof err?.error === 'string' ? err.error : null) ||
						'Search failed';
				}
			} else {
				unsplashError = e instanceof Error ? e.message : 'Search failed';
			}
			unsplashResults = [];
		} finally {
			unsplashLoading = false;
		}
	}

	function handleUnsplashInput() {
		if (unsplashSearchTimeout) clearTimeout(unsplashSearchTimeout);
		unsplashSearchTimeout = setTimeout(() => {
			searchUnsplash(unsplashQuery);
		}, 400);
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

<div class="cover-picker">
		<div class="picker-content">
				<div class="unsplash-tab">
					<input
						type="text"
						bind:value={unsplashQuery}
						bind:this={searchInputEl}
						placeholder="Search photos"
						class="unsplash-search"
						oninput={handleUnsplashInput}
					/>

					{#if unsplashLoading}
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
						<div class="photo-grid">
							{#each unsplashResults as photo (photo.id)}
								<button
									class="photo-item"
									onclick={() => selectUnsplashPhoto(photo)}
									title={photo.description || `Photo by ${photo.user.name}`}
								>
									<img
										src={photo.urls.small}
										alt={photo.description || `Photo by ${photo.user.name}`}
										loading="lazy"
									/>
									<span class="photo-credit">
										{photo.user.name}
									</span>
								</button>
							{/each}
						</div>
					{:else if unsplashQuery.trim()}
						<div class="unsplash-status">
							<span>No results for "{unsplashQuery}"</span>
						</div>
					{:else}
						<div class="topic-suggestions">
							{#each UNSPLASH_TOPICS as topic}
								<Button
									variant="secondary"
									onclick={() => selectTopic(topic)}
								>
									{topic}
								</Button>
							{/each}
						</div>
					{/if}
				</div>
		</div>

		<!-- Footer with remove option -->
	{#if value}
		<div class="picker-footer">
			<MenuItem
				icon="mynaui:trash"
				label="Remove cover"
				destructive
				onclick={handleRemove}
			/>
		</div>
	{/if}
</div>

<style>
	.cover-picker {
		width: 420px;
		max-height: 480px;
		display: flex;
		flex-direction: column;
		overflow: hidden;
	}

	.picker-content {
		flex: 1;
		overflow-y: auto;
		padding: 16px;
		min-height: 200px;
	}

	.unsplash-tab {
		display: flex;
		flex-direction: column;
		gap: 12px;
	}

	.unsplash-search {
		width: 100%;
		padding: 10px 12px;
		font-size: 14px;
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
		padding: 32px 16px;
		color: var(--color-foreground-muted);
		font-size: 14px;
	}

	.unsplash-status.error {
		color: var(--color-error);
	}


	/* Topic suggestions */
	.topic-suggestions {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
		padding: 16px 0;
	}

	.photo-grid {
		display: grid;
		grid-template-columns: repeat(2, 1fr);
		gap: 4px;
		max-height: 280px;
		overflow-y: auto;
	}

	.photo-item {
		position: relative;
		aspect-ratio: 3 / 1;
		overflow: hidden;
		border: none;
		padding: 0;
		cursor: pointer;
		background: var(--color-surface-overlay);
	}

	.photo-item img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		display: block;
		transition: transform 150ms ease;
	}

	.photo-item:hover img {
		transform: scale(1.05);
	}

	.photo-credit {
		position: absolute;
		bottom: 0;
		left: 0;
		right: 0;
		padding: 4px 6px;
		font-size: 10px;
		color: white;
		background: linear-gradient(transparent, rgba(0, 0, 0, 0.6));
		opacity: 0;
		transition: opacity 150ms;
		text-align: left;
		pointer-events: none;
	}

	.photo-item:hover .photo-credit {
		opacity: 1;
	}

	/* Footer */
	.picker-footer {
		padding: 8px 12px;
		border-top: 1px solid var(--color-border);
	}

	/* Spinner */
	:global(.spin) {
		animation: virtues-spin 1s linear;
	}

</style>
