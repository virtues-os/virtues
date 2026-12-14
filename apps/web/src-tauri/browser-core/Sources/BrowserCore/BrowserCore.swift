// The Mac app's web pages: each open web page is a native WKWebView that this
// core places over the app's own page, where the web view for that page
// leaves room for it (`WebPageView.svelte`). The app draws every control; this
// file owns the pages and talks to the app through two C functions that
// `web_pages.rs` calls. Commands come in as JSON, and events go out as JSON
// through one callback. agents/plan/mac-browser-plan.md, slice 1.
//
// These pages are the person's own browser. The assistant never drives them;
// it browses in the server's browser (box-browser-plan.md, decision 2). The
// Browser tab in the side pane is a separate view (`browser_host.rs`).

import AppKit
import WebKit

public typealias EventCallback = @convention(c) (UnsafePointer<CChar>) -> Void
nonisolated(unsafe) var callback: EventCallback?

func emit(_ obj: [String: Any]) {
    guard let cb = callback,
          JSONSerialization.isValidJSONObject(obj),
          let data = try? JSONSerialization.data(withJSONObject: obj),
          let s = String(data: data, encoding: .utf8) else { return }
    s.withCString { cb($0) }
}

/// A color as `#rrggbb` in sRGB, or "" for none. A color mostly see-through
/// counts as none: the bar under it would show the window, not the color.
func hexColor(_ color: NSColor?) -> String {
    guard let c = color?.usingColorSpace(.sRGB), c.alphaComponent >= 0.5 else { return "" }
    func byte(_ v: CGFloat) -> Int { Int((min(max(v, 0), 1) * 255).rounded()) }
    return String(format: "#%02x%02x%02x", byte(c.redComponent), byte(c.greenComponent), byte(c.blueComponent))
}

/// Called once, on the main thread, with the app's window, the app's own web
/// view, and the port of the app's loopback to the server.
@_cdecl("vb_init")
public func vb_init(_ window: UnsafeMutableRawPointer, _ ui: UnsafeMutableRawPointer,
                    _ loopbackPort: UInt16, _ cb: EventCallback) {
    callback = cb
    let win = Unmanaged<NSWindow>.fromOpaque(window).takeUnretainedValue()
    let view = Unmanaged<NSView>.fromOpaque(ui).takeUnretainedValue()
    MainActor.assumeIsolated { Core.shared.attach(win, ui: view, loopbackPort: loopbackPort) }
}

/// One command, as JSON. Called on the main thread.
@_cdecl("vb_command")
public func vb_command(_ json: UnsafePointer<CChar>) {
    let s = String(cString: json)
    guard let data = s.data(using: .utf8),
          let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return }
    MainActor.assumeIsolated { Core.shared.handle(obj) }
}

@MainActor
final class Core: NSObject, WKNavigationDelegate, WKUIDelegate, WKDownloadDelegate, NSWindowDelegate {
    static let shared = Core()

    weak var window: NSWindow?
    weak var ui: NSView?
    var host: NSView?
    var loopbackPort: UInt16 = 0

    var pages: [String: WKWebView] = [:]
    var observers: [String: [NSKeyValueObservation]] = [:]
    /// Sized popups ("Sign in with…") open in a small window of their own.
    var panels: [String: (panel: NSPanel, view: WKWebView)] = [:]
    var permissions: [String: (WKPermissionDecision) -> Void] = [:]
    /// The page each unanswered question came from, by its request id.
    var asking: [String: String] = [:]
    var downloads: [ObjectIdentifier: URL] = [:]
    /// Each download's progress observer, and when it last reported.
    var downloadWatch: [ObjectIdentifier: (NSKeyValueObservation, Date)] = [:]
    var keyMonitor: Any?

    /// The pages' cookies and storage, kept apart from the app's own page and
    /// from the side pane's browser. A fixed identifier, so sign-ins persist.
    lazy var store: WKWebsiteDataStore = WKWebsiteDataStore(
        forIdentifier: UUID(uuidString: "5B0E8C3A-7A51-4F7B-9C21-3C9D6E4F1A07")!)

    /// Safari's user agent with the app's name added, so sites treat the page
    /// as Safari.
    lazy var userAgent: String = {
        let v = Bundle(path: "/Applications/Safari.app")?
            .infoDictionary?["CFBundleShortVersionString"] as? String ?? "26.0"
        return "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 "
            + "(KHTML, like Gecko) Version/\(v) Safari/605.1.15"
    }()

