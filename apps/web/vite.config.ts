import tailwindcss from '@tailwindcss/vite';
import { sveltekit } from '@sveltejs/kit/vite';
import { createLogger, defineConfig, loadEnv, type CSSOptions, type Logger, type Plugin } from 'vite';

/**
 * `make dev` starts this server beside virtues-core, which is still compiling
 * for a while after Vite is ready, so every request an open tab made in that
 * window logged "http proxy error" with a full ECONNREFUSED stack: two dozen
 * at a time, again on every retry. A refused connection only means the box is
 * not up yet, so it gets one line, at most every 30s. The browser still gets
 * its 502, and every other proxy error still logs in full.
 */
function quietBackendDown(target: string): Logger {
	const logger = createLogger();
	const error = logger.error;
	let saidAt = 0;
	logger.error = (msg, options) => {
		if ((options?.error as NodeJS.ErrnoException | undefined)?.code !== 'ECONNREFUSED') {
			error(msg, options);
			return;
		}
		if (Date.now() - saidAt < 30_000) return;
		saidAt = Date.now();
		logger.warn(`backend ${target} not up yet; proxied requests get 502 until it is`, { timestamp: true });
	};
	return logger;
}

/**
 * KaTeX's stylesheet names each of its fonts three times (woff2, woff, ttf),
 * and the build copies every file a stylesheet names. Every browser the app
 * runs in reads woff2, the first source, so the woff and ttf files (about
 * 800 KB, and gzip copies of the ttfs) went into every update and were never
 * fetched. This keeps the woff2 source alone. It fails the build when the
 * stylesheet no longer matches, so a KaTeX upgrade cannot quietly bring the
 * other formats back.
 */
function katexWoff2Only(): Plugin {
	const OTHER_FORMATS = /,url\([^)]*\.woff\) format\("woff"\),url\([^)]*\.ttf\) format\("truetype"\)/g;
	return {
		name: 'katex-woff2-only',
		enforce: 'pre',
		transform(code, id) {
			if (!/\/katex\/dist\/katex(\.min)?\.css(\?|$)/.test(id)) return;
			const faces = code.match(/@font-face/g)?.length ?? 0;
			const trimmed = code.match(OTHER_FORMATS)?.length ?? 0;
			if (faces === 0 || trimmed !== faces) {
				throw new Error(
					`katex-woff2-only: trimmed ${trimmed} of ${faces} @font-face sources in ${id}; the stylesheet's format changed`
				);
			}
			return { code: code.replace(OTHER_FORMATS, ''), map: null };
		}
	};
}

/**
 * A hover style applies only where a pointer can hover (design.md, "Press
 * and hover"). On a phone or a touch screen a tap sets :hover and leaves it
 * set until the next tap elsewhere, so a row stayed lit after you lifted
 * your finger. This wraps every rule whose selector names :hover in
 * `@media (hover: hover) and (pointer: fine)`, at build time, for app.css
 * and every component's <style> alike, so no rule has to remember to.
 *
 * Only a :hover at the top level of a selector is gated. Inside :not(),
 * :is(), :where() or :has() it means something else ("while not hovered",
 * "hovered or focused"), and gating it would drop the other half on touch.
 * A rule already inside a hover query (Tailwind's hover: variant) is left
 * alone. A rule with gated and ungated selectors is split in two.
 */
const HOVER_MEDIA = '(hover: hover) and (pointer: fine)';

function hoverAtTopLevel(selector: string): boolean {
	let depth = 0;
	for (let i = 0; i < selector.length; i++) {
		const c = selector[i];
		if (c === '(') depth++;
		else if (c === ')') depth--;
		else if (depth === 0 && selector.startsWith(':hover', i)) return true;
	}
	return false;
}

/* Vite bundles PostCSS and does not export its types, so the plugin's type
   is read off Vite's css.postcss option. */
type PostcssPlugin = NonNullable<Exclude<CSSOptions['postcss'], string | undefined>['plugins']>[number];

