<!--
	Welcome's sheet: ten pieces of an invented week (life.ts) lie scattered on
	it. Picking an answer flies the pieces that answer uses to their places in
	a picture, where they shrink into dots, melt into a chart or photo, or
	turn into points of light, and the rest leave. Each picture then draws
	itself:

	  - Insights: nights after a morning walk against other nights, and the
	    three short nights that began a hard week.
	  - Days: the day as a timeline beside its written page.
	  - Threads: the threads the person keeps, by week, and what the server
	    caught that is on no thread.
	  - Numbers: ninety days of resting heart rate with life pinned to it,
	    and six measures against their usual range.
	  - Ownership: the sheet goes dark and every piece gathers into the ∴.

	The week is invented and belongs to Nick, a made-up person, so the
	captions name him rather than "you", and a quiet "An example week ·
	Nick" sits over the sheet at every size. The ownership picture shows no
	week, so the label is hidden there (it keeps its space).

	The sheet is drawn in its own 672 x 720 frame and scaled to fit the room
	it is given. Below three quarters (a phone) its 12-13px labels would
	land under 10px, so they hide and the picture's shapes and larger lines
	stay; the screen-reader label still says all of it. Motion follows design.md: arriving on --ease-premium,
	leaving on --ease-exit and quicker, nothing loops. Reduced motion shows
	each picture at once, with no travel.

	The pieces are slips of paper laid on the sheet, so they keep a soft
	shadow, the one exception to design.md's no-shadow rule on this page.
-->
<script lang="ts">
	import Icon from '$lib/components/Icon.svelte';
	import type { StartWith } from '$lib/settings/startWith';
	import {
		DINNER_PHOTO,
		OWNED,
		PIECES,
		SHEET_H,
		SHEET_W,
		TARGETS,
		caught,
		dayBlocks,
		hero,
		low,
		MARK_CENTER,
		sparks,
		strip,
		threads,
		tiles,
		weeks,
		type PieceId,
	} from './life';

	interface Props {
		pick: StartWith | null;
		/** The pick before this one, if any. */
		prev: StartWith | null;
		/** Seconds before the sheet and its pieces arrive. */
		at?: number;
		/** Seconds before the picture of `pick` starts to draw: during the
		 *  page's opening, after the sheet is up; once someone picks, at once. */
		pictureAt?: number;
		/** The most height the sheet may take, in pixels. */
		maxHeight?: number;
	}

	let { pick, prev, at = 0, pictureAt = 0, maxHeight = SHEET_H }: Props = $props();

	/** The example label over the sheet: its 16px line and the 8px under it. */
	const CAPTION_H = 24;

	let avail = $state(0);
	const scale = $derived(Math.max(0, Math.min(avail / SHEET_W, (maxHeight - CAPTION_H) / SHEET_H, 1.2)));
	/** Too small for the sheet's 12-13px labels to read. */
	const small = $derived(scale < 0.75);

	// The first picture fades its pieces out from full; later ones bring
	// back a piece the last picture had dissolved.
	const variant = $derived(prev ? 'b' : 'a');

	const ARRIVE = 'var(--ease-premium)';
	const EXIT = 'var(--ease-exit)';

	const frags = $derived(
		PIECES.map((p, k) => {
			const plan = pick ? TARGETS[pick] : null;
			const target = plan?.[p.id];
			let x = p.x;
			let y = p.y;
			let r = p.r;
			let s = 1;
			let o = 1;
			let tr = `transform .6s ${ARRIVE}, opacity .2s ${EXIT}`;
			let leave = '';
			let delay = 0;
			if (plan && target) {
				delay = Object.keys(plan).indexOf(p.id) * 0.04;
				({ x, y } = target);
				r = 0;
				s = target.scale;
				tr = `transform .6s ${ARRIVE} ${delay.toFixed(2)}s, opacity .2s ${EXIT}`;
				leave = `${target.leave}-${variant}`;
			} else if (plan) {
				// Leaving is quicker than arriving. A piece the last picture
				// already dissolved hides at once, so it can't flash back.
				s = 0.96;
				o = 0;
				tr = variant === 'a' ? `transform .2s ${EXIT}, opacity .2s ${EXIT}` : 'transform 0s, opacity 0s';
			}
			return {
				...p,
				transform: `translate(${(x - p.w / 2).toFixed(1)}px, ${(y - p.h / 2).toFixed(1)}px) rotate(${r}deg) scale(${s})`,
				o,
				tr,
				leave,
				delay,
				land: at + 0.2 + k * 0.04,
			};
		}),
	);

	const s = (n: number) => `${n}s`;

	/** Where pieces overlap, this one lies on top: the later, the higher. */
	const STACK: PieceId[] = ['dinner', 'invite', 'text', 'sleep', 'card', 'map', 'hr', 'reminder', 'heard', 'mail'];
	const stacked = $derived([...frags].sort((a, b) => STACK.indexOf(a.id) - STACK.indexOf(b.id)));

	/** What the sheet shows, for a screen reader: it is one picture. */
	const LABELS: Record<StartWith | 'none', string> = {
		none: 'Pieces of an example week: a dinner photo, messages, a reminder, sleep and heart rate, a walk and a card payment.',
		insights:
			'An example insight: on mornings Nick walks before nine, he sleeps about forty minutes longer, shown night by night.',
		days: 'An example day page: the day as a timeline beside a written account of it and a photo from dinner.',
		threads:
			'Example threads by week with what is next on each, and things Virtues caught that are on no thread.',
		numbers: 'Ninety days of example resting heart rate against its usual range, and six other measures.',
		ownership: `The pieces gather into the Virtues mark. ${OWNED.join(' ')} Yours to keep, move, or delete.`,
	};
