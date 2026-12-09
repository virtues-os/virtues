<!--
	EntityArticleSection.svelte

	The wikipedia-style article at the top of an entity page, rendered in the
	same linked-prose register as the day narration (Markdown, quiet refs).

	A person, place or organization gets an article when someone asks. Write
	asks the server's wiki maintainer, which writes the article in about a
	minute, through the same door as every revision, and keeps it current
	unless you switch that off. So the empty state is an offer, not a warning:
	the record below is the product, and prose is an addition to it.
-->

<script lang="ts">
	import { onDestroy } from 'svelte';
	import Markdown from '$lib/components/Markdown.svelte';
	import TextAction from '$lib/components/TextAction.svelte';
	import { getArticle, writeArticle, setArticleMaintenance } from '$lib/wiki/api';

	interface Props {
		// `| null` because these come straight off the wire now, where an
		// absent column is null rather than undefined. Coercing at each of the
		// three call sites was three chances to forget.
		article?: string | null;
		articleUpdatedAt?: Date | null;
		/** The entity's name, for the offer line. */
		name: string;
		/** Subject coordinates, so this can write and maintain its own article. */
		subjectType?: 'person' | 'place' | 'organization';
		subjectId?: string;
		/** Is the record keeping this article up to date? */
		maintained?: boolean;
		/** Re-fetch the entity after a write. */
		onChanged?: () => void;
	}

	let {
		article,
		articleUpdatedAt,
		name,
		subjectType,
		subjectId,
		maintained: maintainedProp = false,
		onChanged
	}: Props = $props();

	let asking = $state(false);
	/** Asked, and waiting for the article to exist. */
	let waiting = $state(false);
	/** The wait ended with no article. */
	let notYet = $state(false);
	let failed = $state<string | null>(null);
	let poll: ReturnType<typeof setTimeout> | undefined;
	onDestroy(() => clearTimeout(poll));

	/** How often, and for how long, the page asks for the article. */
	const POLL_MS = 5000;
	const POLL_TRIES = 60;
	let maintained = $state(maintainedProp);
	$effect(() => {
		maintained = maintainedProp;
	});

	const canWrite = $derived(Boolean(subjectType && subjectId));

	async function write() {
		if (!subjectType || !subjectId) return;
		asking = true;
		failed = null;
		notYet = false;
		try {
			await writeArticle(subjectType, subjectId);
			waiting = true;
			wait(subjectType, subjectId, POLL_TRIES);
		} catch (e) {
			failed = e instanceof Error ? e.message : 'Could not write the article';
		} finally {
			asking = false;
		}
	}

	/** Ask for the article until it exists, then show it. */
	function wait(type: string, id: string, triesLeft: number) {
		clearTimeout(poll);
		poll = setTimeout(async () => {
			const written = await getArticle(type, id).catch(() => null);
			if (written) {
				waiting = false;
				onChanged?.();
			} else if (triesLeft > 1) {
				wait(type, id, triesLeft - 1);
			} else {
				waiting = false;
				notYet = true;
			}
		}, POLL_MS);
	}

	// `auto`, not `always`, when switching back on: `always` exists for an
	// article the person wants revisited on every pass, and a two-state control
	// has no way to say which of the two "on" means. The queue treats them
	// identically today, so the only thing lost by choosing `auto` is a
	// distinction this button was never able to make.
	async function toggleMaintenance() {
		if (!subjectType || !subjectId) return;
		const next = !maintained;
		maintained = next;
		try {
			await setArticleMaintenance(subjectType, subjectId, next ? 'auto' : 'never');
		} catch (e) {
			maintained = !next;
			failed = e instanceof Error ? e.message : "Your server couldn't change that. Try again.";
		}
	}

	const revisedLabel = $derived(
		articleUpdatedAt
			? articleUpdatedAt.toLocaleDateString('en-US', {
					month: 'long',
					day: 'numeric',
					year: 'numeric',
				})
			: null
	);
</script>

{#if article}
	<div class="article">
		<div class="article-prose">
			<Markdown content={article} refVariant="quiet" variant="article" />
		</div>
		<p class="colophon">
			<!-- "Not kept" means the person switched maintenance off. It no
			     longer means "you edited it once": editing an article does not
			     take the record's pen away, so this line must not imply it. -->
			{maintained
				? 'The wiki editor wrote this and keeps it current'
				: 'The wiki editor wrote this and no longer updates it. New information is added as notes'}{revisedLabel
				? ` · revised ${revisedLabel}`
				: ''}
			{#if canWrite}
				<span class="colophon-sep">·</span>
				<TextAction
					inline
					onclick={toggleMaintenance}
					title={maintained
						? 'The wiki editor revises this article as new data arrives and leaves anything you wrote untouched. Turn this off to stop it.'
						: 'Let the wiki editor keep this updated. It edits around your sentences and leaves them as you wrote them.'}
				>
					{maintained ? 'Keeping this updated' : 'Keep this updated'}
				</TextAction>
			{/if}
		</p>
		{#if maintained && canWrite}
			<p class="regime-hint">
				Anything you write here stays as you wrote it. The wiki editor edits around your
				sentences. History lists every change it makes, and you can restore any
				version from there.
			</p>
		{/if}
	</div>
{:else}
	<p class="stub">
		{#if waiting}
			Your server is writing this article. It takes about a minute.
		{:else if canWrite}
			{notYet
				? 'Nothing is written yet. Your server may still be working on it, so check back in a few minutes.'
				: 'No article yet.'}
			<TextAction inline loading={asking} loadingLabel="Asking…" onclick={write}>
				Write the article
			</TextAction>
		{:else}
			No article yet about {name}.
		{/if}
	</p>
{/if}

{#if failed}
	<p class="article-error">{failed}</p>
{/if}

<style>
	/* Was serif/1.0313rem/1.65 here. The renderer carries it now - same
	   register, one definition, and the day article is finally in it too. */
	.article-prose {
		color: var(--color-foreground);
	}

	.colophon-sep {
		margin: 0 0.25rem;
		opacity: 0.5;
	}

	.article-error {
		margin: 0.5rem 0 0;
		font-size: 0.75rem;
		color: var(--color-error);
	}

	.colophon {
		margin: 0.75rem 0 0;
		font-size: 0.6875rem;
		letter-spacing: 0.04em;
		color: var(--color-foreground-subtle);
	}

	/* The one-pen rule, said once, quietly, before the edit — not as a modal
	   after it. */
	.regime-hint {
		margin: 0.25rem 0 0;
		font-size: 0.6875rem;
		color: var(--color-foreground-subtle);
		opacity: 0.85;
	}

	.stub {
		margin: 0;
		font-family: var(--font-serif, Georgia, serif);
		font-size: 0.9375rem;
		color: var(--color-foreground-subtle);
	}
</style>
