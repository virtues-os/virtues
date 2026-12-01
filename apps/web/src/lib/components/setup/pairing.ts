/**
 * Pairing by address and code, in words: the line `virtues pair` prints, and
 * what a failure means to the person holding the device.
 *
 * TODO(2026-11-15): `src-tauri/ui/connect.html` (its `Router`) has its own
 * copy of both, because that page is compiled into the binary and loads
 * nothing. Delete that copy when Windows and Linux carry their own copy of
 * the app and stop using connect.html (agents/plan/onboarding-diy-plan.md,
 * slice 3).
 */

/**
 * One line copied from `virtues pair` ("http://192.168.1.20:8000   123 456"),
 * or read from its QR code, into its address and code. Null when the text is
 * not that shape, so whatever was typed stays as it is.
 *
 * The QR's address carries the server's id as its user part
 * ("http://<id>@192.168.1.20:8000"). It comes back as `serverId`, and the
 * address without it. Pairing with a `serverId` refuses a server that
 * answers with any other id (virtues-reach-client `pair.rs`).
 */
export function splitPasted(text: string): { address: string; code: string; serverId?: string } | null {
	const m = String(text || '')
		.trim()
		.match(/^(\S+)\s+(\d{3})\s?(\d{3})$/);
	if (!m) return null;
	const code = m[2] + m[3];
	const pinned = m[1].match(/^(https?:\/\/)([0-9a-f]{64})@(.+)$/i);
	return pinned
		? { address: pinned[1] + pinned[3], code, serverId: pinned[2].toLowerCase() }
		: { address: m[1], code };
}

/**
 * A pairing failure in words, from what the reach plugin threw: reqwest's
 * error chain, the server's JSON error, or an OS error. Pairing by address is
 * the direct connection, this device to the server with no relay, so a
 * failure before the server answers says "directly". `paired` is true when
 * the server took the code and only this device's own side failed afterwards.
 */
