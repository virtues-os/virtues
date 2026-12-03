<script lang="ts">
	/**
	 * The preview in Settings, Appearance: the app drawn small, with your
	 * settings on it. It is built from the same tokens, glass and background
	 * the app uses, so a change shows here the moment you make it. The
	 * surfaces are the places a setting shows differently: Home has the
	 * background in full, Chat and Page have reading text over it, Day is an
	 * article in the serif, and Phone is the narrow layout.
	 *
	 * Everything written in it is invented.
	 */
	import Background from '$lib/components/Background.svelte';
	import Segmented from '$lib/components/Segmented.svelte';

	type Surface = 'home' | 'chat' | 'page' | 'day' | 'phone';

	const SURFACES = [
		{ value: 'home', label: 'Home' },
		{ value: 'chat', label: 'Chat' },
		{ value: 'page', label: 'Page' },
		{ value: 'day', label: 'Day' },
		{ value: 'phone', label: 'Phone' },
	] as const satisfies readonly { value: Surface; label: string }[];

	let surface = $state<Surface>('home');

	/** Thirty nights for the chart in the chat reply, as bar heights in percent. */
	const NIGHTS = [58, 68, 62, 46, 72, 80, 70, 61, 66, 43, 71, 78, 74, 65, 60, 70, 47, 72, 82, 75, 68, 62, 71, 44, 74, 79, 70, 66, 72, 78];
</script>