    func attach(_ w: NSWindow, ui view: NSView, loopbackPort port: UInt16) {
        window = w
        ui = view
        host = view.superview
        loopbackPort = port
        // Keys typed while a page has focus never reach the app's page, so
        // the app's ⌘ shortcuts are passed on to it. Editing keys and the
        // menu bar's own keys stay with the page and the menu.
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { ev in
            // Local monitors run on the main thread.
            nonisolated(unsafe) let e = ev
            let passed = MainActor.assumeIsolated { Core.shared.passShortcut(e) }
            return passed ? nil : ev
        }
        Suspender.shared.start()
        emit(["type": "ready"])
    }

    func passShortcut(_ ev: NSEvent) -> Bool {
        guard ev.modifierFlags.contains(.command),
              let responder = window?.firstResponder as? NSView,
              pages.values.contains(where: { responder.isDescendant(of: $0) }),
              let key = ev.charactersIgnoringModifiers?.lowercased(), !key.isEmpty else { return false }
        let shift = ev.modifierFlags.contains(.shift)
        // Editing keys stay with the page; ⇧⌘C, Copy Link, goes to the app.
        if ["c", "v", "x", "a", "z"].contains(key) && !(key == "c" && shift) { return false }
        if menuOwns(key: key, flags: ev.modifierFlags) { return false }
        emit(["type": "shortcut", "key": key, "shift": shift,
              "alt": ev.modifierFlags.contains(.option), "ctrl": ev.modifierFlags.contains(.control)])
        return true
    }

    /// Whether the app's menu bar has an item for this key, such as ⌘Q.
    func menuOwns(key: String, flags: NSEvent.ModifierFlags) -> Bool {
        let wanted = flags.intersection([.command, .shift, .option, .control])
        func search(_ menu: NSMenu) -> Bool {
            for item in menu.items {
                if item.keyEquivalent.lowercased() == key,
                   item.keyEquivalentModifierMask.intersection([.command, .shift, .option, .control]) == wanted
                    || (item.keyEquivalent != item.keyEquivalent.lowercased()
                        && item.keyEquivalentModifierMask.union(.shift) == wanted) {
                    return true
                }
                if let sub = item.submenu, search(sub) { return true }
            }
            return false
        }
        return NSApp.mainMenu.map(search) ?? false
    }

    // MARK: geometry

    /// The app sends CSS pixels measured in its own page. Its web view runs
    /// under the title bar, and WebKit moves CSS (0,0) down by the obscured
    /// inset, so the inset is added back before converting.
    func frame(x: Double, y: Double, w: Double, h: Double) -> NSRect {
        guard let ui, let host else { return .zero }
        let top = topInset(ui)
        let r = NSRect(x: x, y: y + top, width: w, height: h)
        let local = ui.isFlipped ? r
            : NSRect(x: r.minX, y: ui.bounds.height - r.minY - r.height, width: r.width, height: r.height)
        return host.convert(local, from: ui)
    }

    /// `obscuredContentInsets.top` (macOS 26), read by name so the core also
    /// builds with the macOS 15 SDK of the release runner.
    func topInset(_ view: NSView) -> CGFloat {
        let key = "obscuredContentInsets"
        guard view.responds(to: NSSelectorFromString(key)),
              let v = view.value(forKey: key) as? NSValue else { return 0 }
        return v.edgeInsetsValue.top
    }

    func id(of wv: WKWebView) -> String? {
        pages.first { $0.value === wv }?.key ?? panels.first { $0.value.view === wv }?.key
    }

    func view(_ id: String) -> WKWebView? { pages[id] ?? panels[id]?.view }

    // MARK: pages

    func config() -> WKWebViewConfiguration {
        let c = WKWebViewConfiguration()
        c.websiteDataStore = store
        c.preferences.javaScriptCanOpenWindowsAutomatically = false
        c.preferences.isElementFullscreenEnabled = true
        Logins.shared.install(c)
        LinkPill.shared.install(c)
        extensionsConfigure(c)
        return c
    }