</script>

{#snippet piece(id: PieceId)}
	{#if id === 'dinner'}
		<div class="photo"><img src={DINNER_PHOTO} alt="Friends around a dinner table" /></div>
	{:else if id === 'invite'}
		<div class="slip">
			<span class="lbl">Invite · Tue 7:30 pm</span>
			<span class="serif t18">Dinner at Maya's</span>
		</div>
	{:else if id === 'text'}
		<div class="slip">
			<span class="lbl">David · 9:14 am</span>
			<span class="serif t18">Did you book Alfama yet?</span>
		</div>
	{:else if id === 'sleep'}
		<div class="slip top">
			<span class="lbl">Sleep</span>
			<span class="serif t22">7 h 14</span>
			<svg aria-hidden="true" width="136" height="16" viewBox="0 0 136 16">
				<polyline
					class="trace"
					points="0,3 14,3 14,10 30,10 30,14 46,14 46,7 62,7 62,12 84,12 84,5 98,5 98,11 118,11 118,3 136,3"
				/>
			</svg>
		</div>
	{:else if id === 'heard'}
		<div class="slip">
			<span class="lbl">Recording · Sat 9:40 pm</span>
			<span class="serif t18">…forgot the laundry again, I'll do it Sunday.</span>
		</div>
	{:else if id === 'hr'}
		<div class="slip top">
			<span class="lbl">Resting heart rate</span>
			<span class="row">
				<span class="serif t22">56</span>
				<svg aria-hidden="true" width="112" height="32" viewBox="0 0 112 32">
					<polyline
						class="trace"
						points="0,18 20,18 26,15 32,18 40,18 46,4 52,28 58,18 74,18 80,15 86,18 94,18 100,6 106,26 112,18"
					/>
				</svg>
			</span>
		</div>
	{:else if id === 'map'}
		<div class="slip map">
			<svg role="img" aria-label="The river path walk traced on a map" width="216" height="144" viewBox="0 0 216 144">
				<path class="river" d="M-8 92 C 40 72, 70 104, 116 78 S 186 40, 224 52" />
				<path class="street" d="M-8 24 L 224 44 M 56 -8 L 40 152 M 148 -8 L 166 152" />
				<path class="route" d="M 28 66 C 52 56, 74 82, 104 66 S 156 34, 184 40" />
				<circle class="route-start" cx="28" cy="66" r="3.5" />
				<circle class="route-end" cx="184" cy="40" r="3.5" />
			</svg>
			<span class="lbl map-label">River path · 52 min</span>
		</div>
	{:else if id === 'card'}
		<div class="slip">
			<span class="lbl">Card · Tue 10:12 am</span>
			<span class="row spread"><span class="serif t18">Café Rosa</span><span class="serif t18">$14.20</span></span>
		</div>
	{:else if id === 'mail'}
		<div class="slip">
			<span class="lbl">Mail · Garage</span>
			<span class="serif t18">Car due for an oil change.</span>
		</div>
	{:else if id === 'reminder'}
		<div class="slip">
			<span class="lbl">Reminder</span>
			<span class="serif t18">Call the landlord Friday</span>
		</div>
	{/if}
{/snippet}

<div class="fit" bind:clientWidth={avail}>
	<p class="example rise6" class:away={pick === 'ownership'} style:--d={s(at)}>An example week · Nick</p>
	<div
		class="sheet rise6"
		role="img"
		aria-label={LABELS[pick ?? 'none']}
		class:dark={pick === 'ownership'}
		class:small
		style:width="{SHEET_W * scale}px"
		style:height="{SHEET_H * scale}px"
		style:--d={s(at)}
	>
		<div class="stage" style:transform="scale({scale})" style:--o={s(pictureAt)}>
			{#if !pick && !small}
				<!-- Below three quarters the line is too small to read, and the
				     answers beside or under the sheet say the same. -->
				<span class="serif empty fade5" style:--d={s(at + 0.6)}>Pick an answer to see what Virtues makes of a week like this.</span>
			{:else if pick === 'days'}
				<div class="layer">
					<span class="lbl rise4" style="left: 40px; top: 48px" style:--d=".1s">Tuesday, November 10</span>
					<span class="serif t36 rise5" style="left: 40px; width: 592px; top: 72px" style:--d=".16s"
						>Dinner with old friends. The canoe story, again.</span
					>
					<svg
						role="img"
						aria-label="The day as a timeline, from waking at 7:40 to dinner at Maya's until 22:45"
						width="240"
						height="720"
						viewBox="0 0 240 720"
						class="abs"
					>
						{#each dayBlocks as b, i (i)}
							<g class="fade3" style:--d={s(b.d)}>
								<rect x="40" y={b.y} width="8" height={b.h} rx="4" class="blk {b.kind}" />
								{#if b.lit}
									<rect x="40" y={b.y} width="8" height={b.h} rx="4" class="blk lit fade3" style:--d={s(b.lit)} />
								{/if}
								<text x="60" y={b.ty}
									><tspan class="blk-label" class:muted={b.kind === 'muted'}>{b.label}</tspan><tspan
										dx="6"
										class="blk-time">{b.time}</tspan
									></text
								>
							</g>
						{/each}
					</svg>
					<img
						src={DINNER_PHOTO}
						alt="Friends around a dinner table"
						class="day-photo fade4"
						style:--d=".62s"
					/>
					<span class="serif t22 prose rise5" style:--d=".24s"
						>Nick walked the <span class="ref" style:--d=".55s">river path</span> before nine, stopped at
						<span class="ref" style:--d=".59s">Café Rosa</span>, and dinner at
						<span class="ref" style:--d=".63s">Maya's</span> ran late. The canoe story came out again.</span
					>
				</div>
			{:else if pick === 'numbers'}
				<div class="layer nums">
					<span class="serif t48 fade3" style="left: 40px; top: 40px" style:--d=".55s">56</span>
					<span class="t13 quiet rise4" style="left: 40px; top: 96px" style:--d=".1s"
						>Resting heart rate · 4 below his normal</span
					>
					{#each tiles as tile (tile.label)}
						<div class="tile" style:left="{tile.x}px" style:top="{tile.y}px">
							<span class="lbl rise4" style:--d={s(tile.d)}>{tile.label}</span>
							<span class="serif t22 fade3" style:--d={s(tile.dv)}>{tile.value}</span>
							<span class="lbl rise4" style:--d={s(tile.d)}>{tile.note}</span>
						</div>
					{/each}
					<svg
						role="img"
						aria-label="Ninety days of resting heart rate against his usual range, with a packing week, a week off and getting back to running marked"
						width="672"
						height="720"
						viewBox="0 0 672 720"
						class="abs"
					>
						<rect x="40" y={hero.by} width="552" height={hero.bh} class="usual band" style:--d=".1s" />
						<polyline points={hero.line} class="line draw11" style:--d=".15s" />
						{#each hero.notes as a (a.label)}
							<g class="fade3" style:--d={s(a.d)}>
								<line x1={a.x} y1={a.y1} x2={a.x} y2={a.y2} class="pin" />
								<circle cx={a.x} cy={a.py} r="2.5" class="ink-fill" />
								<text x={a.x} y={a.ty} class="t12 ink-fill" text-anchor="middle">{a.label}</text>
							</g>
						{/each}
						<circle cx="592" cy={hero.ty} r="4" class="accent-fill pop3" style:--d="1.2s" />
						<text x="604" y={hero.tly} class="t13 accent-fill fade3" style:--d="1.2s">56</text>
						{#each hero.dates as date (date.label)}
							<text x={date.x} y="320" class="t12 quiet-fill fade3" text-anchor={date.anchor} style:--d=".2s"
								>{date.label}</text
							>
						{/each}
						{#each tiles as tile (tile.label)}
							<rect x={tile.x} y={tile.by} width="176" height={tile.bh} class="usual band" style:--d={s(tile.d)} />
							<polyline points={tile.line} class="line thin draw10" style:--d={s(tile.d)} />
							<circle cx={tile.tx} cy={tile.ty} r="3" class="accent-fill pop3" style:--d={s(tile.dt)} />
						{/each}
					</svg>
				</div>
			{:else if pick === 'threads'}
				<div class="layer">
					<span class="t13 quiet rise4" style="left: 40px; top: 40px" style:--d=".05s">Threads, by week</span>
					<svg aria-hidden="true" width="672" height="720" viewBox="0 0 672 720" class="abs">
						{#each weeks as w (w.label)}
							<text x={w.x} y="56" class="t12 week fade3" text-anchor="middle" style:--d={s(w.d)}>{w.label}</text>
						{/each}
						{#each threads as th (th.name)}
							<line x1={th.x1} y1={th.y} x2={th.x2} y2={th.y} class="span draw7" style:--d={s(th.d)} />
							{#each th.dots as p, i (i)}
								<circle cx={p.x} cy={th.y} r="3.5" class="ink-fill fade25" style:--d={s(p.d)} />
							{/each}
							<circle cx={th.nx} cy={th.y} r="5" class="accent-fill pop3" style:--d={s(th.dn)} />
							{#if th.evidence}
								<text x={th.nx} y={th.ly} class="t13 quiet-fill fade3" text-anchor="end" style:--d={s(th.dn)}
									>{th.evidence}</text
								>
							{/if}
						{/each}
					</svg>
					{#each threads as th (th.name)}
						<div class="thread rise4" style:top="{th.top}px" style:--d={s(th.d)}>
							<span class="serif t18">{th.name}</span>
							<span class="t13 quiet">Next · {th.next}</span>
						</div>
					{/each}
					<span class="t13 quiet rise4" style="left: 40px; top: 400px" style:--d=".4s">And what Virtues caught</span>
					{#each caught as c (c.what)}
						<div class="caught rise4" style:top="{c.y}px" style:--d={s(c.d)}>
							<span class="caught-icon"><Icon icon={c.icon} width={20} height={20} /></span>
							<span class="col">
								<span class="serif-ui t18">{c.what}</span>
								<span class="t13 quiet">{c.source}</span>
							</span>
						</div>
					{/each}
				</div>
			{:else if pick === 'insights'}
				<div class="layer">
					<span class="serif t36 insight rise5" style:--d=".1s"
						>On mornings Nick <span class="mark-hl" style:--d=".7s">walks before nine</span>, he sleeps about
						forty minutes longer.</span
					>
					<svg
						role="img"
						aria-label="Each night as a dot by sleep length. Nights after a walk before nine sit about forty minutes to the right of other nights."
						width="672"
						height="720"
						viewBox="0 0 672 720"
						class="abs"
					>
						<text x="40" y="240" class="t13 ink-fill fade3" style:--d=".2s">After a walk before nine</text>
						<text x="40" y="304" class="t13 ink-fill fade3" style:--d=".24s">Other mornings</text>
						<line x1="216" y1="336" x2="616" y2="336" class="rule fade3" style:--d=".2s" />
						{#each strip.ticks as tk (tk.label)}
							<g class="fade3" style:--d=".24s">
								<line x1={tk.x} y1="336" x2={tk.x} y2="340" class="tick" />
								<text x={tk.x} y="356" class="t12 quiet-fill" text-anchor="middle">{tk.label}</text>
							</g>
						{/each}
						{#each strip.dots as p, i (i)}
							<circle cx={p.x} cy={p.y} r="4.5" class="pop25" style:fill={p.color} style:--d={s(p.d)} />
						{/each}
						<g class="fade3" style:--d="1.05s">
							<line x1={strip.xa} y1="220" x2={strip.xa} y2="252" class="median" />
							<line x1={strip.xb} y1="284" x2={strip.xb} y2="316" class="median" />
							<path d={strip.bracket} class="bracket" />
							<text x={strip.lx} y="272" class="t13 ink-fill">+ 40 min</text>
						</g>
						<line x1="40" y1="416" x2="632" y2="416" class="rule fade3" style:--d="1.1s" />
						<rect x="40" y={low.by} width="592" height={low.bh} class="usual band" style:--d="1.2s" />
						{#each low.dots as p, i (i)}
							<circle cx={p.x} cy={p.y} r="3.5" class="fade2" style:fill={p.color} style:--d={s(p.d)} />
						{/each}
						<text x="40" y="560" class="t12 quiet-fill fade3" style:--d="1.3s">Oct 12</text>
						<text x="632" y="560" class="t12 quiet-fill fade3" text-anchor="end" style:--d="1.3s">Nov 10</text>
					</svg>
					<span class="t13 quiet rise4" style="left: 40px; top: 368px" style:--d=".95s"
						>From his own nights, against his normal. See <span class="ref" style:--d="1.05s">Nov 3</span>,
						<span class="ref" style:--d="1.09s">Nov 8</span> and <span class="ref" style:--d="1.13s">Nov 10</span>.</span
					>
					<span class="serif t18 rise4" style="left: 40px; top: 440px" style:--d="1.15s"
						>His harder weeks start with three short nights.</span
					>
					<span class="t13 quiet rise4" style="left: 40px; top: 576px" style:--d="1.35s"
						>Most recently, <span class="ref" style:--d="1.45s">the week of Oct 19</span>.</span
					>
				</div>
			{:else if pick === 'ownership'}
				<div class="layer front">
					<svg role="img" aria-label="Every piece gathers into the Virtues mark" width="672" height="720" viewBox="0 0 672 720" class="abs">
						<g class="spin" style:transform-origin="{MARK_CENTER[0]}px {MARK_CENTER[1]}px">
							{#each sparks as sp, i (i)}
								<circle
									cx={sp.nx}
									cy={sp.ny}
									r="10"
									class="spark"
									style:--dx="{sp.dx}px"
									style:--dy="{sp.dy}px"
									style:--d={s(sp.d)}
								/>
							{/each}
						</g>
					</svg>
					<div class="owned">
						{#each OWNED as line, i (line)}
							<span class="serif t22 owned-line rise5" style:--d={s(2.3 + i * 0.1)}>{line}</span>
						{/each}
						<span class="serif t36 keep rise6" style:--d="2.75s">Yours to keep, move, or delete.</span>
					</div>
				</div>
			{/if}

			{#each stacked as f (f.id)}
				<div
					class="frag"
					style:width="{f.w}px"
					style:height="{f.h}px"
					style:transform={f.transform}
					style:opacity={f.o}
					style:transition={f.tr}
				>
					<div class="land" style:--d={s(f.land)}>
						{#key pick}
							<div class="leave {f.leave}" style:--d={s(f.delay)}>
								{@render piece(f.id)}
							</div>
						{/key}
					</div>
				</div>
			{/each}
		</div>
	</div>
</div>

<style>
	/* The sheet and its caption sit against the frame's right edge, so the
	   margin there matches the one on the left when height limits the scale. */
	.fit {
		display: grid;
		justify-content: end;
		width: 100%;
	}
	/* Outside the scaled stage, so it reads at its own size at every scale. */
	.example {
		margin: 0 0 8px;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
	}
	.example.away {
		visibility: hidden;
	}
	.sheet.small .lbl,
	.sheet.small .t12,
	.sheet.small .t13,
	.sheet.small .blk-time {
		visibility: hidden;
	}
	.sheet {
		position: relative;
		box-sizing: border-box;
		overflow: hidden;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background-color: var(--color-surface);
		/* Leaving the dark sheet is quicker than going dark. */
		transition:
			background-color 0.2s var(--ease-exit),
			border-color 0.2s var(--ease-exit);
	}
	.sheet.dark {
		background-color: var(--color-foreground);
		border-color: var(--color-foreground);
		transition:
			background-color 0.6s var(--ease-premium),
			border-color 0.6s var(--ease-premium);
	}
	.stage {
		position: absolute;
		left: 0;
		top: 0;
		width: 672px;
		height: 720px;
		transform-origin: 0 0;
		color: var(--color-foreground);
		font-family: var(--font-sans);
		font-variant-numeric: lining-nums tabular-nums;
	}
	.stage :global(svg text) {
		font-family: var(--font-sans);
	}
	.abs {
		position: absolute;
		left: 0;
		top: 0;
	}
	.layer {
		position: absolute;
		inset: 0;
		z-index: 1;
	}
	.layer.front {
		z-index: 3;
	}
	.layer > span {
		position: absolute;
	}

	/* Type, on design.md's steps, except the 48px figure, which matches the
	   48px question beside it (above the scale's 36; the owner's call). */
	.serif {
		font-family: var(--font-serif);
		font-weight: 400;
	}
	/* Serif beside an icon (design.md, "Type"). */
	.serif-ui {
		font-family: var(--font-serif-ui);
		font-weight: 400;
	}
	.lbl {
		font-size: 12px;
		line-height: 16px;
		color: var(--color-foreground-subtle);
	}
	.t12 {
		font-size: 12px;
	}
	.t13 {
		font-size: 13px;
		line-height: 20px;
	}
	.t18 {
		font-size: 18px;
		line-height: 24px;
	}
	.t22 {
		font-size: 22px;
		line-height: 28px;
	}
	.t36 {
		font-size: 36px;
		line-height: 40px;
	}
	.t48 {
		font-size: 48px;
		line-height: 56px;
	}
	.quiet {
		color: var(--color-foreground-subtle);
	}
	.quiet-fill {
		fill: var(--color-foreground-subtle);
	}
	.ink-fill {
		fill: var(--color-foreground);
	}
	.accent-fill {
		fill: var(--color-primary);
	}

	.empty {
		position: absolute;
		left: 40px;
		top: 36px;
		z-index: 3;
		font-size: 18px;
		line-height: 24px;
		color: var(--color-foreground-subtle);
	}

	/* The pieces. */
	.frag {
		position: absolute;
		left: 0;
		top: 0;
		z-index: 2;
	}
	.land,
	.leave {
		width: 100%;
		height: 100%;
	}
	.land {
		/* Landing is timed from the page's opening, not from the picture. */
		animation: land 0.6s var(--ease-premium) var(--d, 0s) both;
	}
	.slip {
		box-sizing: border-box;
		width: 100%;
		height: 100%;
		display: flex;
		flex-direction: column;
		justify-content: center;
		gap: 4px;
		padding: 0 16px;
		background: var(--color-surface);
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		/* design-ok: a paper slip laid on the sheet, in the Welcome design the owner chose */
		box-shadow: 0 1px 2px color-mix(in srgb, var(--color-foreground) 4%, transparent), 0 8px 24px color-mix(in srgb, var(--color-foreground) 6%, transparent);
	}
	.slip.top {
		justify-content: flex-start;
		padding: 12px 16px;
	}
	.slip.map {
		position: relative;
		overflow: hidden;
		padding: 0;
	}
	.slip.map svg {
		position: absolute;
		inset: 0;
	}
	.map-label {
		position: absolute;
		left: 16px;
		bottom: 12px;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 12px;
	}
	.row.spread {
		justify-content: space-between;
		align-items: baseline;
	}
	.trace {
		fill: none;
		stroke: var(--color-foreground-subtle);
		stroke-width: 1.5;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	.route {
		fill: none;
		stroke: var(--color-foreground);
		stroke-width: 1.5;
		stroke-linecap: round;
	}
	.river {
		fill: none;
		stroke: var(--color-surface-elevated);
		stroke-width: 20;
	}
	.street {
		stroke: var(--color-border-subtle);
		stroke-width: 1;
	}
	.route-start {
		fill: var(--color-surface);
		stroke: var(--color-foreground);
		stroke-width: 1.5;
	}
	.route-end {
		fill: var(--color-foreground);
	}
	.photo {
		box-sizing: border-box;
		width: 100%;
		height: 100%;
		border-radius: var(--radius-xl);
		overflow: hidden;
		/* design-ok: a photo laid on the sheet, in the Welcome design the owner chose */
		box-shadow: 0 0 0 1px color-mix(in srgb, var(--color-foreground) 6%, transparent), 0 8px 24px color-mix(in srgb, var(--color-foreground) 8%, transparent);
	}
	.photo img {
		display: block;
		width: 100%;
		height: 100%;
		object-fit: cover;
	}

	/* Days. */
	.blk {
		stroke: none;
	}
	.blk.event {
		fill: var(--color-border-strong);
	}
	.blk.muted {
		fill: var(--color-border-subtle);
	}
	.blk.unknown {
		fill: none;
		stroke: var(--color-border-strong);
		stroke-width: 1;
		stroke-dasharray: 3 3;
	}
	.blk.lit {
		fill: var(--color-primary);
	}
	.blk-label {
		font-size: 13px;
		fill: var(--color-foreground);
	}
	.blk-label.muted {
		fill: var(--color-foreground-subtle);
	}
	.blk-time {
		font-size: 12px;
		fill: var(--color-foreground-subtle);
	}
	.day-photo {
		position: absolute;
		left: 272px;
		top: 192px;
		width: 360px;
		height: 184px;
		display: block;
		object-fit: cover;
		border-radius: var(--radius-xl);
	}
	.layer > .prose {
		left: 272px;
		top: 400px;
		width: 360px;
		line-height: 32px;
	}

	/* A reference in the example. Nothing here is pressable, so it stays in
	   ink and only a hairline arrives as the sentence lands. */
	.ref {
		border-bottom: 1px solid transparent;
		animation: refin 0.3s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}

	/* Numbers. */
	.tile {
		position: absolute;
		width: 176px;
		display: flex;
		flex-direction: column;
	}
	.tile > :global(* + *) {
		margin-top: 4px;
	}
	.usual {
		fill: color-mix(in srgb, var(--color-foreground) 6%, transparent);
	}
	.line {
		fill: none;
		stroke: var(--color-foreground);
		stroke-width: 1.5;
		stroke-linecap: round;
		stroke-linejoin: round;
		stroke-dasharray: 1200;
	}
	.line.thin {
		stroke-width: 1.25;
	}
	.pin {
		stroke: var(--color-border-strong);
		stroke-width: 1;
	}

	/* Threads. */
	.week {
		fill: var(--color-foreground-subtle);
	}
	.span {
		stroke: var(--color-border-strong);
		stroke-width: 1;
		stroke-dasharray: 1200;
	}
	.thread {
		position: absolute;
		left: 40px;
		width: 256px;
		display: flex;
		flex-direction: column;
	}
	.caught {
		position: absolute;
		left: 40px;
		width: 592px;
		display: flex;
		gap: 16px;
		align-items: flex-start;
	}
	/* As tall as the first line, so the icon sits beside it. */
	.caught-icon {
		flex: none;
		display: flex;
		align-items: center;
		height: 24px;
		color: var(--color-foreground-subtle);
	}
	.col {
		display: flex;
		flex-direction: column;
	}

	/* Insights. */
	.layer > .insight {
		left: 40px;
		right: 40px;
		top: 48px;
		line-height: 44px;
	}
	.mark-hl {
		background-image: linear-gradient(transparent 54%, var(--color-highlight) 54%);
		background-repeat: no-repeat;
		background-size: 0% 100%;
		animation: hl 0.5s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.rule {
		stroke: var(--color-border);
		stroke-width: 1;
	}
	.tick {
		stroke: var(--color-border-strong);
		stroke-width: 1;
	}
	.median {
		stroke: var(--color-foreground);
		stroke-width: 1.5;
		stroke-linecap: round;
	}
	.bracket {
		fill: none;
		stroke: var(--color-foreground);
		stroke-width: 1;
		stroke-linejoin: round;
	}

	/* Ownership. */
	.spin {
		animation: spin 1s var(--ease-premium) 1.3s both;
	}
	.spark {
		fill: var(--color-surface);
		transform: translate(var(--dx), var(--dy));
		animation:
			fade 0.2s linear calc(var(--d, 0s) + var(--o, 0s)) both,
			home 1s var(--ease-premium) 1.3s both;
	}
	.owned {
		position: absolute;
		left: 40px;
		right: 40px;
		top: 344px;
		display: flex;
		flex-direction: column;
		align-items: center;
		text-align: center;
		color: var(--color-surface);
	}
	.owned-line {
		line-height: 32px;
		color: color-mix(in srgb, var(--color-surface) 72%, transparent);
	}
	.keep {
		margin-top: 24px;
		line-height: 44px;
	}

	/* Motion. Each class names its own duration, so a nested element never
	   takes its parent's; each element sets its own delay in --d. */
	.rise4 {
		animation: rise 0.4s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.rise5 {
		animation: rise 0.5s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.rise6 {
		animation: rise 0.6s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.fade2 {
		animation: fade 0.2s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.fade25 {
		animation: fade 0.25s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.fade3 {
		animation: fade 0.3s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.fade4 {
		animation: fade 0.4s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.fade5 {
		animation: fade 0.5s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.pop25,
	.pop3 {
		transform-box: fill-box;
		transform-origin: center;
		animation: pop 0.3s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.pop25 {
		animation-duration: 0.25s;
	}
	.band {
		transform-box: fill-box;
		transform-origin: left;
		animation: band 0.5s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.draw7 {
		animation: draw 0.7s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.draw10 {
		animation: draw 1s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.draw11 {
		animation: draw 1.1s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.shrink-a {
		animation: shrink-a 1.2s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.shrink-b {
		animation: shrink-b 1.2s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.melt-a {
		animation: melt-a 1.2s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.melt-b {
		animation: melt-b 1.2s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.spark-a {
		animation: spark-a 1.1s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}
	.spark-b {
		animation: spark-b 1.1s var(--ease-premium) calc(var(--d, 0s) + var(--o, 0s)) both;
	}

	@keyframes rise {
		from {
			opacity: 0;
			transform: translateY(8px);
		}
		to {
			opacity: 1;
			transform: translateY(0);
		}
	}
	@keyframes fade {
		from {
			opacity: 0;
		}
		to {
			opacity: 1;
		}
	}
	@keyframes land {
		from {
			opacity: 0;
			transform: translateY(16px);
		}
		to {
			opacity: 1;
			transform: translateY(0);
		}
	}
	@keyframes draw {
		from {
			stroke-dashoffset: 1200;
		}
		to {
			stroke-dashoffset: 0;
		}
	}
	@keyframes band {
		from {
			transform: scaleX(0);
		}
		to {
			transform: scaleX(1);
		}
	}
	@keyframes pop {
		from {
			opacity: 0;
			transform: scale(0.4);
		}
		to {
			opacity: 1;
			transform: scale(1);
		}
	}
	@keyframes refin {
		from {
			border-bottom-color: transparent;
		}
		to {
			border-bottom-color: color-mix(in srgb, var(--color-foreground) 40%, transparent);
		}
	}
	@keyframes hl {
		from {
			background-size: 0% 100%;
		}
		to {
			background-size: 100% 100%;
		}
	}
	@keyframes spin {
		from {
			transform: rotate(-150deg);
		}
		to {
			transform: rotate(0deg);
		}
	}
	@keyframes home {
		to {
			transform: translate(0px, 0px);
		}
	}
	@keyframes shrink-a {
		0% {
			opacity: 1;
			transform: scale(1);
		}
		70% {
			opacity: 1;
			transform: scale(1);
		}
		100% {
			opacity: 0;
			transform: scale(0.08);
		}
	}
	@keyframes shrink-b {
		0% {
			opacity: 0;
			transform: scale(1);
		}
		18% {
			opacity: 1;
		}
		70% {
			opacity: 1;
			transform: scale(1);
		}
		100% {
			opacity: 0;
			transform: scale(0.08);
		}
	}
	@keyframes melt-a {
		0% {
			opacity: 1;
		}
		70% {
			opacity: 1;
		}
		100% {
			opacity: 0;
		}
	}
	@keyframes melt-b {
		0% {
			opacity: 0;
		}
		18% {
			opacity: 1;
		}
		70% {
			opacity: 1;
		}
		100% {
			opacity: 0;
		}
	}
	@keyframes spark-a {
		0% {
			opacity: 1;
			transform: scale(1);
			filter: brightness(1) invert(0);
		}
		50% {
			opacity: 1;
			transform: scale(1);
			filter: brightness(1) invert(0);
		}
		80% {
			opacity: 1;
			transform: scale(0.1);
			filter: brightness(0) invert(1);
		}
		100% {
			opacity: 0;
			transform: scale(0.1);
			filter: brightness(0) invert(1);
		}
	}
	@keyframes spark-b {
		0% {
			opacity: 0;
			transform: scale(1);
			filter: brightness(1) invert(0);
		}
		20% {
			opacity: 1;
		}
		50% {
			opacity: 1;
			transform: scale(1);
			filter: brightness(1) invert(0);
		}
		80% {
			opacity: 1;
			transform: scale(0.1);
			filter: brightness(0) invert(1);
		}
		100% {
			opacity: 0;
			transform: scale(0.1);
			filter: brightness(0) invert(1);
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.frag {
			transition-duration: 0s !important;
			transition-delay: 0s !important;
		}
		.example,
		.sheet,
		.sheet :global(*) {
			animation-duration: 0.01s !important;
			animation-delay: 0s !important;
		}
	}
</style>