{#snippet reply()}
	<div class="turn"><span class="said">How did I sleep this month?</span></div>
	<div class="prose">
		<h3>Your sleep in November</h3>
		<p>You slept 7 h 10 m on an average night, about 20 minutes more than in October. The short nights fell after late runs on Thursdays.</p>
	</div>
	<div class="chart" aria-hidden="true">
		<div class="bars">
			{#each NIGHTS as height, i (i)}
				<span class="bar" class:now={i === NIGHTS.length - 1} style:height="{height}%"></span>
			{/each}
		</div>
		<div class="axis"><span>Nov 1</span><span>Nov 30</span></div>
	</div>
	<div class="prose">
		<p>Your best week was the one before the race, when you were in bed by 10:30 most nights. <a href="#top" onclick={(e) => e.preventDefault()}>See every night</a></p>
	</div>
{/snippet}

<div class="preview">
	<Segmented label="Preview" value={surface} options={SURFACES} onchange={(v) => (surface = v)} />

	<!-- A picture of the app: its headings stay out of the page's outline and its link out of the tab order. -->
	<div class="stage" data-surface={surface} inert>
		{#if surface !== 'phone'}
			<div class="scene" class:full={surface === 'home'} aria-hidden="true"><Background position="70% 100%" /></div>
			<div class="rail lq" aria-hidden="true">
				<span class="mark">Virtues</span>
				<span class:here={surface === 'home'}>New</span>
				<span>Inbox</span>
				<span>Wiki</span>
				<span class="group">Recents</span>
				<span class:here={surface === 'chat'}>Sleep this month</span>
				<span class:here={surface === 'page'}>Kitchen plan</span>
			</div>
		{/if}

		{#if surface === 'home'}
			<div class="home">
				<p class="greeting">Good afternoon, Nick</p>
				<div class="composer lq">Ask anything</div>
			</div>
		{:else if surface === 'chat'}
			<div class="sheet">
				<div class="column">{@render reply()}</div>
				<div class="composer lq docked">Ask a follow-up</div>
			</div>
		{:else if surface === 'page'}
			<div class="sheet">
				<div class="column prose">
					<h2>Kitchen plan</h2>
					<p>The cabinets arrive on the 14th, and David Okafor can start the tiling the Monday after. The counter is the last open choice.</p>
					<h3>Still to decide</h3>
					<p>Oak or walnut for the shelves, and whether the old table stays. Both can wait until the floor is down.</p>
				</div>
			</div>
		{:else if surface === 'day'}
			<div class="sheet">
				<div class="column prose prose--article">
					<h2>Tuesday, December 3</h2>
					<p>You started with a slow run along the river, then spent most of the day on the kitchen plan. In the evening you called your sister and read for an hour before bed.</p>
				</div>
			</div>
		{:else}
			<div class="phone">
				<div class="column">{@render reply()}</div>
			</div>
		{/if}
	</div>
</div>

<style>
	.preview {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 12px;
		min-width: 0;
	}

	.stage {
		position: relative;
		isolation: isolate;
		align-self: stretch;
		height: 560px;
		overflow: hidden;
		container-type: inline-size;
		border-radius: var(--radius-xl);
		background: var(--desk);
		outline: 1px solid var(--color-border);
		outline-offset: -1px;
	}

	/* The background, placed as the window places it: along the bottom at
	   full strength on home, and at the Background on pages strength
	   behind anything else. */
	.scene {
		--strip-height: 44%;
		--strip-mask: var(--window-scene-mask);
		position: absolute;
		inset: 0;
		z-index: -1;
		opacity: var(--page-scene-opacity, 0.5);
		transition: opacity 700ms var(--ease-premium);
	}

	.scene.full {
		opacity: 1;
	}

	.rail {
		position: absolute;
		top: 8px;
		bottom: 8px;
		left: 8px;
		display: flex;
		flex-direction: column;
		gap: 4px;
		width: 136px;
		box-sizing: border-box;
		padding: 8px 4px;
		border-radius: var(--radius-lg);
		font-size: var(--text-caption);
		color: var(--sidebar-ink);
	}

	.rail span {
		overflow: hidden;
		padding: 4px 8px;
		border-radius: var(--radius-sm);
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.rail .mark {
		margin-bottom: 4px;
	}

	.rail .group {
		margin-top: 8px;
		opacity: 0.72;
	}

	.rail .here {
		background: var(--lq-row-selected);
		color: var(--sidebar-ink-strong);
	}

	.home {
		position: absolute;
		top: 30%;
		right: 0;
		left: 152px;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 16px;
		padding: 0 24px;
	}

	.greeting {
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-title);
		line-height: 1.2;
		text-align: center;
	}

	.composer {
		width: min(100%, 400px);
		box-sizing: border-box;
		padding: 12px 16px;
		border-radius: var(--radius-xl);
		font-size: var(--text-label);
		color: var(--color-foreground-subtle);
	}

	.composer.docked {
		position: absolute;
		bottom: 16px;
		left: 50%;
		width: min(calc(100% - 48px), 400px);
		transform: translateX(-50%);
	}

	.sheet {
		position: absolute;
		top: 8px;
		right: 8px;
		bottom: 8px;
		left: 152px;
		overflow: hidden;
		border-radius: var(--radius-lg);
		background: var(--color-page);
	}

	.column {
		box-sizing: border-box;
		max-width: 480px;
		margin: 0 auto;
		padding: 32px 24px 0;
	}

	.turn {
		display: flex;
		justify-content: flex-end;
		margin-bottom: 20px;
	}

	.said {
		max-width: 80%;
		padding: 8px 12px;
		border-radius: var(--radius-xl);
		background: var(--fill-bg);
		font-size: var(--md-body-size, var(--text-body));
	}

	.chart {
		margin: 16px 0;
	}

	.bars {
		display: flex;
		align-items: flex-end;
		gap: 2px; /* design-ok: the space between a chart's bars */
		height: 64px;
	}

	.bar {
		flex: 1;
		border-radius: var(--radius-xs);
		background: color-mix(in srgb, var(--color-foreground) 22%, transparent);
	}

	/* Today's bar: the accent means now. */
	.bar.now {
		background: var(--color-primary);
	}

	.axis {
		display: flex;
		justify-content: space-between;
		margin-top: 4px;
		font-family: var(--font-mono); /* design-ok: a chart axis */
		font-size: 10px; /* design-ok: a chart's own tick labels may sit under the type scale */
		color: var(--color-foreground-subtle);
	}

	.phone {
		position: absolute;
		top: 16px;
		bottom: 0;
		left: 50%;
		width: min(300px, calc(100% - 32px));
		overflow: hidden;
		transform: translateX(-50%);
		border-radius: 28px 28px 0 0; /* design-ok: the corner of a phone's screen, not a control */
		background: var(--color-page);
		outline: 1px solid var(--color-border);
	}

	.phone .column {
		padding: 32px 20px 0;
	}

	/* A narrow pane drops the rail and gives the page the width. */
	@container (max-width: 480px) {
		.rail {
			display: none;
		}

		.home,
		.sheet {
			left: 8px;
		}

		.home {
			left: 0;
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.scene {
			transition: none;
		}
	}
</style>
