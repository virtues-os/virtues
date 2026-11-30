<!--
	Meet yourself, before the pass, when there is little to read: fewer than
	three of the last seven days have enough for a page, or nothing has come
	from an iPhone (GET /api/setup/readiness). It says which sources your
	server already has, a row for each that would add the most (your iPhone,
	your mail, your bank), and two ways on: Continue with what's here starts
	the pass now, and Skip for now goes into Virtues. After a skip the app
	shell starts the pass once there is enough, and says when Meet yourself
	is ready (MeetReadyNotice).

	It names sources, never how much of anything there is.
-->
<script module lang="ts">
	export type GateSource = "phone" | "mail" | "bank";
</script>

<script lang="ts">
	interface Props {
		/** The sources your server already has, in words: "your messages". */
		has: string[];
		/** What would add the most, in this order. */
		missing: GateSource[];
		onconnect: (source: GateSource) => void;
		oncontinue: () => void;
		onskip: () => void;
		/** Something has arrived to read. With nothing, a pass would find
		 *  nothing, so the page waits and says so. */
		canContinue?: boolean;
		busy?: boolean;
	}

	let { has, missing, onconnect, oncontinue, onskip, canContinue = true, busy = false }: Props = $props();

	const ROWS: Record<GateSource, { name: string; line: string }> = {
		phone: { name: "Your iPhone", line: "Your sleep, the places you went and your favorite photos" },
		mail: { name: "Your mail", line: "Who you write to, and what is on its way to you" },
		bank: { name: "Your bank", line: "Where your money went, by place and by week" },
	};

	function andList(items: string[]) {
		return items.length <= 1 ? (items[0] ?? "") : `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`;
	}
	const lead = $derived(
		has.length
			? `Meet yourself is written from your last week. So far your server has ${andList(has)}.`
			: "Meet yourself is written from your last week. Nothing has arrived yet. Your devices are still sending, and this page checks again as it comes in.",
	);
</script>

<div class="gate">
	<div class="gate-head">
		<svg class="gate-mark" aria-hidden="true" width="34" height="30" viewBox="0 0 34 30">
			<circle cx="17" cy="6" r="4.5" />
			<circle cx="7" cy="23" r="4.5" />
			<circle cx="27" cy="23" r="4.5" />
		</svg>
		<h1>Your server has little to read yet</h1>
		<p class="gate-lead">{lead}</p>
	</div>

	{#if missing.length}
		<ul class="lq gate-rows" aria-label="What would add the most">
			{#each missing as source (source)}
				<li>
					<span class="gate-words">
						<span class="gate-name">{ROWS[source].name}</span>
						<span class="gate-line">{ROWS[source].line}</span>
					</span>
					<button type="button" class="gate-btn" class:first={source === missing[0]} onclick={() => onconnect(source)} disabled={busy}>Connect</button>
				</li>
			{/each}
		</ul>
	{/if}

	<div class="gate-ways">
		<span class="gate-buttons">
			{#if canContinue}
				<button type="button" class="gate-way" onclick={oncontinue} disabled={busy}>Continue with what's here</button>
			{/if}
			<button type="button" class="gate-way" onclick={onskip} disabled={busy}>Skip for now</button>
		</span>
		<p class="gate-after">After a skip, your server writes each day as it ends, and Virtues tells you when Meet yourself is ready.</p>
	</div>
</div>

<style>
	.gate {
		box-sizing: border-box;
		min-height: 100vh;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 32px;
		padding: max(80px, calc(env(safe-area-inset-top) + 40px)) 16px 48px;
		color: var(--color-foreground);
		text-align: center;
	}
	.gate-head {
		display: flex;
		flex-direction: column;
		align-items: center;
		max-width: 640px;
	}
	.gate-mark circle {
		fill: var(--color-foreground);
	}
	h1 {
		margin: 24px 0 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: 44px;
		line-height: 52px;
	}
	.gate-lead {
		margin: 12px 0 0;
		font-size: var(--text-body);
		line-height: 24px;
		color: var(--color-foreground-muted);
	}
	.gate-rows {
		box-sizing: border-box;
		width: min(560px, 100%);
		margin: 0;
		padding: 4px 24px;
		list-style: none;
		border-radius: var(--radius-xl);
		text-align: left;
	}
	.gate-rows li {
		display: flex;
		align-items: center;
		gap: 16px;
		padding: 16px 0;
		border-bottom: 1px solid color-mix(in srgb, var(--color-foreground) 8%, transparent);
	}
	.gate-rows li:last-child {
		border-bottom: 0;
	}
	.gate-words {
		flex: 1;
		display: flex;
		flex-direction: column;
		gap: 4px;
		min-width: 0;
	}
	.gate-name {
		font-family: var(--font-serif);
		font-size: 20px;
		line-height: 26px;
	}
	.gate-line {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.gate-btn,
	.gate-way {
		flex: none;
		border-radius: var(--radius-full);
		border: 1px solid color-mix(in srgb, var(--color-foreground) 18%, transparent);
		background: color-mix(in srgb, var(--color-surface) 70%, transparent);
		color: var(--color-foreground);
		font-family: inherit;
		cursor: pointer;
	}
	.gate-btn {
		height: 36px;
		padding: 0 16px;
		font-size: var(--text-small);
	}
	.gate-btn.first {
		border-color: var(--color-foreground);
		background: var(--color-foreground);
		color: var(--color-background);
	}
	.gate-ways {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 12px;
		max-width: 560px;
	}
	.gate-buttons {
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: 12px;
	}
	.gate-way {
		height: 44px;
		padding: 0 22px;
		font-size: var(--text-body);
	}
	.gate-btn:disabled,
	.gate-way:disabled {
		opacity: 0.6;
		cursor: default;
	}
	.gate-after {
		margin: 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
</style>
