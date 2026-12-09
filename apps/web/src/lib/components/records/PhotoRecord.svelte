<script lang="ts">
	/**
	 * A photo (`data_content_photo`): the picture when your server keeps one
	 * (it keeps favorites), what it shows, your note, and a link to the photo's
	 * own page, where the note can be written.
	 */
	import { getPhoto, type PhotoDetailApi } from "$lib/photos/api";
	import { pictureSrc } from "$lib/photos/shape";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import Facts from "./Facts.svelte";
	import { num, secondsLabel, str } from "./format";
	import type { RecordViewProps } from "./index";
	import Panel from "./Panel.svelte";

	let { record }: RecordViewProps = $props();
	const row = $derived(record.row);

	let photo = $state<PhotoDetailApi | null>(null);
	$effect(() => {
		const id = record.record_id;
		photo = null;
		getPhoto(id)
			.then((p) => (photo = p))
			// Without the photo's page the row's own columns still describe it.
			.catch(() => (photo = null));
	});

	const src = $derived(photo ? pictureSrc(photo) : null);
	const note = $derived(photo?.note ?? str(row, "note"));
	const description = $derived(photo?.description ?? null);
	const route = $derived(`/photo/${encodeURIComponent(record.record_id)}`);

	const width = $derived(num(row, "width_px"));
	const height = $derived(num(row, "height_px"));
	const seconds = $derived(num(row, "duration_seconds"));

	function open(e: MouseEvent) {
		if (e.metaKey || e.ctrlKey || e.shiftKey || e.button !== 0) return;
		e.preventDefault();
		windowShellStore.openTabFromRoute(route, { label: "Photo" });
	}
</script>

<div class="view">
	<Panel label="Photo" foot={foot}>
		{#if src}
			<img class="picture" {src} alt={description ?? "The photo"} />
		{:else}
			<p class="none">
				{row.is_favorite === true
					? "Your server hasn't saved this picture yet."
					: "Your server keeps the picture only for photos you marked as a favorite."}
			</p>
		{/if}
		{#if description}<p class="description">{description}</p>{/if}
	</Panel>

	{#if note}<p class="note">{note}</p>{/if}

	<Facts
		facts={[
			row.is_favorite === true ? { label: "Favorite", value: "Yes" } : null,
			seconds ? { label: "Length", value: secondsLabel(seconds) } : null,
			width && height ? { label: "Size", value: `${width} × ${height}` } : null,
		]}
	/>
</div>

{#snippet foot()}
	<span></span>
	<a href={route} onclick={open}>Open the photo</a>
{/snippet}

<style>
	.view {
		display: flex;
		flex-direction: column;
		gap: 2.25rem;
	}
	.picture {
		display: block;
		width: 100%;
		max-height: 32rem;
		object-fit: contain;
		background: var(--color-surface-elevated);
	}
	.none {
		margin: 0;
		padding: 1.5rem 1.4rem;
		font-size: 0.9rem;
		color: var(--color-foreground-subtle);
	}
	.description {
		margin: 0;
		padding: 1rem 1.4rem 1.2rem;
		font-size: 0.95rem;
		line-height: 1.55;
		color: var(--color-foreground);
	}
	.note {
		margin: 0;
		font-family: var(--font-serif);
		font-size: 1.15rem;
		line-height: 1.55;
		color: var(--color-foreground);
	}
</style>