    @discardableResult
    func makePage(_ id: String, config: WKWebViewConfiguration? = nil) -> WKWebView {
        let wv = WKWebView(frame: .zero, configuration: config ?? self.config())
        wv.navigationDelegate = self
        wv.uiDelegate = self
        wv.customUserAgent = userAgent
        wv.allowsBackForwardNavigationGestures = true
        wv.allowsMagnification = true
        wv.isInspectable = true
        wv.isHidden = true
        host?.addSubview(wv, positioned: .above, relativeTo: ui)
        pages[id] = wv
        extensionsPage(id, event: "made")
        let changed: @Sendable (WKWebView) -> Void = { _ in
            MainActor.assumeIsolated { Core.shared.state(id) }
        }
        observers[id] = [
            wv.observe(\.title) { v, _ in changed(v) },
            wv.observe(\.url) { v, _ in changed(v) },
            wv.observe(\.isLoading) { v, _ in changed(v) },
            wv.observe(\.canGoBack) { v, _ in changed(v) },
            wv.observe(\.canGoForward) { v, _ in changed(v) },
            // How far the load has come, for the line on the header's rule.
            wv.observe(\.estimatedProgress) { v, _ in
                MainActor.assumeIsolated {
                    if v.isLoading { emit(["type": "progress", "id": id, "p": v.estimatedProgress]) }
                }
            },
            // The color the page names for itself, for its tab and the header above it.
            wv.observe(\.themeColor) { _, _ in
                MainActor.assumeIsolated { Core.shared.color(id) }
            },
        ]
        return wv
    }

    func state(_ id: String) {
        guard let wv = pages[id] else { return }
        emit([
            "type": "page", "id": id,
            "title": wv.title ?? "", "url": wv.url?.absoluteString ?? "",
            "loading": wv.isLoading, "back": wv.canGoBack, "forward": wv.canGoForward,
        ])
    }

    /// The color the page names for itself (`<meta name="theme-color">`, the
    /// one whose `media` matches the window's appearance), as `#rrggbb`, or ""
    /// when it names none. Sent when it changes and after every load, since
    /// two sites with the same color change nothing the observer sees.
    func color(_ id: String) {
        guard let wv = pages[id] else { return }
        emit(["type": "color", "id": id, "url": wv.url?.absoluteString ?? "", "color": hexColor(wv.themeColor)])
    }

    func load(_ wv: WKWebView, _ s: String) {
        guard let u = URL(string: s), let scheme = u.scheme?.lowercased(),
              ["http", "https", "about", "file"].contains(scheme) else {
            emit(["type": "nav_error", "id": id(of: wv) ?? "", "url": s, "error": "This address cannot be opened here."])
            return
        }
        // A file on this Mac, such as an HTML file opened with Virtues as your
        // browser, may read the files beside it: its pictures and styles.
        if u.isFileURL {
            wv.loadFileURL(u, allowingReadAccessTo: u.deletingLastPathComponent())
            return
        }
        wv.load(URLRequest(url: u))
    }

    /// Show a page in the given place. Other pages keep their own state: the
    /// app hides each one that leaves the screen. A page the core has not
    /// made yet is made and loads `url`.
    func show(_ id: String, _ m: [String: Any]) {
        let wv = pages[id] ?? {
            if Suspender.shared.restore(id), let v = pages[id] { return v }
            let v = makePage(id)
            if let s = m["url"] as? String, !s.isEmpty { load(v, s) }
            return v
        }()
        Suspender.shared.shown(id)
        extensionsPage(id, event: "shown")
        wv.frame = frame(x: m["x"] as? Double ?? 0, y: m["y"] as? Double ?? 0,
                         w: m["w"] as? Double ?? 0, h: m["h"] as? Double ?? 0)
        // Rounded like the space the app left for it: the corners it names
        // (tl, tr, br, bl), or all four.
        wv.wantsLayer = true
        if let layer = wv.layer {
            layer.cornerRadius = m["r"] as? Double ?? 0
            layer.maskedCorners = corners(m["corners"] as? [String], layer)
            layer.masksToBounds = true
        }
        LinkPill.shared.place(id)
        let first = wv.isHidden
        wv.isHidden = false
        if first { state(id) }
        if first, m["focus"] as? Bool ?? false { window?.makeFirstResponder(wv) }
    }

