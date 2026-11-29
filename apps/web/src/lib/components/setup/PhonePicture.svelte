<!--
	The drawing beside the phone step's pairing code: a phone in one line
	weight, showing the app's own screen. Before the phone pairs, the screen
	it scans from (its Setup step's "Scan your server's code", with the frame
	it scans through). Once paired, the phone's own step, with a row per thing it can
	share and the word the server's streams support: On once that data is
	arriving, Not yet before. The drawing invents nothing the server does not
	report.

	Only the screen moves: it rises in when the drawing first shows and again
	when the phone pairs and the screen changes. Nothing inside it or around
	it animates on its own.
-->
<script lang="ts">
	let { paired, rows }: { paired: boolean; rows: { name: string; on: boolean }[] } = $props();
</script>

<div class="phone-picture" aria-hidden="true">
	<svg class="phone-picture-body" viewBox="0 0 160 330" fill="none" stroke="currentColor" stroke-width="1.5">
		<rect x="0.75" y="0.75" width="158.5" height="328.5" rx="32" />
	</svg>
	{#key paired}
		<div class="phone-picture-screen">
			{#if paired}
				<span class="phone-picture-title">Connect this iPhone</span>
				<span class="phone-picture-rows">
					{#each rows as r (r.name)}
						<span class="phone-picture-row">
							<span>{r.name}</span>
							<span class="phone-picture-state" class:on={r.on}>{r.on ? "On" : "Not yet"}</span>
						</span>
					{/each}
				</span>
			{:else}
				<span class="phone-picture-title">Scan your server's code</span>
				<svg class="phone-picture-scan" viewBox="0 0 88 88" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
					<path d="M2 22V8a6 6 0 0 1 6-6h14 M66 2h14a6 6 0 0 1 6 6v14 M86 66v14a6 6 0 0 1-6 6H66 M22 86H8a6 6 0 0 1-6-6V66" />
				</svg>
			{/if}
		</div>
	{/key}
</div>

<style>
	.phone-picture {
		position: relative;
		width: 160px;
		height: 330px;
		color: var(--color-foreground);
	}
	.phone-picture-body {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
	}
	.phone-picture-screen {
		position: absolute;
		inset: 32px 20px 24px;
		display: flex;
		flex-direction: column;
		animation: phone-rise 0.4s var(--ease-premium) backwards;
	}
	.phone-picture-title {
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 24px;
		text-wrap: balance;
	}
	.phone-picture-scan {
		align-self: center;
		width: 88px;
		height: 88px;
		margin-top: 64px;
	}
	.phone-picture-rows {
		display: flex;
		flex-direction: column;
		margin-top: 24px;
	}
	.phone-picture-row {
		display: flex;
		justify-content: space-between;
		align-items: baseline;
		gap: 8px;
		padding: 8px 0;
		border-bottom: 1px solid var(--color-border-subtle);
		font-size: var(--text-small);
		line-height: 20px;
	}
	.phone-picture-state {
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
	}
	.phone-picture-state.on {
		color: var(--color-foreground);
	}

	@keyframes phone-rise {
		from {
			opacity: 0;
			transform: translateY(8px);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.phone-picture-screen {
			animation: none;
		}
	}
</style>
