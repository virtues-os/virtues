// Saving and filling passwords (agents/plan/mac-browser-plan.md, slice 3).
//
// A script in its own content world finds sign-in forms, says where the
// username field is, and reports what was typed when the form is sent. The
// page's own scripts cannot see that world, call its functions or read its
// messages.
//
// Saved logins live on your server (`credentials`, Drive → Passwords). This
// core never stores one. Rust (`web_pages/logins.rs`) looks them up, and the
// core shows "Sign in as …" in a popover at the username field. Picking one
// asks for Touch ID, then Rust fetches that password through the reveal
// route and hands it to `fill`, which types it in and drops it. The app's web
// UI only ever hears the site and the username.

import AppKit
import LocalAuthentication
import WebKit

@MainActor let autofillWorld = WKContentWorld.world(name: "virtuesAutofill")

/// Runs in every frame of every page, in `autofillWorld`. A sign-in form
/// inside a frame belongs to the frame's own site, as in Safari.
let autofillScript = """
(() => {
  const post = (m) => webkit.messageHandlers.virtuesForms.postMessage(m);
  // Where this frame sits in the top page's viewport, so the popover lands
  // on a field inside a frame. A frame asks its parent, which adds where it
  // sits itself. A forged answer can only move the popover.
  const asks = new Map();
  let asked = 0;
  function where() {
    if (window === window.top) return Promise.resolve({ x: 0, y: 0 });
    return new Promise((done) => {
      const k = 'virtues-' + (++asked) + '-' + Math.random();
      asks.set(k, done);
      window.parent.postMessage({ __virtuesWhere: k }, '*');
      setTimeout(() => { if (asks.delete(k)) done({ x: 0, y: 0 }); }, 300);
    });
  }
  window.addEventListener('message', async (e) => {
    const d = e.data;
    if (!d || typeof d !== 'object') return;
    if (typeof d.__virtuesWhere === 'string') {
      const el = [...document.querySelectorAll('iframe, frame')].find((f) => f.contentWindow === e.source);
      if (!el) return;
      const r = el.getBoundingClientRect();
      const me = await where();
      e.source.postMessage({ __virtuesHere: d.__virtuesWhere,
        x: me.x + r.left + el.clientLeft, y: me.y + r.top + el.clientTop }, '*');
    } else if (typeof d.__virtuesHere === 'string' && e.source === window.parent) {
      const done = asks.get(d.__virtuesHere);
      if (done) { asks.delete(d.__virtuesHere); done({ x: +d.x || 0, y: +d.y || 0 }); }
    }
  });
  const shown = (e) => e && e.offsetParent !== null;
  // A sign-in form, or the first page of one that asks for the email
  // before the password. A first page counts only with a field marked as a
  // username or an email, so a search box is not taken for one.
  function findForm() {
    const pw = [...document.querySelectorAll('input[type=password]')].find(shown);
    if (pw) {
      const scope = pw.form || document;
      const user = [...scope.querySelectorAll('input[autocomplete~=username], input[type=email], input[name*=user i], input[name*=email i], input[name*=login i], input[type=text]')]
        .find(shown);
      return { pw, user, form: pw.form };
    }
    const user = [...document.querySelectorAll('input[autocomplete~=username], input[type=email]')].find(shown);
    return user ? { pw: null, user, form: user.form } : null;
  }
  const rectOf = async (el) => { const r = el.getBoundingClientRect(); const o = await where();
    return { x: r.left + o.x, y: r.top + o.y, w: r.width, h: r.height }; };
  let seen = null;
  let sent = '';
  function report(f) {
    const username = f.user ? f.user.value.trim() : '';
    if (!f.pw) {
      if (username) post({ kind: 'username_sent', username });
      return;
    }
    const password = f.pw.value;
    if (!password || username + '\\n' + password === sent) return;
    sent = username + '\\n' + password;
    post({ kind: 'submitted', username, password });
  }
  function scan() {
    const f = findForm();
    const key = f && (f.pw || f.user);
    if (!f || key === seen) return;
    seen = key;
    const anchor = f.user || f.pw;
    const fields = [f.user, f.pw].filter(Boolean);
    const focused = fields.includes(document.activeElement);
    rectOf(anchor).then((rect) =>
      post({ kind: 'login_form', step: f.pw ? 'password' : 'username', rect, focused }));
    for (const el of fields) {
      el.addEventListener('focus', () => rectOf(anchor).then((rect) => post({ kind: 'field_focus', rect })));
      el.addEventListener('keydown', (e) => { if (e.key === 'Enter') report(f); }, true);
    }
    if (f.form) f.form.addEventListener('submit', () => report(f), true);
    document.addEventListener('click', (e) => {
      if (seen !== key) return;
      const b = e.target.closest && e.target.closest('button, input[type=submit], [role=button]');
      if (b && (!f.form || f.form.contains(b) || !b.form)) report(f);
    }, true);
  }
  scan();
  new MutationObserver(scan).observe(document.documentElement, { childList: true, subtree: true });
  // A null password fills the username alone, on a first page. `o` is the
  // site the login was saved for; a frame that has moved on fills nothing.
  window.__virtuesFill = (u, p, o) => {
    if (location.origin !== o) return false;
    const f = findForm(); if (!f) return false;
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
    const set = (el, v) => { el.focus(); setter.call(el, v);
      el.dispatchEvent(new Event('input', { bubbles: true }));
      el.dispatchEvent(new Event('change', { bubbles: true })); };
    if (f.user && u) set(f.user, u);
    if (!f.pw) return !!f.user;
    if (p === null) return false;
    set(f.pw, p);
    sent = (f.user ? f.user.value.trim() : '') + '\\n' + p;
    return true;
  };
})();
"""

