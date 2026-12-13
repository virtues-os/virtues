/**
 * DnD Manager (Simplified)
 *
 * Handles drag-and-drop for window management (tabs + split).
 * Sidebar DnD is separate (uses different type).
 *
 * Supported Operations:
 * - Side tab reorder within the strip = REORDER
 * - Side tab → the main view (split overlay) = MOVE (it becomes the main item)
 * - Top strip tab reorder (tabs on top) = REORDER
 * - Side tab → the top strip = MOVE (it becomes a tab of the strip there)
 * - Sidebar reorder = REORDER (handled locally, not here)
 * - Tab → a project row in the sidebar = FILE (the tab's chat or page joins
 *   the project, an unsent chat takes it as its draft; the tab stays put)
 * - Tab → a chat composer = MENTION
 * - The main header's name → a project row or a composer = FILE or MENTION,
 *   as a tab would (`liftName`)
 */

import { TRIGGERS } from 'svelte-dnd-action';
import type { DndEvent } from 'svelte-dnd-action';
import { windowShellStore, type Surface, type Tab } from '$lib/stores/window-shell.svelte';
import { projectStore } from '$lib/stores/project.svelte';
import { fileIntoProject, mentionableUrl, targetForTab, type FileTarget } from '$lib/utils/projectActions';

/**
 * A project row takes a tab by carrying this attribute with the project's id.
 * svelte-dnd-action knows only its own zones, and a sidebar row is not one:
 * a tab let go over it was a drop "outside of any" and simply went home.
 * So while a tab is in the air the pointer is hit-tested against these rows,
 * and a let-go over one files the tab's thing instead.
 */
export const PROJECT_DROP_ATTR = 'data-project-drop';

/**
 * A chat composer carries this, so a tab let go over it is mentioned there:
 * the composer gets a `MENTION_DROP_EVENT` with the tab's route and label,
 * and the tab goes home. While a tab is over a composer the split overlays
 * take no drop, so letting go there does not also open a split.
 */
export const MENTION_DROP_ATTR = 'data-mention-drop';
export const MENTION_DROP_EVENT = 'virtues:mention-drop';

/** svelte-dnd-action's id for the dragged copy of a tab. WindowTabBar styles
 *  it: lifted in the air, straight over a place that will take it, and
 *  fading out where it was let go over the sidebar. */
const DRAGGED_EL_ID = 'dnd-action-dragged-el';

// ============================================================================
// Zone Types
// ============================================================================

export type ZoneType = 'tab-bar' | 'split-overlay';

/** Where a zone is: the main view, the side pane, or the top strip (tabs on top). */
export type ZoneSurface = Surface | 'strip';

export interface ZoneId {
	type: ZoneType;
	surface?: ZoneSurface;
}

// ============================================================================
// DnD Item (for tabs)
// ============================================================================

export interface DndTabItem {
	id: string;
	url: string;
	label: string;
	icon?: string;
	source: ZoneId;
	tab: Tab;
}

// ============================================================================
// Operation Types
// ============================================================================

export type DropOperation = 'move' | 'reorder' | 'none';

export interface DragSession {
	item: DndTabItem;
	sourceZone: ZoneId;
	startedAt: number;
}

// ============================================================================
// Semantic Rules (Simplified)
// ============================================================================

function isSameZone(a: ZoneId, b: ZoneId): boolean {
	if (a.type !== b.type) return false;
	return a.surface === b.surface;
}

function determineOperation(sourceZone: ZoneId, targetZone: ZoneId): DropOperation {
	// Same zone = REORDER
	if (isSameZone(sourceZone, targetZone)) {
		return 'reorder';
	}

	// A side tab dropped on the main view = MOVE. A top strip tab is already
	// a main item, so the main view takes nothing from the strip.
	if (sourceZone.surface === 'side' && targetZone.type === 'split-overlay') {
		return 'move';
	}

	// A side tab dropped on the top strip = MOVE
	if (sourceZone.surface === 'side' && targetZone.type === 'tab-bar' && targetZone.surface === 'strip') {
		return 'move';
	}

	return 'none';
}

// ============================================================================
// Manager Class
// ============================================================================

class DndManager {
	// Session tracking - public for reactive access (needed for split overlay visibility)
	session = $state<DragSession | null>(null);

	/**
	 * The main header's name in the air: the item it names and where the
	 * pointer is, for the pill that follows it (ActionToolbar).
	 */
	lifted = $state<{ tab: Tab; x: number; y: number } | null>(null);

	/** The project row under a dragged tab, for the row to light up. */
	projectTarget = $state<string | null>(null);

	/** The chat composer under a dragged tab, which would mention it. */
	mentionTarget = $state<Element | null>(null);

	/** Where the pointer last was, so a mention lands where the tab was let go. */
	private lastPoint: { x: number; y: number } | null = null;

