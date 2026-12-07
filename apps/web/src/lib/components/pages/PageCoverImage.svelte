<script lang="ts">
	/**
	 * A page's cover: a band across the whole pane, edge to edge, the same
	 * height whatever width or paper the page is set to, drawn in dots as
	 * every cover is (`CoverImage`). It opens and closes
	 * as it is added and removed (`slide`), and simply appears with a page
	 * that already has one (`moves` false).
	 */
	import CoverImage from "$lib/components/CoverImage.svelte";
	import Icon from "$lib/components/Icon.svelte";
	import { backendUrl } from "$lib/config/backend";
	import { slide } from "$lib/utils/transitions";

	interface Props {
		coverUrl: string;
		/** Slide in and out; false while the page is loading. */
		moves?: boolean;
		/** The cover has finished sliding out. */
		ongone?: () => void;
		onChangeCover: () => void;
		onRemoveCover: () => void;
	}

	let { coverUrl, moves = true, ongone, onChangeCover, onRemoveCover }: Props = $props();

	let coverHover = $state(false);
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
	class="cover-image-wrapper"
	transition:slide={moves ? {} : { duration: 0 }}
	onoutroend={() => ongone?.()}
	onmouseenter={() => (coverHover = true)}
	onmouseleave={() => (coverHover = false)}
>
	<div class="cover-image"><CoverImage src={backendUrl(coverUrl)} /></div>
	{#if coverHover}
		<div class="cover-overlay">
			<button
				class="cover-overlay-btn"
				onclick={onChangeCover}
			>
				<Icon
					icon="mynaui:image"
					width="14"
				/>
				Change cover
			</button>
			<button
				class="cover-overlay-btn cover-overlay-btn-danger"
				onclick={onRemoveCover}
			>
				<Icon icon="mynaui:x" width="14" />
				Remove
			</button>
		</div>
	{/if}
</div>

<style>
	/* Out through the scroller's padding (`.page-content`) to its edges,
	   with room under it for the title's Add icon. */
	.cover-image-wrapper {
		position: relative;
		margin: -3rem calc(-1 * var(--reading-gutter)) 3rem;
		overflow: hidden;
	}

	/* The height every cover has (`--cover-height`, app.css), so a page and a project read as one kind of page. */
	.cover-image {
		position: relative;
		height: var(--cover-height);
	}

	.cover-overlay {
		position: absolute;
		bottom: 0;
		right: 0;
		display: flex;
		gap: 4px;
		padding: 8px;
		animation: cover-fade-in 100ms ease-out;
	}

	@keyframes cover-fade-in {
		from {
			opacity: 0;
		}
		to {
			opacity: 1;
		}
	}

	.cover-overlay-btn {
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 6px 10px;
		font-size: 12px;
		font-weight: 400;
		color: white;
		background: rgba(0, 0, 0, 0.6);
		backdrop-filter: blur(4px);
		border: none;
		border-radius: var(--radius-md);
		cursor: pointer;
		transition: background 150ms;
	}

	.cover-overlay-btn:hover {
		background: rgba(0, 0, 0, 0.8);
	}

	.cover-overlay-btn-danger:hover {
		background: color-mix(in srgb, var(--color-error) 80%, transparent);
	}
</style>
