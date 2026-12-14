<!--
	PlacePage.svelte

	Renders a place page - a location with meaning in your life.

	It opens on a map of the place (PlaceMapBand), where a day page has its
	painting: a place gets no picture. On the desktop the map runs under the
	toolbar from edge to edge, as a day's cover does; on the phone it sits in
	the column. The address is on the map, so the page keeps no Location
	section. Then the article, visits, and associated people and activities.
-->

<script lang="ts">
	import { usePageWidth } from "$lib/stores/pageWidth.svelte";
	import { subjectHref } from "$lib/wiki/links";
	import type { WikiPlaceApi } from "$lib/wiki/api";
	import PlaceMapBand from "./PlaceMapBand.svelte";
	import { usePageActions } from "$lib/stores/paneActions.svelte";
	import EntityArticleSection from "./EntityArticleSection.svelte";
	import WikiCrumbs from "./WikiCrumbs.svelte";
	import SubjectBacklinks from "./SubjectBacklinks.svelte";
	import NotesRail from "./NotesRail.svelte";
	import EntityRecordsSection from "./EntityRecordsSection.svelte";
	import SubjectConversations from "./SubjectConversations.svelte";
	import Markdown from "$lib/components/Markdown.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import { updatePlace } from "$lib/wiki/api";
	import { reloadApp } from "$lib/reload";

	interface Props {
		/** The wire shape. See PersonPage for why the converter is gone. */
		page: WikiPlaceApi;
	}

	let { page }: Props = $props();

	const width = usePageWidth(() => "reading");

	// `seen_count`/`first_seen`/`last_seen` are WIRE fields, counted live from
	// `wiki_refs` — the columns of those names were dropped in migration 0025
	// after reading "Total visits: 0" on a place visited weekly.
	const coordinates = $derived(
		page.latitude && page.longitude ? { lat: page.latitude, lng: page.longitude } : null
	);
	/** What the map's pill says: the address, or where it is without one. */
	const mapLabel = $derived(
		page.address?.trim() || (coordinates ? `${coordinates.lat.toFixed(5)}, ${coordinates.lng.toFixed(5)}` : ""),
	);
	// The page has no controls of its own; this says whether the toolbar lies
	// over its top, so the map can run up under it.
	const bar = usePageActions(() => null);
	const fullMap = $derived(!!coordinates && bar.inToolbar);
	const firstVisit = $derived(page.first_seen ? new Date(page.first_seen) : null);
	const lastVisit = $derived(page.last_seen ? new Date(page.last_seen) : null);

	// "Don't record here": the phone keeps no audio while you are inside this
	// place. The flag lives on the place row; the phone caches the muted
	// places when the app opens and honors them offline, so a flip here
	// reaches the mic the next time the app is opened, not this instant.
	let muted = $state(page.is_audio_muted ?? false);
	let muteFailed = $state<string | null>(null);
	$effect(() => {
		muted = page.is_audio_muted ?? false;
	});

	async function toggleMuted() {
		const next = !muted;
		muted = next;
		muteFailed = null;
		const ok = await updatePlace(page.id, { is_audio_muted: next });
		if (!ok) {
			muted = !next;
			muteFailed = "Your server couldn't change that. Try again.";
		}
	}

	function formatDate(date: Date): string {
		return date.toLocaleDateString("en-US", {
			month: "long",
			day: "numeric",
			year: "numeric",
		});
	}

	/**
	 * The badge over a place's name, from its stored category.
	 *
	 * This was two maps: the converter turned `cafe` into `third-place`, and
	 * this function turned `third-place` into "Third Place". One map, one
	 * hop. A category with no entry keeps its own word rather than becoming
	 * "Other", which was losing information to render a vaguer label.
	 */
	function placeLabel(category: string | null): string {
		const labels: Record<string, string> = {
			home: "Home",
			work: "Work",
			gym: "Third Place",
			cafe: "Third Place",
			library: "Third Place",
			airport: "Transit",
			station: "Transit",
			travel: "Travel",
		};
		if (!category) return "Place";
		const key = category.toLowerCase();
		return labels[key] ?? category.charAt(0).toUpperCase() + category.slice(1);
	}

</script>

