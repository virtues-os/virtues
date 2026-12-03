<script lang="ts">
	// Storage: what your server keeps that you file or save.
	//
	//   /storage           the front page: find, recently added, space
	//   /storage/drive/…   Files, the ones you filed     read-write
	//   /storage/media     App Media, what the app made  read-only
	//   /storage/trash     Recently deleted              restore or purge
	//
	// Bookmarks and Passwords are their own routes (/bookmarks, /passwords)
	// and are reached from the front page and the crumbs (STORAGE_MODE).
	// Streams, the raw records your sources send, is a page of Settings ›
	// Your data (`/virtues/data/streams`); its old route here forwards there.
	//
	// On the phone, Storage shows Bookmarks only for now: its front page, the
	// one place that links to Files, App Media, Passwords and Recently deleted,
	// forwards to Bookmarks. A direct link to a section still opens it.
	//
	// Files sits under /storage/drive, not /drive: its sub-paths are folder
	// names, so a tab at /drive/streams would be ambiguous with a folder
	// someone actually named "streams".
	import type { Tab } from "$lib/tabs/types";
	import DriveView from "./DriveView.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import AppMediaView from "./AppMediaView.svelte";
	import TrashView from "./TrashView.svelte";
	import StorageFront from "$lib/components/storage/StorageFront.svelte";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";

	let { tab, active }: { tab: Tab; active: boolean } = $props();

	type Section = "front" | "drive" | "media" | "trash";

	// Streams moved to Settings › Your data; an old link or bookmark lands there.
	$effect(() => {
		if (tab.route === "/storage/streams") windowShellStore.retarget(tab.id, "/virtues/data/streams", "Settings · Streams");
		else if (tab.route === "/storage" && mobileLayout.isMobile) windowShellStore.retarget(tab.id, "/bookmarks", "Bookmarks");
	});

	const forwarding = $derived(tab.route === "/storage/streams" || (tab.route === "/storage" && mobileLayout.isMobile));

	// The legacy `/trash` route lands on Recently deleted, and a folder path
	// (/storage/drive/Documents/2026) on Files.
	const section = $derived<Section>(
		tab.route === "/storage"
			? "front"
			: tab.route === "/trash"
				? "trash"
				: ((tab.route.match(/^\/storage\/(media|trash)$/)?.[1] as Section) ?? "drive"),
	);
</script>

<div class="flex h-full w-full flex-col">
	<div class="min-h-0 flex-1">
		{#if forwarding}
			<!-- Forwarding to Settings · Streams, or to Bookmarks on the phone (the effect above). -->
		{:else if section === "front"}
			<StorageFront />
		{:else if section === "drive"}
			<DriveView {tab} {active} />
		{:else if section === "media"}
			<AppMediaView />
		{:else if section === "trash"}
			<TrashView {tab} {active} />
		{/if}
	</div>
</div>
