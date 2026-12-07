<script lang="ts">
	/**
	 * EditDiffCard
	 *
	 * Displays edit_page tool results with an expandable diff view (read-only).
	 */
	import { slide } from "$lib/utils/transitions";
	import Icon from "$lib/components/Icon.svelte";
	import IconButton from "$lib/components/IconButton.svelte";

	interface Props {
		/** Status of the edit */
		status: "applied" | "failed";
		/** Page ID being edited */
		pageId?: string;
		/** Text that was searched for (original text) */
		find: string;
		/** Replacement text (new text) */
		replace: string;
		/** Whether this is a full document replacement */
		isFullReplace?: boolean;
		/** Callback when user views the page */
		onViewPage?: () => void;
	}

	let {
		status,
		pageId,
		find,
		replace,
		isFullReplace = false,
		onViewPage,
	}: Props = $props();

	let expanded = $state(false);

	// Build diff lines from find (deletion) and replace (addition)
	const parsedDiff = $derived(() => {
		const lines: {
			type: "context" | "addition" | "deletion";
			text: string;
		}[] = [];

		// If it's a full replace, just show the new content as additions
		if (isFullReplace || find === "") {
			if (replace) {
				lines.push({ type: "addition", text: replace });
			}
			return lines;
		}

		// Show find text as deletion (what was removed)
		if (find) {
			lines.push({ type: "deletion", text: find });
		}

		// Show replace text as addition (what was added)
		if (replace && replace !== find) {
			lines.push({ type: "addition", text: replace });
		}

		return lines;
	});

	const statusConfig = $derived(
		{
			applied: {
				icon: "mynaui:check",
				label: "Edit applied",
				color: "success",
			},
			failed: {
				icon: "mynaui:danger-circle",
				label: "Edit failed",
				color: "error",
			},
		}[status] ?? {
			icon: "mynaui:question-circle",
			label: "Unknown",
			color: "muted",
		},
	);

	function toggleExpanded() {
		expanded = !expanded;
	}

	function handleViewPage(e: Event) {
		e.stopPropagation();
		onViewPage?.();
	}
</script>

<div class="edit-diff-card" class:expanded>
	<!-- Header -->
	<!-- svelte-ignore a11y_click_events_have_key_events -->
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div class="card-header" onclick={toggleExpanded}>
		<div class="header-left">
			<Icon icon={statusConfig.icon} width="16" />
			<span class="status-label">{statusConfig.label}</span>
		</div>
		<div class="header-right">
			{#if onViewPage}
				<IconButton
					icon="mynaui:external-link"
					label="Open page"
					size="nested"
					onclick={handleViewPage}
				/>
			{/if}
			<Icon
				icon={expanded ? "mynaui:chevron-up" : "mynaui:chevron-down"}
				width="18"
			/>
		</div>
	</div>

	<!-- Expanded content -->
	{#if expanded}
		<div class="card-content" transition:slide={{ duration: 200 }}>
			<div class="diff-view">
				{#each parsedDiff() as line}
					<div class="diff-line {line.type}">
						<span class="diff-marker">
							{#if line.type === "deletion"}-{:else if line.type === "addition"}+{:else}&nbsp;{/if}
						</span>
						<pre class="diff-text">{line.text}</pre>
					</div>
				{/each}
			</div>
		</div>
	{/if}
</div>

<style>
	.edit-diff-card {
		margin: 0.5rem 0;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		background: var(--color-surface);
		overflow: hidden;
		font-size: 0.8125rem;
	}

	/* Header */
	.card-header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		width: 100%;
		padding: 0.625rem 0.875rem;
		background: var(--color-surface);
		border: none;
		cursor: pointer;
		color: var(--color-foreground);
		transition: background var(--motion-state) ease;
	}

	.card-header:hover {
		background: var(--hover-bg);
	}

	.header-left {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}

	.status-label {
		font-weight: 500;
	}

	.header-right {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		color: var(--color-foreground-muted);
	}

	/* Content */
	.card-content {
		border-top: 1px solid var(--color-border);
		background: var(--color-surface);
	}

	/* Diff view */
	.diff-view {
		font-family: var(--font-mono, ui-monospace, monospace);
		font-size: 0.75rem;
		line-height: 1.5;
		max-height: 20rem;
		overflow-y: auto;
	}

	.diff-line {
		display: flex;
		padding: 0.25rem 0.5rem;
		border-left: 2px solid transparent;
	}

	.diff-line.deletion {
		background: color-mix(in srgb, var(--color-error) 8%, transparent);
		border-left-color: var(--color-error);
		color: var(--color-foreground);
	}

	.diff-line.addition {
		background: color-mix(in srgb, var(--color-success) 8%, transparent);
		border-left-color: var(--color-success);
		color: var(--color-foreground);
	}

	.diff-line.context {
		color: var(--color-foreground-muted);
	}

	.diff-marker {
		flex-shrink: 0;
		width: 1.25rem;
		font-weight: 600;
		user-select: none;
		color: inherit;
	}

	.diff-line.deletion .diff-marker {
		color: var(--color-error);
	}

	.diff-line.addition .diff-marker {
		color: var(--color-success);
	}

	.diff-text {
		flex: 1;
		margin: 0;
		white-space: pre-wrap;
		word-break: break-word;
		font-family: inherit;
		font-size: inherit;
	}
</style>
