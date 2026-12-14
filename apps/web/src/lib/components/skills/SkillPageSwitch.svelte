<script lang="ts">
	/**
	 * The two sides of a skill's page: the thing itself, and its options
	 * (when it runs, what it may spend, its runs, its prompt). Both are the
	 * same tab. Switching replaces the tab's place in history, so Back
	 * leaves the page instead of flipping the switch.
	 */
	import Segmented from '$lib/components/Segmented.svelte';
	import type { Skill } from '$lib/api/client';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { hasView, optionsOf, pageOf } from '$lib/skills/kind';

	let {
		tabId,
		skill,
		showing
	}: {
		tabId: string;
		skill: Skill;
		showing: 'home' | 'options';
	} = $props();

	// The first side is named for what the page opens to: the skill's view
	// when it has one, and otherwise the skill, which is what it last made.
	const options = $derived([
		{ value: 'home' as const, label: hasView(skill) ? 'View' : 'Skill' },
		{ value: 'options' as const, label: 'Options' }
	]);

	function show(next: 'home' | 'options') {
		if (next === showing) return;
		windowShellStore.retarget(tabId, next === 'options' ? optionsOf(skill) : pageOf(skill), skill.name);
	}
</script>

<Segmented value={showing} {options} label={`${skill.name}, or its options`} onchange={show} />