export function pairError(
	raw: unknown,
	{ address, device, local = false }: { address?: string; device: string; local?: boolean },
): { paired: boolean; text: string } {
	const s = String(raw instanceof Error ? raw.message : (raw ?? ''));
	if (/isn't the server whose code you scanned/.test(s)) {
		return {
			paired: false,
			text: `The server that answered isn't the one whose code you scanned. Check that ${device} is on your server's network, then scan the code again.`,
		};
	}
	if (local) return localPairError(s, device);
	const at = String(address || 'that address')
		.replace(/^https?:\/\//, '')
		.replace(/\/+$/, '');
	const Device = device[0].toUpperCase() + device.slice(1);
	// A scanned code that failed directly was tried through the relay too
	// (virtues-reach-client `pair.rs`). Its error carries the direct one after
	// it, so these come before the direct checks below.
	if (/the server doesn't take pairing through the relay/.test(s)) {
		return {
			paired: false,
			text: `${Device} couldn't reach ${at} directly. Make sure both are on the same network, or update your server to pair from any network.`,
		};
	}
	if (/couldn't reach the server through the relay/.test(s)) {
		return {
			paired: false,
			text: `${Device} couldn't reach your server. Check that it's on and connected to the internet, then scan the code again.`,
		};
	}
	if (/bind 127\.0\.0\.1:\d+/.test(s) && /in use|os error (48|98)\b/i.test(s)) {
		return {
			paired: true,
			text: `Paired. Another copy of Virtues on ${device} is using the port it needs. Quit the other copy, then open Virtues again.`,
		};
	}
	if (/invalid_or_expired_token|\b401\b/.test(s)) {
		return {
			paired: false,
			text: "That code didn't work. It may have expired. On your server, run virtues pair for a new one.",
		};
	}
	if (/too_many_attempts|\b429\b/.test(s)) {
		return { paired: false, text: 'Too many wrong codes. Wait 30 minutes, then try a fresh code from virtues pair.' };
	}
	if (/relative URL|invalid (url|uri)|builder error|empty host|invalid port/i.test(s)) {
		return {
			paired: false,
			text: `That isn't an address ${device} can use. Type it the way virtues pair prints it, like http://192.168.1.20:8000.`,
		};
	}
	if (/dns error|failed to lookup|nodename nor servname|name or service not known|no such host/i.test(s)) {
		return {
			paired: false,
			text: `${Device} couldn't find ${at} on this network. Try the numbered address virtues pair printed. Some networks don't carry .local names.`,
		};
	}
	if (/connection refused|os error (61|111)\b/i.test(s)) {
		return {
			paired: false,
			text: `${at} is reachable, but Virtues isn't serving on that port. Check the port, usually 8000, and that the server is running.`,
		};
	}
	if (/timed out|timeout|no route to host|network is unreachable|host is down|os error (51|60|64|65|110|113)\b/i.test(s)) {
		return {
			paired: false,
			text: `${Device} couldn't reach ${at} directly. Make sure both are on the same network. Some networks and virtual machines keep devices apart.`,
		};
	}
	if (/\b404\b/.test(s)) {
		return { paired: false, text: `Something answered at ${at}, but it isn't a Virtues server. Check the address and port.` };
	}
	return { paired: false, text: "Pairing didn't finish. Try again with a fresh code from virtues pair." };
}

/**
 * A failure pairing with the server an install just put on this computer.
 * The person never saw that code (the app read it from the installer), so
 * nothing here asks them for one. Try again runs the whole install again,
 * which makes a new code.
 */
function localPairError(s: string, device: string): { paired: boolean; text: string } {
	if (/bind 127\.0\.0\.1:\d+/.test(s) && /in use|os error (48|98)\b/i.test(s)) {
		return {
			paired: true,
			text: `Paired. Another copy of Virtues on ${device} is using the port it needs. Quit the other copy, then open Virtues again.`,
		};
	}
	if (/too_many_attempts|\b429\b/.test(s)) {
		return {
			paired: false,
			text: `The server on ${device} is refusing codes for now, after too many wrong ones. Wait 30 minutes, then choose Try again.`,
		};
	}
	if (/connection refused|os error (61|111)\b|timed out|timeout/i.test(s)) {
		return {
			paired: false,
			text: `The server on ${device} isn't answering yet. Wait a minute, then choose Try again to run the install again.`,
		};
	}
	return {
		paired: false,
		text: `Virtues installed the server on ${device} but couldn't pair with it. Choose Try again to run the install again.`,
	};
}

/**
 * The server's address as this page reached it, without the scheme, for
 * saying where a paired device's server is. Only a page the server serves
 * itself knows it: a browser on the home network. The app's own copy reaches
 * its server through a loopback (`backendOrigin` is set, or the page is not
 * on http), and a loopback host is no address anyone could use elsewhere, so
 * both give null.
 */
export function servedFrom(href: string, backendOrigin: string): string | null {
	if (backendOrigin) return null;
	let u: URL;
	try {
		u = new URL(href);
	} catch {
		return null;
	}
	if (u.protocol !== 'http:' && u.protocol !== 'https:') return null;
	if (/^(localhost|.+\.localhost|127\.[\d.]+|\[::1\])$/i.test(u.hostname)) return null;
	return u.host;
}

/**
 * A server's name for a list: what discovery reports ("virtues",
 * "virtues-4812"), less the product name, and "Your server" when nothing is
 * left.
 */
export function serverLabel(name: string | null | undefined): string {
	const rest = String(name || '')
		.replace(/^[^A-Za-z0-9]+|[^A-Za-z0-9]+$/g, '')
		.replace(/^Virtues[-_ ]?/i, '')
		.replace(/[-_]+/g, ' ')
		.replace(/^box$/i, '')
		.trim();
	if (/^\d+$/.test(rest)) return `Virtues ${rest}`;
	return rest || 'Your server';
}
