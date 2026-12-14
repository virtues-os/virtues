/**
 * Shared sidebar state — reactive store consumed by UnifiedSidebar (owner),
 * the sidebar's top row (WindowHeader) and the main view's header
 * (ActionToolbar), which shows the sidebar again while it is hidden.
 */

const STORAGE_KEY = "virtues-sidebar-collapsed";
const WIDTH_KEY = "virtues-sidebar-width";
const HIDDEN_KEY = "virtues-sidebar-hidden-style";

/**
 * What the sidebar leaves when hidden: its icons (SidebarRail), a strip of
 * tabs across the window's top row (TabStrip), or nothing.
 */
export type HiddenStyle = "icons" | "tabs" | "none";

/**
 * The sidebar's width.
 *
 * The floor is the narrowest width at which the fixed rows still fit on one
 * line: Setup with its count, and Settings. Chat
 * titles are cut short well before it, so a narrower sidebar would only be a
 * sliver. Dragging on past the floor closes the sidebar on release instead,
 * which is what desktop chat apps have taught people to expect.
 */
export const SIDEBAR_MIN_WIDTH = 140;
export const SIDEBAR_MAX_WIDTH = 420;
// Wide enough that a typical chat title fits without its ellipsis.
export const SIDEBAR_DEFAULT_WIDTH = 228;
/** Earlier defaults. A stored width equal to one was never chosen, so it moves to the new one. */
const OLD_DEFAULT_WIDTHS = [208, 236];
/**
 * Released with the pointer asking for less than this, the sidebar closes.
 * It sits 32px past the floor, so the panel visibly stops before the drag
 * means "close".
 */
export const SIDEBAR_COLLAPSE_AT = SIDEBAR_MIN_WIDTH - 32;

/**
 * Air between the window's edge and what floats on it: the ∴, the sidebar
 * and the panes all stand this far in (themes.css, --window-air).
 */
export const DESK_GAP_PX = 12;
export const SIDEBAR_INSET = DESK_GAP_PX;
/** Air between the sidebar and the pane beside it. */
export const PANE_GAP_PX = 10;
/**
 * The hidden sidebar's width: its icons (SidebarRail) stand on the window's
 * background exactly where the open sidebar's row icons do, so the same icon
 * does not shift as the sidebar opens and closes, with a pane gap after.
 * A row stands 4px in from the column's edge (UnifiedSidebar), and the rail's
 * 32px button centres its 16px icon where the row's 8px padding puts it.
 */
export const RAIL_ROW_INSET_PX = 4;
export const SIDEBAR_RAIL_PX = DESK_GAP_PX + RAIL_ROW_INSET_PX + 32 + PANE_GAP_PX;

/** A header control's height and a tab's (themes.css, --chrome-tab-h). */
export const CHROME_TAB_PX = 34;
/**
 * The main view's header (ActionToolbar), the first row of its card. The
 * window's top row is this row: the sidebar's first row and the side pane's
 * strip stand on its centre line, and so do the Mac app's traffic lights
 * (src-tauri traffic_lights.rs, CENTRE_Y). The line is the window's air, the
 * card's 1px edge and half this row from the window's top edge, 37px. The
 * app layout hands it to CSS as `--main-header-h`.
 */
export const MAIN_HEADER_PX = 48;

function clampWidth(v: number): number {
	if (!Number.isFinite(v)) return SIDEBAR_DEFAULT_WIDTH;
	return Math.max(SIDEBAR_MIN_WIDTH, Math.min(SIDEBAR_MAX_WIDTH, Math.round(v)));
}

let collapsed = $state(false);
let hiddenStyle = $state<HiddenStyle>("icons");
let width = $state(SIDEBAR_DEFAULT_WIDTH);
let saveTimer: ReturnType<typeof setTimeout> | undefined;
// True while the seam is being dragged. Not persisted. The ∴ in the
// sidebar's top row (HeaderMark) drops its width transition while this is
// on, so it follows the pointer.
let resizing = $state(false);
// True while the top row's menu is open (HeaderMark). Not persisted. The
// sidebar's list steps back behind the menu while it is on (HomePanel).
let headMenuOpen = $state(false);

// Initialize from localStorage (safe for SSR — guarded)
if (typeof localStorage !== "undefined") {
	const stored = localStorage.getItem(STORAGE_KEY);
	if (stored !== null) {
		collapsed = stored === "true";
	}
	const storedStyle = localStorage.getItem(HIDDEN_KEY);
	if (storedStyle === "none" || storedStyle === "tabs") hiddenStyle = storedStyle;
	const storedWidth = localStorage.getItem(WIDTH_KEY);
	if (storedWidth !== null) {
		// Clamp on read as well as on write: the bounds can move between
		// releases, and a stored 600 from an older build must not survive as a
		// sidebar half the window wide.
		const n = Number(storedWidth);
		width = clampWidth(OLD_DEFAULT_WIDTHS.includes(n) ? SIDEBAR_DEFAULT_WIDTH : n);
	}
}

/** Called just before the sidebar opens or closes, while the page still shows the old state. */
const beforeChange = new Set<() => void>();

export const sidebarState = {
	get collapsed() {
		return collapsed;
	},
	set collapsed(val: boolean) {
		// Opening and closing run on different clocks (themes.css). The
		// root says which before the state changes, so every part of the
		// shell that moves with the sidebar picks the same one.
		if (typeof document !== "undefined" && val !== collapsed) {
			document.documentElement.dataset.sidebarMotion = val ? "closing" : "opening";
			for (const run of beforeChange) run();
		}
		collapsed = val;
		if (typeof localStorage !== "undefined") {
			localStorage.setItem(STORAGE_KEY, String(val));
		}
	},
	toggle() {
		sidebarState.collapsed = !collapsed;
	},
	/**
	 * Run `fn` just before each open and close, while the page still shows
	 * the old state: what moves with the sidebar measures where it stands.
	 * Returns the call that stops it.
	 */
	beforeChange(fn: () => void): () => void {
		beforeChange.add(fn);
		return () => beforeChange.delete(fn);
	},

	get hiddenStyle(): HiddenStyle {
		return hiddenStyle;
	},
	set hiddenStyle(val: HiddenStyle) {
		hiddenStyle = val;
		if (typeof localStorage !== "undefined") localStorage.setItem(HIDDEN_KEY, val);
	},
	/** Whether the hidden sidebar shows its icons now. */
	get railShown() {
		return collapsed && hiddenStyle === "icons";
	},
	/** Whether the strip of tabs shows now, in the window's top row. */
	get tabsShown() {
		return collapsed && hiddenStyle === "tabs";
	},
	/** The sidebar's width while hidden: the rail, or the window's air. */
	get hiddenWidth() {
		return hiddenStyle === "icons" ? SIDEBAR_RAIL_PX : SIDEBAR_INSET;
	},

	/** Panel width in px, always within [MIN, MAX]. */
	get width() {
		return width;
	},
	set width(val: number) {
		width = clampWidth(val);
		// Saved once the width settles, not on every frame of a drag.
		clearTimeout(saveTimer);
		saveTimer = setTimeout(() => {
			if (typeof localStorage !== "undefined") localStorage.setItem(WIDTH_KEY, String(width));
		}, 200);
	},
	resetWidth() {
		sidebarState.width = SIDEBAR_DEFAULT_WIDTH;
	},

	get resizing() {
		return resizing;
	},
	set resizing(val: boolean) {
		resizing = val;
	},

	get headMenuOpen() {
		return headMenuOpen;
	},
	set headMenuOpen(val: boolean) {
		headMenuOpen = val;
	},
};