	/** The pointer is over a split pane that will take the tab. */
	private overPane = false;

	/**
	 * The sidebar target under the pointer when the tab was let go. The
	 * library animates for a moment before it finalizes, and a pointer that
	 * keeps moving in that time must not change where the tab lands.
	 */
	private released: {
		projectTarget: string | null;
		mentionTarget: Element | null;
	} | null = null;

	get isDragging(): boolean {
		return this.session !== null;
	}

	/** The item in the air: a side tab, or the main header's name. */
	get carried(): Tab | null {
		return this.session?.item.tab ?? this.lifted?.tab ?? null;
	}

	/** What the dragged item would file, or null if it has nothing to file. */
	get draggedTarget(): FileTarget | null {
		const tab = this.carried;
		return tab ? targetForTab(tab) : null;
	}

	private trackPointer = (e: MouseEvent | TouchEvent) => {
		const route = this.carried?.route;
		if (!route) return;
		const pt = 'touches' in e ? e.touches[0] : e;
		if (!pt) return;
		this.lastPoint = { x: pt.clientX, y: pt.clientY };
		const canFile = !!this.draggedTarget;
		let id: string | null = null;
		let composer: Element | null = null;
		for (const el of document.elementsFromPoint(pt.clientX, pt.clientY)) {
			const mention = mentionableUrl(route) ? el.closest(`[${MENTION_DROP_ATTR}]`) : null;
			if (mention) {
				composer = mention;
				break;
			}
			const row = canFile ? el.closest(`[${PROJECT_DROP_ATTR}]`) : null;
			if (row) {
				id = row.getAttribute(PROJECT_DROP_ATTR);
				break;
			}
		}
		if (id !== this.projectTarget) this.projectTarget = id;
		if (composer !== this.mentionTarget) this.mentionTarget = composer;
		this.styleDragged();
	};

	/** SplitContainer reports whether a pane under the pointer takes the tab. */
	setOverPane(on: boolean): void {
		this.overPane = on;
		this.styleDragged();
	}

	/** The dragged tab straightens over any place that will take it. */
	private styleDragged(): void {
		const docking =
			this.released !== null ||
			this.overPane ||
			this.projectTarget !== null ||
			this.mentionTarget !== null;
		document.getElementById(DRAGGED_EL_ID)?.classList.toggle('tab-docking', docking);
	}

	/**
	 * Let go: read the sidebar target now, and stop following the pointer.
	 * A tab let go in the strip or over a pane flies straight to its place.
	 * One let go over the sidebar is a drop "outside" to the library, which
	 * would fly it home as if refused; it fades where it was let go instead.
	 */
	private release = () => {
		if (!this.session) return;
		this.released = {
			projectTarget: this.projectTarget,
			mentionTarget: this.mentionTarget,
		};
		this.unlistenPointer();
		this.styleDragged();
		if (
			this.released.projectTarget !== null ||
			this.released.mentionTarget !== null
		) {
			document.getElementById(DRAGGED_EL_ID)?.classList.add('tab-landed');
		}
	};

	private startTracking(): void {
		this.released = null;
		this.lastPoint = null;
		window.addEventListener('mousemove', this.trackPointer, { capture: true, passive: true });
		window.addEventListener('touchmove', this.trackPointer, { capture: true, passive: true });
		window.addEventListener('mouseup', this.release, { capture: true });
		window.addEventListener('touchend', this.release, { capture: true });
	}

	private unlistenPointer(): void {
		window.removeEventListener('mousemove', this.trackPointer, { capture: true });
		window.removeEventListener('touchmove', this.trackPointer, { capture: true });
		window.removeEventListener('mouseup', this.release, { capture: true });
		window.removeEventListener('touchend', this.release, { capture: true });
	}

	private stopTracking(): void {
		this.unlistenPointer();
		this.projectTarget = null;
		this.mentionTarget = null;
		this.overPane = false;
		this.released = null;
	}

	/**
	 * Let go over a composer: mention the item there. Over a project row:
	 * file it there. Returns whether either took it.
	 */
	private land(tab: Tab, at: { projectTarget: string | null; mentionTarget: Element | null }): boolean {
		const mentionUrl = tab.route ? mentionableUrl(tab.route) : null;
		if (at.mentionTarget && mentionUrl) {
			at.mentionTarget.dispatchEvent(
				new CustomEvent(MENTION_DROP_EVENT, {
					detail: { url: mentionUrl, label: tab.label, at: this.lastPoint },
				}),
			);
			return true;
		}
		const file = targetForTab(tab);
		const project = at.projectTarget ? projectStore.byId(at.projectTarget) : undefined;
		if (file && project) {
			void fileIntoProject(project, file);
			return true;
		}
		return false;
	}

	// ============================================================================
	// The main header's name
	// ============================================================================