    /// The layer corners for the corners the app names. A layer's minY edge
    /// is its top on screen when its geometry is flipped an odd number of
    /// times up to the window (`contentsAreFlipped`).
    func corners(_ names: [String]?, _ layer: CALayer) -> CACornerMask {
        guard let names else {
            return [.layerMinXMinYCorner, .layerMaxXMinYCorner, .layerMinXMaxYCorner, .layerMaxXMaxYCorner]
        }
        let topIsMin = layer.contentsAreFlipped()
        var mask: CACornerMask = []
        for n in names {
            switch n {
            case "tl": mask.insert(topIsMin ? .layerMinXMinYCorner : .layerMinXMaxYCorner)
            case "tr": mask.insert(topIsMin ? .layerMaxXMinYCorner : .layerMaxXMaxYCorner)
            case "bl": mask.insert(topIsMin ? .layerMinXMaxYCorner : .layerMinXMinYCorner)
            case "br": mask.insert(topIsMin ? .layerMaxXMaxYCorner : .layerMaxXMinYCorner)
            default: break
            }
        }
        return mask
    }

    /// Hide one page, or every page when no id is given.
    func hide(_ id: String?) {
        LinkPill.shared.hide(id, now: true)
        let ids = id.map { pages[$0] == nil ? [] : [$0] } ?? Array(pages.keys)
        let hiding = ids.compactMap { pages[$0] }
        for v in hiding { v.isHidden = true }
        for i in ids { Suspender.shared.hidden(i) }
        if let r = window?.firstResponder as? NSView, hiding.contains(where: { r.isDescendant(of: $0) }),
           let ui { window?.makeFirstResponder(ui) }
    }

    /// Swap a page for a picture of itself. The app's menus are HTML, under
    /// every native page; while one is open over a page, the app shows this
    /// picture in the page's place, and `show` brings the page back.
    func freeze(_ id: String) {
        guard let wv = pages[id], !wv.isHidden else { return }
        LinkPill.shared.hide(id, now: true)
        wv.takeSnapshot(with: nil) { [weak self] image, _ in
            if let image, let tiff = image.tiffRepresentation,
               let rep = NSBitmapImageRep(data: tiff),
               let jpeg = rep.representation(using: .jpeg, properties: [.compressionFactor: 0.85]) {
                emit(["type": "frozen", "id": id,
                      "image": "data:image/jpeg;base64," + jpeg.base64EncodedString()])
            }
            self?.hide(id)
        }
    }

    func close(_ id: String) {
        Suspender.shared.forget(id)
        guard let wv = pages.removeValue(forKey: id) else { return }
        observers.removeValue(forKey: id)
        LinkPill.shared.hide(id, now: true)
        Logins.shared.forget(id)
        extensionsPage(id, event: "closed")
        wv.stopLoading()
        wv.removeFromSuperview()
        emit(["type": "closed", "id": id])
    }

    // MARK: commands

