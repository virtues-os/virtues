<!--
	DrawerAdd.svelte
	New, at the top of the phone's menu, as New is in the sidebar's top row.
	It opens the phone's menu sheet (MenuSheet, through the context menu)
	with the four things you can make, as the sidebar's New menu lists them
	(`createMenuItems`), and then the three things you can put into the
	Inbox to file later: a note, a photo or a file. Each of those becomes an
	"Inboxed: …" task due today (utils/inboxCapture.ts).

	Something made opens in the view, so the menu closes. Something put into
	the Inbox stays out of sight, so the menu stays and a toast says it
	arrived.
-->
<script lang="ts">
	import Button from "$lib/components/Button.svelte";
	import AtlasIcon from "$lib/components/sidebar/AtlasIcon.svelte";
	import BottomSheet from "$lib/components/mobile/BottomSheet.svelte";
	import { ATTACH_ACCEPT } from "$lib/components/chat/state/attachments.svelte";
	import { contextMenu } from "$lib/stores/contextMenu.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";
	import { createMenuItems } from "$lib/utils/newActions";
	import { captureFile, captureNote } from "$lib/utils/inboxCapture";
	import { tapHaptic } from "$lib/utils/haptics";
	import { toast } from "svelte-sonner";

	let noteOpen = $state(false);
	let noteText = $state("");
	let saving = $state(false);
	let photoEl: HTMLInputElement | null = $state(null);
	let fileEl: HTMLInputElement | null = $state(null);

	function go(route: string, label: string) {
		mobileLayout.closeDrawer();
		windowShellStore.open(route, { label });
	}

	function openMenu() {
		tapHaptic();
		contextMenu.show({ x: 0, y: 0 }, [
			...mobileLayout.closingDrawer(createMenuItems(go, "main", { nouns: true })),
			{
				id: "inbox-note",
				label: "Note",
				description: "Into your Inbox, to file later",
				icon: "mynaui:edit",
				dividerBefore: true,
				action: () => {
					noteOpen = true;
				},
			},
			{ id: "inbox-photo", label: "Photo", description: "Into your Inbox, from the camera or your library", icon: "mynaui:image", action: () => void photoEl?.click() },
			{ id: "inbox-file", label: "File", description: "Into your Inbox, a document or a PDF", icon: "mynaui:paperclip", action: () => void fileEl?.click() },
		]);
	}

	async function inboxFiles(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const files = Array.from(input.files ?? []);
		input.value = "";
		if (!files.length) return;
		try {
			for (const f of files) await captureFile(f);
			toast.success(files.length === 1 ? "Added to your Inbox" : `Added ${files.length} files to your Inbox`);
		} catch (err) {
			console.error("[DrawerAdd] capture failed:", err);
			toast.error("That didn't reach your Inbox. Check your connection and try again.");
		}
	}

	async function saveNote() {
		if (!noteText.trim() || saving) return;
		saving = true;
		try {
			await captureNote(noteText);
			noteText = "";
			noteOpen = false;
			tapHaptic();
			toast.success("Added to your Inbox");
		} catch (err) {
			console.error("[DrawerAdd] note failed:", err);
			toast.error("That didn't reach your Inbox. Check your connection and try again.");
		} finally {
			saving = false;
		}
	}
</script>

<input bind:this={photoEl} type="file" accept="image/*" multiple class="sr-only" onchange={inboxFiles} />
<input bind:this={fileEl} type="file" accept={ATTACH_ACCEPT} multiple class="sr-only" onchange={inboxFiles} />

<button class="new" onclick={openMenu} aria-haspopup="menu" aria-label="New">
	<AtlasIcon name="new" size={20} bare />
</button>

{#if noteOpen}
	<BottomSheet label="Note to your Inbox" onClose={() => (noteOpen = false)}>
		<div class="note">
			<label class="note-label" for="inbox-note">Note to your Inbox</label>
			<!-- svelte-ignore a11y_autofocus -->
			<textarea id="inbox-note" bind:value={noteText} rows="4" placeholder="Type or dictate with the keyboard's mic" autofocus></textarea>
			<Button onclick={saveNote} disabled={!noteText.trim()} loading={saving}>Add to Inbox</Button>
		</div>
	</BottomSheet>
{/if}

<style>
	.new {
		flex: none;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 44px;
		height: 44px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background: var(--color-surface);
		color: var(--color-foreground);
		cursor: pointer;
		-webkit-tap-highlight-color: transparent;
		transition: transform 0.32s cubic-bezier(0.34, 1.56, 0.64, 1);
	}
	.new:active {
		transform: scale(var(--press-scale));
		transition-duration: 0.08s;
	}

	.note {
		display: flex;
		flex-direction: column;
		gap: 12px;
		padding: 4px 4px 8px;
	}
	.note-label {
		font-family: var(--font-serif);
		font-size: 1.375rem;
	}
	.note textarea {
		min-height: 120px;
		padding: 12px;
		border: 1px solid var(--color-border-strong);
		border-radius: var(--radius-xl);
		background: var(--color-surface);
		color: var(--color-foreground);
		font: inherit;
		font-size: 1rem;
		resize: none;
	}

	@media (prefers-reduced-motion: reduce) {
		.new,
		.new:active {
			transition: none;
			transform: none;
		}
	}
</style>