function hoverGate(): PostcssPlugin {
	return {
		postcssPlugin: 'virtues-hover-gate',
		Rule(rule, { AtRule }) {
			if (!rule.selector.includes(':hover')) return;
			type Ancestor = { type: string; name?: string; params?: string; parent?: unknown };
			for (let p = rule.parent as Ancestor | undefined; p; p = p.parent as Ancestor | undefined) {
				if (p.type === 'atrule' && (p.params?.includes('hover') || /keyframes/i.test(p.name ?? ''))) return;
			}
			const gated = rule.selectors.filter(hoverAtTopLevel);
			if (gated.length === 0) return;
			const media = new AtRule({ name: 'media', params: HOVER_MEDIA });
			if (gated.length === rule.selectors.length) {
				rule.replaceWith(media);
				media.append(rule);
			} else {
				media.append(rule.clone({ selectors: gated }));
				rule.selectors = rule.selectors.filter((s) => !hoverAtTopLevel(s));
				rule.after(media);
			}
		},
	};
}

export default defineConfig(({ mode }) => {
	// Load env file from project root (../..)
	const env = loadEnv(mode, '../..', '');

	return {
		envDir: '../..', // Load .env from project root
		customLogger: quietBackendDown(env.BACKEND_URL || 'http://localhost:8000'),
		plugins: [katexWoff2Only(), tailwindcss(), sveltekit()],
		css: { postcss: { plugins: [hoverGate()] } },
		define: {
			// Build identity, baked at build time — mirrors the box's build.rs.
			// GIT_COMMIT = full sha; GIT_DESCRIBE = the release tag (CI sets
			// VIRTUES_BUILD_VERSION on shallow checkouts). channel is derived from
			// the tag in $lib/build. See agents/archive/update-identity-spine.md.
			'__BUILD_COMMIT__': JSON.stringify(process.env.GIT_COMMIT || 'dev'),
			'__BUILD_VERSION__': JSON.stringify(
				process.env.GIT_DESCRIBE || process.env.VIRTUES_BUILD_VERSION || 'dev'
			),
		},
		server: {
			fs: {
				// Allow Vite to serve files from the repo root, not just apps/web/.
				// A skill's view lives in the repo's skills/ folder, outside
				// apps/web/.
				allow: ['../..']
			},
			proxy: {
				// Proxy all API and auth calls to Rust backend
				'/api': {
					target: env.BACKEND_URL || 'http://localhost:8000',
					changeOrigin: true
				},
				'/auth': {
					target: env.BACKEND_URL || 'http://localhost:8000',
					changeOrigin: true
				},
				// The box's liveness probe. Unproxied, this fell through to
				// SvelteKit and answered every request with index.html — so in
				// dev, /health returned 200 and "<!doctype html>" forever. That is
				// worse than a 404: anything asking "is the box up?" got a
				// confident yes with the box stopped. It already broke
				// SystemInfoView's version panel, and it would have broken the
				// update watcher, which waits to see the box go down before it
				// accepts it coming back. In both real deployments (a browser
				// served by the box, and the Tauri window on the :7117 reach
				// proxy) /health is same-origin and reaches the box; only dev was
				// the odd one out.
				'/health': {
					target: env.BACKEND_URL || 'http://localhost:8000',
					changeOrigin: true
				},
				// A skill's view — sandboxed-iframe HTML/JS/CSS served by core
				// (the `/api/view/query` bridge already rides `/api`). `/face`
				// is the path before the rename to skills. The `/service` proxy
				// fronts service-URL views the same way.
				'/view': {
					target: env.BACKEND_URL || 'http://localhost:8000',
					changeOrigin: true
				},
				'/service': {
					target: env.BACKEND_URL || 'http://localhost:8000',
					changeOrigin: true
				},
				// OAuth proxy redirects browser here after the dance — Rust handler
				// verifies signed state, fetches secrets via /exchange, then 302s
				// back to /sources?connected=...
				'/oauth': {
					target: env.BACKEND_URL || 'http://localhost:8000',
					changeOrigin: true
				},
				// Proxy WebSocket connections: the page socket, the terminal.
				// Every socket on the box refuses a page whose Origin is not
				// one it serves (`refuse_foreign_socket`), so the Origin goes
				// to the box as the browser sent it, never rewritten to the
				// box's own: the box would take any page in the browser for
				// its own then, its terminal's shell included. `make dev`
				// lists this dev server's origin for the page socket alone
				// (`VIRTUES_PUBLIC_ORIGINS`); the terminal refuses it.
				'/ws': {
					target: env.BACKEND_URL || 'http://localhost:8000',
					changeOrigin: true,
					ws: true
				}
			}
		}
	};
});
