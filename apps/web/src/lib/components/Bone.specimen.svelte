<script lang="ts">
	/** Bones laid out as a list row and as a two-line card. */
	import Bone from './Bone.svelte';
</script>

<div class="rows" role="status" aria-label="Loading">
	{#each [0, 1, 2] as i (i)}
		<div class="row">
			<Bone width="14px" height="14px" delay={i * 60} />
			<Bone width="{58 - i * 9}%" delay={i * 60} />
			<Bone width="68px" delay={i * 60} />
		</div>
	{/each}
	<div class="card">
		<Bone width="70%" height="10px" radius="999px" />
		<Bone width="45%" height="10px" radius="999px" delay={50} />
	</div>
</div>

<style>
	.rows {
		display: flex;
		flex-direction: column;
		gap: 14px;
		max-width: 420px;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 14px;
	}
	.card {
		display: flex;
		flex-direction: column;
		gap: 8px;
		padding-top: 8px;
	}
</style>