/// A saved login offered on a page: its id on your server and its username.
struct Offer { let lid: String; let username: String }

@MainActor
final class Logins: NSObject, WKScriptMessageHandler {
    static let shared = Logins()

    /// The logins offered on each page, and the origin they were offered for.
    var offers: [String: (origin: String, logins: [Offer])] = [:]
    /// Where each page's sign-in field is, in its own coordinates, and
    /// whether the cursor is in it.
    var fields: [String: (rect: NSRect, focused: Bool, step: String)] = [:]
    /// The username sent on a sign-in's first page, for the password page
    /// that follows on the same site.
    var sentUsername: [String: (origin: String, username: String, at: Date)] = [:]
    /// The frame each page's sign-in form is in, and that frame's site. A
    /// login is offered, filled and saved for this site, not the page's.
    var form: [String: (frame: WKFrameInfo, origin: String)] = [:]
    var popover: NSPopover?

    func install(_ c: WKWebViewConfiguration) {
        c.userContentController.addUserScript(WKUserScript(
            source: autofillScript, injectionTime: .atDocumentEnd, forMainFrameOnly: false, in: autofillWorld))
        c.userContentController.add(self, contentWorld: autofillWorld, name: "virtuesForms")
    }

    /// The origin as a saved login's site is written: scheme, host, and a
    /// port only when it is not the scheme's own.
    static func origin(_ o: WKSecurityOrigin) -> String {
        var s = "\(o.protocol)://\(o.host)"
        if o.port != 0 && !(o.protocol == "https" && o.port == 443) && !(o.protocol == "http" && o.port == 80) {
            s += ":\(o.port)"
        }
        return s
    }

    /// The host of an origin, as a person reads it.
    static func host(_ origin: String) -> String {
        origin.components(separatedBy: "://").last ?? origin
    }

    static func origin(of url: URL?) -> String {
        guard let url, let scheme = url.scheme?.lowercased(), let host = url.host()?.lowercased() else { return "" }
        var s = "\(scheme)://\(host)"
        if let p = url.port, !(scheme == "https" && p == 443) && !(scheme == "http" && p == 80) { s += ":\(p)" }
        return s
    }

    nonisolated func userContentController(_ ucc: WKUserContentController, didReceive message: WKScriptMessage) {
        MainActor.assumeIsolated { received(message) }
    }

    func received(_ message: WKScriptMessage) {
        guard let wv = message.webView,
              let id = Core.shared.id(of: wv),
              let body = message.body as? [String: Any] else { return }
        // The origin WebKit vouches for, never one the page could report.
        let origin = Logins.origin(message.frameInfo.securityOrigin)
        guard origin.hasPrefix("https://") || origin.hasPrefix("http://") else { return }
        switch body["kind"] as? String {
        case "login_form":
            form[id] = (message.frameInfo, origin)
            fields[id] = (rect(body["rect"]), body["focused"] as? Bool ?? false, body["step"] as? String ?? "password")
            offers[id] = nil
            emit(["type": "login_form", "id": id, "origin": origin])
        case "field_focus":
            guard form[id]?.origin == origin else { return }
            form[id] = (message.frameInfo, origin)
            if let f = fields[id] { fields[id] = (rect(body["rect"]), true, f.step) }
            showOffer(id)
        case "username_sent":
            if let u = body["username"] as? String, !u.isEmpty { sentUsername[id] = (origin, u, Date()) }
        case "submitted":
            let password = body["password"] as? String ?? ""
            guard !password.isEmpty else { return }
            var username = body["username"] as? String ?? ""
            if username.isEmpty, let sent = recentUsername(id, origin: origin) { username = sent }
            // Goes to Rust only, which keeps it until you answer and never
            // passes it to the app's page (web_pages/logins.rs).
            emit(["type": "login_submitted", "id": id, "origin": origin,
                  "username": username, "password": password])
        default: break
        }
    }

    /// The username sent on this page's first sign-in page in the last ten
    /// minutes, on the same site.
    func recentUsername(_ id: String, origin: String) -> String? {
        guard let s = sentUsername[id], s.origin == origin, Date().timeIntervalSince(s.at) < 600 else { return nil }
        return s.username
    }