<div class="page-layout">
	<article class="wiki-article" style:--place-col={width.css}>
		{#if fullMap && coordinates}
			<div class="map-bleed"><PlaceMapBand full lat={coordinates.lat} lon={coordinates.lng} label={mapLabel} /></div>
		{/if}
		<div style:max-width={width.css} class="page-content">
			<WikiCrumbs bar overCover={fullMap} path={[{ label: "Places", route: "/wiki/places" }, { label: page.name }]} />
			{#if coordinates && !fullMap}
				<PlaceMapBand lat={coordinates.lat} lon={coordinates.lng} label={mapLabel} />
			{/if}
			<!-- Header -->
			<header class="page-header">
				<h1 class="page-title" data-page-heading>{page.name}</h1>
				<!-- A subtitle and a city were read here and never set: two more
				     optional fields on a page type nothing filled. The address
				     is what the record actually holds: on the map when there is
				     one, here when there is not. -->
				<div class="page-meta">
					<span class="meta-item place-badge">{placeLabel(page.category)}</span>
					{#if page.address && !coordinates}
						<span class="meta-sep" aria-hidden="true">·</span>
						<span class="meta-item">{page.address}</span>
					{/if}
				</div>
			</header>

			<hr class="divider" />

			<!-- The article: machine-written prose about this entity -->
			<section class="section" id="article">
				<EntityArticleSection
					article={page.article}
					articleUpdatedAt={page.article_updated_at
						? new Date(page.article_updated_at)
						: null}
					name={page.name}
									subjectType="place"
					subjectId={page.id}
					maintained={page.article_maintained}
					onChanged={() => reloadApp()}
				/>
			</section>

			<!-- The conversations your server linked as being about this place -->
			<SubjectConversations kind="place" subjectId={page.id} />

			<!-- The record: every data point that references this place -->
			<section class="section" id="the-record">
				<h2 class="section-title">The record</h2>
				<EntityRecordsSection entityId={page.id} />
			</section>

			<SubjectBacklinks subjectType="place" subjectId={page.id} />
			<NotesRail subjectType="place" subjectId={page.id} />

			<!-- Notes: the user's own writing -->
			{#if page.content}
				<section class="section" id="notes">
					<div class="notes-content">
						<Markdown content={page.content} refVariant="quiet" variant="article" />
					</div>
				</section>
			{/if}

			<!-- Recording: the one thing a place can ask of the phone -->
			{#if coordinates}
				<section class="section" id="recording">
					<h2 class="section-title">Recording</h2>
					<dl class="info-list">
						<div class="info-item">
							<dt>Microphone</dt>
							<dd>
								<TextAction
									inline
									onclick={toggleMuted}
									title={muted
										? "The phone keeps no audio while you are here. Turn this off to record here again."
										: "Ask the phone to keep no audio while you are here. The mic stays on, and your phone keeps nothing."}
								>
									{muted ? "Not recording here" : "Don't record here"}
								</TextAction>
								{#if muteFailed}
									<span class="mute-failed">{muteFailed}</span>
								{/if}
							</dd>
						</div>
					</dl>
				</section>
			{/if}

			<!-- Visit History -->
			{#if firstVisit || lastVisit || page.seen_count}
				<section class="section" id="visit-history">
					<h2 class="section-title">Visit History</h2>
					<dl class="info-list">
						{#if firstVisit}
							<div class="info-item">
								<dt>First visit</dt>
								<dd>{formatDate(firstVisit)}</dd>
							</div>
						{/if}
						{#if lastVisit}
							<div class="info-item">
								<dt>Last visit</dt>
								<dd>{formatDate(lastVisit)}</dd>
							</div>
						{/if}
						{#if page.seen_count}
							<div class="info-item">
								<dt>Total visits</dt>
								<dd>{page.seen_count}</dd>
							</div>
						{/if}
					</dl>
				</section>
			{/if}

		</div>
	</article>
</div>

<style>
	.page-layout {
		display: flex;
		height: 100%;
		width: 100%;
		overflow: hidden;
	}

	.wiki-article {
		flex: 1;
		min-width: 0;
		overflow-y: auto;
		scrollbar-width: none;
		-ms-overflow-style: none;
		padding: 0.5rem 2rem 2rem;
	}

	.wiki-article::-webkit-scrollbar {
		display: none;
	}

	/* The map runs out to the article's edges, past its padding. */
	.map-bleed {
		margin: -0.5rem -2rem 0;
	}

	.page-content {
		margin: 0 auto;
		/* The crumb row above the header takes the top space. */
		padding-top: 0.25rem;
		padding-bottom: 4rem;
	}

	/* Header */
	.page-header {
		margin-bottom: 1rem;
	}

	.page-title {
		font-family: var(--font-serif, Georgia, serif);
		font-size: 1.75rem;
		font-weight: 400;
		color: var(--color-foreground);
		margin: 0 0 0.25rem;
		line-height: 1.3;
	}

	.page-meta {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		margin-top: 0.5rem;
		font-size: 0.875rem;
		color: var(--color-foreground-subtle);
	}

	.place-badge {
		color: var(--color-foreground-muted);
		font-weight: 400;
	}

	.meta-sep {
		color: var(--color-border-strong);
	}

	.divider {
		border: none;
		border-top: 1px solid var(--color-border);
		margin: 1rem 0 1.5rem;
	}

	/* Sections */
	.section {
		margin-bottom: 2rem;
	}

	.section-title {
		font-family: var(--font-serif, Georgia, serif);
		font-size: 1.375rem;
		font-weight: 400;
		line-height: 1.35;
		color: var(--color-foreground);
		margin: 0 0 0.75rem;
	}

	/* Was 0.875rem with `white-space: pre-wrap` - a markdown renderer set
	   smaller than a chat message, with source newlines preserved inside the
	   paragraphs it had already parsed. Both are gone: this is the same
	   article the person page shows, in the same register. */
	.notes-content {
		color: var(--color-foreground);
	}

	/* Info list */
	.info-list {
		margin: 0;
		padding: 0;
	}

	.info-item {
		display: flex;
		gap: 1rem;
		padding: 0.5rem 0;
		border-bottom: 1px solid var(--color-border);
	}

	.info-item:last-child {
		border-bottom: none;
	}

	.info-item dt {
		flex-shrink: 0;
		width: 120px;
		font-size: 0.8125rem;
		color: var(--color-foreground-subtle);
	}

	.info-item dd {
		margin: 0;
		font-size: 0.875rem;
		color: var(--color-foreground);
	}

	.mute-failed {
		margin-left: 0.5rem;
		font-size: 0.8125rem;
		color: var(--color-foreground-subtle);
	}

	/* Footer sections */
	/* Responsive */
	@media (max-width: 900px) {
		.page-layout {
			flex-direction: column;
		}

		.wiki-article {
			padding: 1rem;
		}

		.map-bleed {
			margin: -1rem -1rem 0;
		}

		.page-title {
			font-size: 1.5rem;
		}

		.info-item {
			flex-direction: column;
			gap: 0.25rem;
		}

		.info-item dt {
			width: auto;
		}
	}
</style>