	/**
	 * The main header's name drags as a side tab does, onto a project row to
	 * file its item or onto a composer to mention it. It is not one of
	 * svelte-dnd-action's items, so the header follows the pointer itself:
	 * it lifts the name once the pointer has moved, reports each move, and
	 * drops it on release. Let go anywhere else, the name just settles back.
	 */
	liftName(tab: Tab, x: number, y: number): void {
		this.stopTracking();
		this.lastPoint = { x, y };
		this.lifted = { tab, x, y };
	}

	moveName(e: PointerEvent): void {
		if (!this.lifted) return;
		this.lifted = { ...this.lifted, x: e.clientX, y: e.clientY };
		this.trackPointer(e);
	}

	/** `land` false is a cancelled drag: nothing is filed or mentioned. */
	dropName(land = true): void {
		const tab = this.lifted?.tab;
		const at = { projectTarget: this.projectTarget, mentionTarget: this.mentionTarget };
		this.lifted = null;
		this.stopTracking();
		if (tab && land) this.land(tab, at);
	}

	// ============================================================================
	// Event Handlers
	// ============================================================================

	/**
	 * Handle svelte-dnd-action's `consider` event.
	 */
	handleConsider<T extends DndTabItem>(
		e: CustomEvent<DndEvent<T>>,
		zoneId: ZoneId,
		setItems: (items: T[]) => void,
		originalItems?: T[]
	): void {
		const { items, info } = e.detail;

		// Update items (optimistic)
		setItems(items as T[]);

		// Start session on drag start
		if (info.trigger === TRIGGERS.DRAG_STARTED) {
			const draggedItem = originalItems?.find((i) => i.id === info.id);
			if (draggedItem) {
				this.session = {
					item: draggedItem as DndTabItem,
					sourceZone: zoneId,
					startedAt: Date.now()
				};
				this.startTracking();
			}
		}
	}

	/**
	 * Handle svelte-dnd-action's `finalize` event.
	 */
	async handleFinalize<T extends DndTabItem>(
		e: CustomEvent<DndEvent<T>>,
		zoneId: ZoneId,
		setItems: (items: T[]) => void
	): Promise<void> {
		const { items, info } = e.detail;
		const currentSession = this.session;
		const at = this.released ?? {
			projectTarget: this.projectTarget,
			mentionTarget: this.mentionTarget,
		};

		// Always end session
		this.session = null;
		this.stopTracking();

		if (!currentSession) {
			return;
		}

		// Let go over a chat composer or a project row: mention or file what
		// the tab shows there. The tab itself goes back where it was, which
		// is what the library does for a drop outside its zones.
		const dropped = currentSession.item.tab;
		if (dropped && this.land(dropped, at)) {
			setItems(items as T[]);
			return;
		}

		// Only handle meaningful drops
		if (
			info.trigger !== TRIGGERS.DROPPED_INTO_ZONE &&
			info.trigger !== TRIGGERS.DROPPED_INTO_ANOTHER
		) {
			return;
		}

		const operation = determineOperation(currentSession.sourceZone, zoneId);

		switch (operation) {
			case 'move':
				this.executeMove(currentSession.item, currentSession.sourceZone, zoneId, items as DndTabItem[]);
				break;

			case 'reorder':
				setItems(items as T[]);
				this.executeReorder(items as DndTabItem[], zoneId);
				break;
		}
	}

	// ============================================================================
	// Operation Executors
	// ============================================================================

	private executeMove(item: DndTabItem, source: ZoneId, target: ZoneId, items: DndTabItem[]): void {
		if (!item.tab?.id) return;

		// A side tab dropped on the main view opens there ("Open here").
		if (source.type === 'tab-bar' && target.type === 'split-overlay') {
			windowShellStore.moveToMain(item.tab.id);
			return;
		}

		// A side tab dropped on the top strip becomes a tab where it landed.
		if (target.type === 'tab-bar' && target.surface === 'strip') {
			const at = items.findIndex((i) => i.id === item.id);
			windowShellStore.moveToStrip(item.tab.id, at === -1 ? items.length : at);
		}
	}

	private executeReorder(items: DndTabItem[], zone: ZoneId): void {
		if (zone.type !== 'tab-bar') return;
		// The top strip's items are its tabs, each with its own id; the side
		// strip's are the side tabs themselves.
		if (zone.surface === 'strip') {
			windowShellStore.setStripOrder(items.map((i) => i.id));
			return;
		}
		const tabIds = items.filter((i) => i.tab).map((i) => i.tab.id);
		windowShellStore.setSideOrder(tabIds);
	}
}

// ============================================================================
// Export singleton
// ============================================================================

export const dndManager = new DndManager();

// Debug access
if (typeof window !== 'undefined') {
	(window as unknown as { dndManager: DndManager }).dndManager = dndManager;
}