    func rect(_ v: Any?) -> NSRect {
        let r = v as? [String: Any] ?? [:]
        return NSRect(x: r["x"] as? Double ?? 0, y: r["y"] as? Double ?? 0,
                      width: r["w"] as? Double ?? 0, height: r["h"] as? Double ?? 0)
    }

    /// Rust found saved logins for the page's site.
    func offer(_ id: String, origin: String, logins: [Offer]) {
        guard form[id]?.origin == origin else { return }
        offers[id] = (origin, logins)
        if fields[id]?.focused == true { showOffer(id) }
    }

    func showOffer(_ id: String) {
        guard var (origin, logins) = offers[id], !logins.isEmpty,
              let wv = Core.shared.view(id), !wv.isHidden, wv.window != nil,
              form[id]?.origin == origin,
              let field = fields[id]?.rect else { return }
        // On a password page after a first page, only the account you named.
        if fields[id]?.step == "password", let sent = recentUsername(id, origin: origin) {
            let named = logins.filter { $0.username == sent }
            if !named.isEmpty { logins = named }
        }
        popover?.close()
        let stack = NSStackView()
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 2
        stack.edgeInsets = NSEdgeInsets(top: 6, left: 6, bottom: 6, right: 6)
        // A form in a frame from another site names that site.
        let elsewhere = origin != Logins.origin(of: wv.url)
        let site = Logins.host(origin)
        for login in logins.prefix(6) {
            let who = login.username.isEmpty ? "your saved login" : login.username
            let b = PickButton(title: elsewhere ? "Sign in to \(site) as \(who)" : "Sign in as \(who)") {
                [weak self] in self?.pick(id, login)
            }
            stack.addArrangedSubview(b)
        }
        let vc = NSViewController()
        vc.view = stack
        let p = NSPopover()
        p.contentViewController = vc
        p.behavior = .transient
        p.animates = false
        // CSS pixels in the page's viewport, scaled by the page's zoom.
        let z = wv.pageZoom * wv.magnification
        var r = NSRect(x: field.minX * z, y: field.minY * z, width: max(field.width * z, 1), height: max(field.height * z, 1))
        if !wv.isFlipped { r.origin.y = wv.bounds.height - r.maxY }
        guard wv.bounds.intersects(r) else { return }
        p.show(relativeTo: r, of: wv, preferredEdge: .maxY)
        popover = p
    }

    /// Touch ID, or the Mac's password where there is no sensor, before
    /// every fill. Cancel fills nothing.
    func pick(_ id: String, _ login: Offer) {
        popover?.close()
        popover = nil
        guard let wv = Core.shared.view(id), let origin = offers[id]?.origin,
              let at = form[id], at.origin == origin else { return }
        // A first page asks only for the username, which is not a secret:
        // it is filled with no Touch ID and no password fetched.
        if fields[id]?.step == "username" {
            wv.callAsyncJavaScript("return window.__virtuesFill(u, null, o)", arguments: ["u": login.username, "o": origin],
                                   in: at.frame, in: autofillWorld) { _ in }
            return
        }
        let ctx = LAContext()
        ctx.localizedCancelTitle = "Cancel"
        var err: NSError?
        guard ctx.canEvaluatePolicy(.deviceOwnerAuthentication, error: &err) else {
            emit(["type": "fill_failed", "id": id, "message": "Your Mac cannot confirm it's you, so the password was not filled."])
            return
        }
        let host = Logins.host(origin)
        ctx.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: "fill your saved password for \(host)") { ok, _ in
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    guard ok else { return }
                    emit(["type": "fill_wanted", "id": id, "origin": origin, "lid": login.lid])
                }
            }
        }
    }

    /// Type a login into the page, if it is still on the site it was saved for.
    func fill(_ id: String, origin: String, username: String, password: String) {
        guard let wv = Core.shared.view(id), let at = form[id], at.origin == origin else {
            emit(["type": "fill_failed", "id": id, "message": "The page moved to another site, so the password was not filled."])
            return
        }
        wv.callAsyncJavaScript("return window.__virtuesFill(u, p, o)", arguments: ["u": username, "p": password, "o": origin],
                               in: at.frame, in: autofillWorld) { r in
            if case .success(let v) = r, (v as? Bool) == true { return }
            emit(["type": "fill_failed", "id": id, "message": "The sign-in form changed, so the password was not filled. Try again."])
        }
    }

    func forget(_ id: String) {
        form[id] = nil
        offers[id] = nil
        fields[id] = nil
        sentUsername[id] = nil
    }
}

/// A plain borderless row button that runs a closure.
final class PickButton: NSButton {
    let run: () -> Void
    init(title: String, run: @escaping () -> Void) {
        self.run = run
        super.init(frame: .zero)
        self.title = title
        bezelStyle = .accessoryBarAction
        isBordered = true
        target = self
        action = #selector(clicked)
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    @objc func clicked() { run() }
}
