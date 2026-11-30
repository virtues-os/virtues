<!--
  A Mac's permissions: Full Disk Access (required: Messages and Safari
  history), Accessibility (optional: window titles). The one place these rows
  are drawn, so Setup and a device's page cannot disagree about what a
  permission is called, what it costs, or where to turn it on. Each row says
  its state in words.

  Two readings, never merged:
    - `status`: the collector running on THIS Mac (`get_collector_status`).
      Only the daemon's own report counts; see `macPermissionsFromStatus`.
    - `device`: what a collector last reported to the server. Pass the
      COLLECTOR's row (`collectorOf`), not the app's: only the collector
      reports permissions.

  macOS sends nothing when a toggle flips, so with `onRecheck` the panel asks
  again when the window comes back into focus, which is the moment someone
  returns from System Settings, and offers "Check again" by hand.

  On a shell with the drag tile (PERMISSION_TILE_SURFACE), "Open …" also puts
  a tile on System Settings holding the collector to drag into the list. The
  person stays in System Settings, so the panel asks every few seconds while
  the tile is up, and closes it once the grant lands, which brings Virtues
  back to the front.

  The wording lives in `$lib/devices/shared.ts` (PERMISSION_COPY).
-->
<script lang="ts">
	import { Button, TextAction } from "$lib";
	import Icon from "$lib/components/Icon.svelte";
	import { onMount } from "svelte";
	import {
		closePermissionTile,
		shellSupports,
		PERMISSION_TILE_SURFACE,
		type CollectorStatus,
	} from "$lib/tauri/bridge";
	import {
		macPermissionsFromDevice,
		macPermissionsFromStatus,
		type Device,
		type MacPermission,
	} from "$lib/devices/shared";

	interface Props {
		/** The local collector's status. Present (even null, while loading) means "this Mac". */
		status?: CollectorStatus | null;
		/** A device row's reported permissions, when not standing on that Mac. */
		device?: Pick<Device, "permissions"> | null;
		/** Show the "Open …" buttons. Defaults to true for a local reading. */
		canOpen?: boolean;
		/** Ask the collector to check again (`recheckCollector`). Local only. */
		onRecheck?: () => unknown;
	}

	let { status, device, canOpen, onRecheck }: Props = $props();

	const local = $derived(status !== undefined);
	const openable = $derived(canOpen ?? local);
	const all = $derived<MacPermission[]>(
		local ? macPermissionsFromStatus(status ?? null) : macPermissionsFromDevice(device ?? null),
	);
	const missing = $derived(all.some((p) => p.granted !== true));

	let checking = $state(false);
	async function recheck() {
		if (!onRecheck || checking) return;
		checking = true;
		try {
			await onRecheck();
		} finally {
			checking = false;
		}
	}

	/** The shell is new enough to show the drag tile when a pane opens. */
	let hasTile = $state(false);
	/** The last "Open …" opened only the pane, so the drag copy would be wrong. */
	let noTileShown = $state(false);
	/** A tile this panel opened may still be on System Settings. */
	let tileOpen = false;
	/** The permission whose grant the panel is watching for while its tile is up. */
	let watching = $state<MacPermission["key"] | null>(null);
	// MAX_LIFE in permission_tile.rs is a little longer than this.
	const WATCH_EVERY_MS = 4_000;
	const WATCH_FOR_MS = 3 * 60_000;
	let watchTimer: ReturnType<typeof setInterval> | undefined;

	function stopWatching() {
		clearInterval(watchTimer);
		watchTimer = undefined;
		watching = null;
	}

	function closeTile(returnToApp: boolean) {
		stopWatching();
		if (!tileOpen) return;
		tileOpen = false;
		void closePermissionTile(returnToApp);
	}

	function watch(key: MacPermission["key"]) {
		stopWatching();
		tileOpen = true;
		watching = key;
		const started = Date.now();
		watchTimer = setInterval(() => {
			if (Date.now() - started > WATCH_FOR_MS) return closeTile(false);
			void recheck();
		}, WATCH_EVERY_MS);
	}

	$effect(() => {
		if (!watching) return;
		if (all.find((p) => p.key === watching)?.granted === true) closeTile(true);
	});

	onMount(() => {
		if (!local || !onRecheck) return;
		void shellSupports(PERMISSION_TILE_SURFACE).then((yes) => (hasTile = yes));
		const onFocus = () => {
			// Back in Virtues: the tile has done its job or been left behind.
			closeTile(false);
			if (missing) void recheck();
		};
		window.addEventListener("focus", onFocus);
		return () => {
			window.removeEventListener("focus", onFocus);
			closeTile(false);
		};
	});

	async function open(perm: MacPermission) {
		const opened = await perm.open?.();
		noTileShown = opened === "pane";
		if (opened === "tile" && onRecheck) watch(perm.key);
	}

</script>

{#if all.length}
	<ul>
		{#each all as perm (perm.key)}
			<li class="p-4">
				<div class="text-sm text-foreground perm-title">
					<!-- A filled check for on, an empty ring for the rest: the state
					     reads at a glance, and the words under it still say it. -->
					<span class="perm-mark" class:on={perm.granted === true} aria-hidden="true">
						{#if perm.granted === true}
							<Icon icon="mynaui:check-circle-solid" width="18" height="18" />
						{:else}
							<svg viewBox="0 0 20 20" width="18" height="18"><circle cx="10" cy="10" r="8" /></svg>
						{/if}
					</span>
					<span>{perm.label}{#if !perm.required}<span class="text-foreground-muted"> (optional)</span>{/if}</span>
				</div>
				{#if perm.granted === true}
					<div class="text-xs text-foreground-muted mt-0.5">On.{perm.reads ? ` ${perm.reads}.` : ""}</div>
				{:else if perm.granted === false}
					<div class="text-xs text-foreground-muted mt-0.5">Off, so {perm.costs}.</div>
					{#if openable && perm.open}
						<div class="text-xs text-foreground-muted mt-1">
							{hasTile && !noTileShown && perm.dragFix ? perm.dragFix : perm.fix}
						</div>
						<div class="mt-2">
							<Button variant="secondary" onclick={() => open(perm)}>
								Open {perm.pane}{local ? "" : " on this Mac"}
							</Button>
						</div>
					{:else if !openable}
						<div class="text-xs text-foreground-muted mt-0.5">
							Someone at that Mac has to turn this on. macOS has no way to grant it remotely.
						</div>
					{/if}
				{:else}
					<div class="text-xs text-foreground-muted mt-0.5">Not reported yet.</div>
				{/if}
			</li>
		{/each}
	</ul>
	{#if local && onRecheck && missing}
		<div class="px-4 pb-4">
			<TextAction onclick={recheck} loading={checking} loadingLabel="Checking…">Check again</TextAction>
		</div>
	{/if}
{/if}

<style>
	.perm-title {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.perm-mark {
		display: flex;
		flex: none;
		color: var(--color-foreground-subtle);
	}
	.perm-mark.on {
		color: var(--color-success);
	}
	.perm-mark svg circle {
		fill: none;
		stroke: currentColor;
		stroke-width: 1.5;
	}
</style>