    func handle(_ m: [String: Any]) {
        let cmd = m["cmd"] as? String ?? ""
        let id = m["id"] as? String ?? ""
        let wv = view(id)
        switch cmd {
        case "show": show(id, m)
        case "hide": hide(m["id"] as? String)
        case "freeze": freeze(id)
        case "close": close(id)
        // Closing a tab in tabs on top: the page goes as a quiet one does,
        // keeping its state, so reopening the tab makes it where it was.
        case "suspend": hide(id); Suspender.shared.suspend(id)
        case "go": if let wv, let s = m["url"] as? String { load(wv, s) }
        case "back": wv?.goBack()
        case "forward": wv?.goForward()
        case "reload": wv?.reload()
        case "stop": wv?.stopLoading()
        case "focus": if let wv { window?.makeFirstResponder(wv) }
        // The page's own Back and Forward lists, nearest first, for the menu
        // that holding or right-clicking Back opens.
        case "history":
            if let list = wv?.backForwardList {
                let item = { (i: WKBackForwardListItem) in ["url": i.url.absoluteString, "title": i.title ?? ""] }
                emit(["type": "history", "id": id,
                      "back": list.backList.reversed().map(item), "forward": list.forwardList.map(item)])
            }
        // A step through those lists: -1 is one back, 1 one forward.
        case "go_index":
            if let wv, let i = m["index"] as? Int, let item = wv.backForwardList.item(at: i) { wv.go(to: item) }
        case "find": find(wv, id: id, m)
        case "capture": capture(wv, id: id)
        case "extensions_on", "extensions_list", "extension_add", "extension_remove", "extension_press":
            extensionCommand(cmd, m)
        case "default_browser": reportDefaultBrowser()
        case "make_default_browser": makeDefaultBrowser()
        case "find_clear":
            wv?.evaluateJavaScript("window.getSelection().removeAllRanges()")
        case "permission_answer":
            if let rid = m["rid"] as? String, let h = permissions.removeValue(forKey: rid) {
                asking[rid] = nil
                h((m["allow"] as? Bool ?? false) ? .grant : .deny)
            }
        case "logins_offer":
            let logins = (m["logins"] as? [[String: Any]] ?? []).compactMap { l -> Offer? in
                guard let lid = l["lid"] as? String else { return nil }
                return Offer(lid: lid, username: l["username"] as? String ?? "")
            }
            Logins.shared.offer(id, origin: m["origin"] as? String ?? "", logins: logins)
        case "fill":
            // Sent by Rust only, after Touch ID (web_pages/logins.rs).
            Logins.shared.fill(id, origin: m["origin"] as? String ?? "",
                               username: m["username"] as? String ?? "", password: m["password"] as? String ?? "")
        case "reveal":
            if let p = m["path"] as? String {
                NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: p)])
            }
        default:
            emit(["type": "error", "message": "unknown command \(cmd)"])
        }
    }

    /// Whether a page has a question you have not answered.
    func waitingOn(_ id: String) -> Bool { asking.values.contains(id) }

    func find(_ wv: WKWebView?, id: String, _ m: [String: Any]) {
        guard let wv else { return }
        let cfg = WKFindConfiguration()
        cfg.backwards = m["backwards"] as? Bool ?? false
        cfg.caseSensitive = false
        cfg.wraps = true
        let text = m["text"] as? String ?? ""
        wv.find(text, configuration: cfg) { r in
            emit(["type": "find", "id": id, "text": text, "found": r.matchFound])
        }
    }

    // MARK: navigation

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        guard let id = id(of: webView), pages[id] != nil else { return }
        state(id)
        emit(["type": "visit", "id": id, "url": webView.url?.absoluteString ?? "",
              "title": webView.title ?? "", "at": Date().timeIntervalSince1970 * 1000])
        Icons.shared.find(id, webView)
        color(id)
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        failed(webView, error)
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        failed(webView, error)
    }

    func failed(_ webView: WKWebView, _ error: Error) {
        let e = error as NSError
        // A link that became a download, or a navigation replaced by another.
        if e.domain == NSURLErrorDomain && e.code == NSURLErrorCancelled { return }
        if e.domain == "WebKitErrorDomain" && e.code == 102 { return }
        emit(["type": "nav_error", "id": id(of: webView) ?? "",
              "url": (e.userInfo[NSURLErrorFailingURLErrorKey] as? URL)?.absoluteString ?? webView.url?.absoluteString ?? "",
              "error": e.localizedDescription])
    }

    /// The app's own loopback answers as the owner, so no page is let onto it.
    func isLoopback(_ url: URL?) -> Bool {
        guard let url, loopbackPort != 0, url.port == Int(loopbackPort),
              let h = url.host()?.lowercased() else { return false }
        return h == "localhost" || h == "127.0.0.1" || h == "::1" || h == "[::1]"
    }

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void) {
        if isLoopback(action.request.url) {
            decisionHandler(.cancel)
            emit(["type": "nav_error", "id": id(of: webView) ?? "", "url": action.request.url?.absoluteString ?? "",
                  "error": "This address is your app's connection to your server, so web pages cannot open it."])
            return
        }
        // ⌘-click opens the link as a page of its own.
        if action.navigationType == .linkActivated, action.modifierFlags.contains(.command),
           let url = action.request.url {
            decisionHandler(.cancel)
            let new = "w-" + UUID().uuidString.lowercased()
            makePage(new)
            load(pages[new]!, url.absoluteString)
            emit(["type": "opened", "id": new, "opener": id(of: webView) ?? "", "url": url.absoluteString,
                  "background": true])
            return
        }
        decisionHandler(action.shouldPerformDownload ? .download : .allow)
    }

    func webView(_ webView: WKWebView, decidePolicyFor response: WKNavigationResponse,
                 decisionHandler: @escaping @MainActor (WKNavigationResponsePolicy) -> Void) {
        decisionHandler(response.canShowMIMEType ? .allow : .download)
    }

    func webView(_ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload) {
        download.delegate = self
    }

    func webView(_ webView: WKWebView, navigationResponse: WKNavigationResponse, didBecome download: WKDownload) {
        download.delegate = self
    }

    // MARK: downloads

    func download(_ download: WKDownload, decideDestinationUsing response: URLResponse,
                  suggestedFilename: String) async -> URL? {
        let dir = FileManager.default.urls(for: .downloadsDirectory, in: .userDomainMask).first
            ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Downloads")
        let name = (suggestedFilename as NSString).lastPathComponent
        let base = (name as NSString).deletingPathExtension
        let ext = (name as NSString).pathExtension
        var dest = dir.appendingPathComponent(name)
        var n = 2
        while FileManager.default.fileExists(atPath: dest.path) {
            dest = dir.appendingPathComponent(ext.isEmpty ? "\(base) \(n)" : "\(base) \(n).\(ext)")
            n += 1
        }
        let key = ObjectIdentifier(download)
        downloads[key] = dest
        emit(["type": "download", "state": "started", "name": dest.lastPathComponent, "path": dest.path,
              "url": response.url?.absoluteString ?? "", "total": max(response.expectedContentLength, 0)])
        // Bytes so far, about ten times a second, for the ring on the header's button.
        let watch = download.progress.observe(\.fractionCompleted) { progress, _ in
            let done = progress.completedUnitCount
            let total = progress.totalUnitCount
            DispatchQueue.main.async {
                MainActor.assumeIsolated { Core.shared.downloadMoved(key, done: done, total: total) }
            }
        }
        downloadWatch[key] = (watch, .distantPast)
        return dest
    }

    func downloadMoved(_ key: ObjectIdentifier, done: Int64, total: Int64) {
        guard let dest = downloads[key], let (watch, last) = downloadWatch[key],
              Date().timeIntervalSince(last) >= 0.1 else { return }
        downloadWatch[key] = (watch, Date())
        emit(["type": "download", "state": "progress", "name": dest.lastPathComponent, "path": dest.path,
              "received": max(done, 0), "total": max(total, 0)])
    }

    func downloadDidFinish(_ download: WKDownload) {
        downloadWatch.removeValue(forKey: ObjectIdentifier(download))
        guard let dest = downloads.removeValue(forKey: ObjectIdentifier(download)) else { return }
        emit(["type": "download", "state": "done", "name": dest.lastPathComponent, "path": dest.path])
    }

    func download(_ download: WKDownload, didFailWithError error: Error, resumeData: Data?) {
        downloadWatch.removeValue(forKey: ObjectIdentifier(download))
        let dest = downloads.removeValue(forKey: ObjectIdentifier(download))
        emit(["type": "download", "state": "failed", "name": dest?.lastPathComponent ?? "", "path": dest?.path ?? "",
              "error": error.localizedDescription])
    }

    // MARK: windows a page opens

    func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
                 for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
        let new = "w-" + UUID().uuidString.lowercased()
        let opener = id(of: webView) ?? ""
        if windowFeatures.width != nil || windowFeatures.height != nil {
            return openPanel(new, config: configuration, features: windowFeatures,
                             opener: opener, url: action.request.url)
        }
        let wv = makePage(new, config: configuration)
        emit(["type": "opened", "id": new, "opener": opener,
              "url": action.request.url?.absoluteString ?? "", "background": false])
        return wv
    }

    func webViewDidClose(_ webView: WKWebView) {
        guard let id = id(of: webView) else { return }
        if let p = panels[id] { p.panel.close() } else {
            close(id)
        }
    }

    func openPanel(_ id: String, config: WKWebViewConfiguration, features: WKWindowFeatures,
                   opener: String, url: URL?) -> WKWebView {
        let w = min(max(features.width?.doubleValue ?? 480, 320), 1000)
        let h = min(max(features.height?.doubleValue ?? 600, 320), 900)
        let panel = NSPanel(contentRect: NSRect(x: 0, y: 0, width: w, height: h),
                            styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
        let wv = WKWebView(frame: NSRect(x: 0, y: 0, width: w, height: h), configuration: config)
        wv.navigationDelegate = self
        wv.uiDelegate = self
        wv.customUserAgent = userAgent
        wv.isInspectable = true
        panel.contentView = wv
        panel.title = url?.host() ?? ""
        panel.delegate = self
        panel.isReleasedWhenClosed = false
        if let main = window {
            let f = main.frame
            panel.setFrameTopLeftPoint(NSPoint(x: f.midX - w / 2, y: f.maxY - 90))
            main.addChildWindow(panel, ordered: .above)
        }
        panel.makeKeyAndOrderFront(nil)
        panels[id] = (panel, wv)
        emit(["type": "popup_window", "id": id, "opener": opener, "url": url?.absoluteString ?? ""])
        return wv
    }

    func windowWillClose(_ notification: Notification) {
        guard let panel = notification.object as? NSPanel,
              let (id, p) = panels.first(where: { $0.value.panel === panel }) else { return }
        p.view.stopLoading()
        panels.removeValue(forKey: id)
        window?.removeChildWindow(panel)
        emit(["type": "popup_closed", "id": id])
    }

    // MARK: prompts

    func webView(_ webView: WKWebView, requestMediaCapturePermissionFor origin: WKSecurityOrigin,
                 initiatedByFrame frame: WKFrameInfo, type: WKMediaCaptureType,
                 decisionHandler: @escaping @MainActor (WKPermissionDecision) -> Void) {
        let rid = UUID().uuidString
        permissions[rid] = decisionHandler
        asking[rid] = id(of: webView)
        let kind: String
        switch type {
        case .camera: kind = "camera"
        case .microphone: kind = "microphone"
        default: kind = "camera and microphone"
        }
        emit(["type": "permission", "rid": rid, "id": id(of: webView) ?? "", "site": origin.host, "kind": kind])
    }

    /// The window a page's own dialog sheets onto: its popup window, or the app's.
    func sheetWindow(for webView: WKWebView) -> NSWindow? { webView.window ?? window }

    func webView(_ webView: WKWebView, runJavaScriptAlertPanelWithMessage message: String,
                 initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor () -> Void) {
        let alert = dialog(frame, message)
        alert.addButton(withTitle: "OK")
        guard let w = sheetWindow(for: webView) else { completionHandler(); return }
        alert.beginSheetModal(for: w) { _ in completionHandler() }
    }

    func webView(_ webView: WKWebView, runJavaScriptConfirmPanelWithMessage message: String,
                 initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor (Bool) -> Void) {
        let alert = dialog(frame, message)
        alert.addButton(withTitle: "OK")
        alert.addButton(withTitle: "Cancel")
        guard let w = sheetWindow(for: webView) else { completionHandler(false); return }
        alert.beginSheetModal(for: w) { r in completionHandler(r == .alertFirstButtonReturn) }
    }

    func webView(_ webView: WKWebView, runJavaScriptTextInputPanelWithPrompt prompt: String,
                 defaultText: String?, initiatedByFrame frame: WKFrameInfo,
                 completionHandler: @escaping @MainActor (String?) -> Void) {
        let alert = dialog(frame, prompt)
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 260, height: 24))
        field.stringValue = defaultText ?? ""
        alert.accessoryView = field
        alert.addButton(withTitle: "OK")
        alert.addButton(withTitle: "Cancel")
        guard let w = sheetWindow(for: webView) else { completionHandler(nil); return }
        alert.beginSheetModal(for: w) { r in completionHandler(r == .alertFirstButtonReturn ? field.stringValue : nil) }
    }

    /// A page's own dialog names the site it came from, so a page cannot pass
    /// its words off as the app's.
    func dialog(_ frame: WKFrameInfo, _ message: String) -> NSAlert {
        let alert = NSAlert()
        let host = frame.securityOrigin.host
        alert.messageText = host.isEmpty ? "This page says" : "\(host) says"
        alert.informativeText = message
        return alert
    }

    func webView(_ webView: WKWebView, runOpenPanelWith parameters: WKOpenPanelParameters,
                 initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor ([URL]?) -> Void) {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = parameters.allowsMultipleSelection
        panel.canChooseDirectories = parameters.allowsDirectories
        guard let w = sheetWindow(for: webView) else { completionHandler(nil); return }
        panel.beginSheetModal(for: w) { r in completionHandler(r == .OK ? panel.urls : nil) }
    }
}
