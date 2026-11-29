<script lang="ts">
	/**
	 * Settings · Move your server (/virtues/move): moving your server to
	 * another computer, in any direction.
	 *
	 * The move is not built yet (agents/plan/macos-server-plan.md, "The
	 * guided move" and slice 7). This page says what a move will do and shows
	 * where it will start. The button is disabled and the page calls nothing,
	 * so nothing here can start a move. When slice 7 ships, this page becomes
	 * its Settings entry.
	 */
	import SettingsPage from './SettingsPage.svelte';
	import Button from '$lib/components/Button.svelte';
</script>

<SettingsPage
	title="Move your server"
	lede="Copy your server to another computer, and your devices follow it there."
	back={{ route: '/virtues/system', label: 'Your server' }}
>
	<section class="group">
		<h2 class="settings-label">How a move works</h2>
		<p class="settings-sub">
			You install Virtues on the new computer, then enter the code it shows on this page. Both computers need to be
			on the same network. Your server copies everything to the new computer and checks the copy.
		</p>
		<p class="settings-sub">
			Your phone and your other devices keep any new data during the move and send it when the move ends. They
			follow your server to the new computer without pairing again.
		</p>
		<p class="settings-sub">
			The old computer keeps a stopped copy until you remove it. If something is wrong, undo brings that copy back.
		</p>
	</section>

	<section class="group">
		<h2 class="settings-label">Which computers you can move between</h2>
		<p class="settings-sub">
			You can move from a laptop to a mini computer, or from one server to another. The steps are the same either
			way.
		</p>
	</section>

	<div class="start">
		<Button disabled>Start a move</Button>
		<p class="soon">Coming soon.</p>
	</div>
</SettingsPage>

<style>
	.group {
		padding: 24px 0 8px;
	}

	.start {
		display: flex;
		align-items: center;
		gap: 16px;
		margin-top: 24px;
	}

	.soon {
		margin: 0;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
</style>
