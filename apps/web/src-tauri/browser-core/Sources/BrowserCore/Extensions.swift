// Browser extensions in the web pages (agents/plan/mac-browser-plan.md,
// slice 6), on WebKit's own extension API (macOS 15.4). They are off until
// you turn them on in Settings → This Mac, and they reach only pages opened
// after that.
//
// You add one by its Chrome Web Store address. The core downloads it, shows
// what it asks to do in a native dialog, and loads it only when you agree,
// with the permissions it asked for and no others. A later request for more
// is refused. Its button's popup is a native popover, so it shows above the
// pages. Added extensions are unpacked under the app's Application Support
// folder and loaded again at launch while extensions are on.
//
// Each extension's button in the page's bar shows its icon and badge, sent to
// the app whenever they change. Updates are checked once a day: one that asks
// for nothing new is put in place quietly, and one that asks for more waits
// in Settings until you agree to it in the same dialog.

import AppKit
import WebKit

#if compiler(>=6.1)

/// One open page, as extensions see it.
@available(macOS 15.4, *)
@MainActor
final class ExtTab: NSObject, WKWebExtensionTab {
    let id: String
    init(id: String) { self.id = id }
    var view: WKWebView? { Core.shared.view(id) }

    func window(for context: WKWebExtensionContext) -> (any WKWebExtensionWindow)? { Extensions.shared }
    func webView(for context: WKWebExtensionContext) -> WKWebView? { view }
    func title(for context: WKWebExtensionContext) -> String? { view?.title }
    func url(for context: WKWebExtensionContext) -> URL? { view?.url }
    func isLoadingComplete(for context: WKWebExtensionContext) -> Bool { !(view?.isLoading ?? false) }
    func isSelected(for context: WKWebExtensionContext) -> Bool { Extensions.shared.current == id }
}

@available(macOS 15.4, *)
@MainActor
final class Extensions: NSObject, WKWebExtensionControllerDelegate, WKWebExtensionWindow {
    static let shared = Extensions()

    var controller: WKWebExtensionController?
    var tabs: [String: ExtTab] = [:]
    /// The page on screen in the main view.
    var current: String?
    /// Where the app drew the button an extension's popup points at.
    var anchor: NSRect = .zero
    /// The list last sent to the app, so an unchanged one is not sent again.
    var lastList = ""
    /// Looks for changed icons and badges while extensions are on.
    var watch: Timer?
    /// Checks for updates once a day while extensions are on.
    var updateTimer: Timer?
    /// Updates that ask for more than the extension has, by extension, with
    /// the version waiting.
    var waiting: [String: String] = [:]

    lazy var folder: URL = {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        return base.appendingPathComponent(Bundle.main.bundleIdentifier ?? "com.virtues.desktop", isDirectory: true)
            .appendingPathComponent("Extensions", isDirectory: true)
    }()

    // MARK: on and off

    func turn(on: Bool) {
        if on, controller == nil {
            let c = WKWebExtensionController(configuration: .default())
            c.delegate = self
            controller = c
            Task {
                await loadInstalled()
                await checkUpdates()
            }
            watch = Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { _ in
                MainActor.assumeIsolated { Extensions.shared.emitList(onlyIfChanged: true) }
            }
            updateTimer = Timer.scheduledTimer(withTimeInterval: 24 * 3600, repeats: true) { _ in
                // The Task's type is spelled out because an older Swift (the
                // release runner's) finds `Task { await ... }` ambiguous here.
                _ = Task<Void, Never> { @MainActor in await Extensions.shared.checkUpdates() }
            }
        } else if !on, let c = controller {
            for ctx in c.extensionContexts { try? c.unload(ctx) }
            controller = nil
            tabs = [:]
            watch?.invalidate()
            updateTimer?.invalidate()
            watch = nil
            updateTimer = nil
            emitList()
        }
    }

    /// Pages made while extensions are on carry them.
    func configure(_ c: WKWebViewConfiguration) {
        if let controller { c.webExtensionController = controller }
    }

    func pageMade(_ id: String) {
        guard let controller else { return }
        let tab = ExtTab(id: id)
        tabs[id] = tab
        controller.didOpenTab(tab)
    }

    func pageShown(_ id: String) {
        current = id
        if let tab = tabs[id] { controller?.didActivateTab(tab, previousActiveTab: nil) }
    }

    func pageClosed(_ id: String) {
        if let tab = tabs.removeValue(forKey: id) { controller?.didCloseTab(tab, windowIsClosing: false) }
        if current == id { current = nil }
    }

    // MARK: adding and removing

    func loadInstalled() async {
        let dirs = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
        for dir in dirs where dir.hasDirectoryPath {
            if let ext = try? await WKWebExtension(resourceBaseURL: dir) { load(ext, id: dir.lastPathComponent) }
        }
        emitList()
    }

    /// Load an extension you agreed to, with what it asked for at install.
    func load(_ ext: WKWebExtension, id: String) {
        guard let controller else { return }
        // A new version takes the place of the one loaded now.
        if let old = controller.extensionContexts.first(where: { $0.uniqueIdentifier == id }) { try? controller.unload(old) }
        let ctx = WKWebExtensionContext(for: ext)
        ctx.uniqueIdentifier = id
        for p in ext.requestedPermissions { ctx.setPermissionStatus(.grantedExplicitly, for: p) }
        for m in ext.allRequestedMatchPatterns { ctx.setPermissionStatus(.grantedExplicitly, for: m) }
        do {
            // Open pages are found through this window's `tabs(for:)`.
            try controller.load(ctx)
        } catch {
            emit(["type": "extension_error", "message": "\(ext.displayName ?? "That extension") could not start. \(error.localizedDescription)"])
        }
    }

    /// The Chrome Web Store id in a store address, or the id itself.
    static func storeID(_ text: String) -> String? {
        let parts = text.split(whereSeparator: { "/?#".contains($0) }).map(String.init)
        return parts.reversed().first { $0.count == 32 && $0.allSatisfy { ("a"..."p").contains(String($0)) } }
    }

    func add(_ text: String) {
        guard controller != nil else { return }
        guard let id = Extensions.storeID(text.trimmingCharacters(in: .whitespacesAndNewlines)) else {
            emit(["type": "extension_error", "message": "That is not a Chrome Web Store address. Copy the address of the extension's page in the store."])
            return
        }
        Task { await install(id) }
    }

    func install(_ id: String) async {
        let fail = { (m: String) in emit(["type": "extension_error", "message": m]) }
        let url = URL(string: "https://clients2.google.com/service/update2/crx?response=redirect&prodversion=131.0&acceptformat=crx3&x=id%3D\(id)%26uc")!
        guard let (tmp, ext) = await fetch(id, from: url, fail: fail) else { return }
        guard confirm(ext) else {
            try? FileManager.default.removeItem(at: tmp)
            return
        }
        waiting[id] = nil
        await put(id, from: tmp, fail: fail)
    }

    /// Download an extension from the store and unpack it to a folder of its own.
    func fetch(_ id: String, from url: URL, fail: (String) -> Void) async -> (URL, WKWebExtension)? {
        guard let (data, response) = try? await URLSession.shared.data(from: url),
              (response as? HTTPURLResponse)?.statusCode == 200, let zip = Extensions.zipOf(crx: data) else {
            fail("The Chrome Web Store did not send that extension. Check the address and try again.")
            return nil
        }
        let tmp = FileManager.default.temporaryDirectory.appendingPathComponent("virtues-ext-\(id)", isDirectory: true)
        try? FileManager.default.removeItem(at: tmp)
        let zipFile = tmp.appendingPathExtension("zip")
        do {
            try zip.write(to: zipFile)
            try Extensions.unzip(zipFile, into: tmp)
        } catch {
            fail("That extension could not be unpacked.")
            return nil
        }
        guard let ext = try? await WKWebExtension(resourceBaseURL: tmp) else {
            try? FileManager.default.removeItem(at: tmp)
            fail("That extension does not work in Virtues.")
            return nil
        }
        return (tmp, ext)
    }

    /// Move an unpacked extension into place and load it.
    func put(_ id: String, from tmp: URL, fail: (String) -> Void) async {
        let dest = folder.appendingPathComponent(id, isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try? FileManager.default.removeItem(at: dest)
        do { try FileManager.default.moveItem(at: tmp, to: dest) } catch {
            fail("That extension could not be saved.")
            return
        }
        if let installed = try? await WKWebExtension(resourceBaseURL: dest) { load(installed, id: id) }
        emitList()
    }

    // MARK: updates

    /// Ask the store for each extension's newest version. One that asks for
    /// nothing new is put in place; one that asks for more waits for you.
    func checkUpdates() async {
        guard let controller else { return }
        for ctx in controller.extensionContexts {
            let id = ctx.uniqueIdentifier
            let have = ctx.webExtension.version ?? "0"
            let ask = URL(string: "https://clients2.google.com/service/update2/crx?response=updatecheck&prodversion=131.0&acceptformat=crx3&x=id%3D\(id)%26v%3D\(have)%26uc")!
            guard let (data, _) = try? await URLSession.shared.data(from: ask),
                  let answer = Extensions.updateIn(String(decoding: data, as: UTF8.self)),
                  Extensions.newer(answer.version, than: have) else { continue }
            // Quiet: a failed check is tried again tomorrow.
            guard let (tmp, ext) = await fetch(id, from: answer.url, fail: { _ in }) else { continue }
            if Extensions.asksForMore(ext, than: ctx.webExtension) {
                try? FileManager.default.removeItem(at: tmp)
                waiting[id] = answer.version
            } else {
                waiting[id] = nil
                await put(id, from: tmp, fail: { _ in })
            }
        }
        emitList()
    }

    /// The version and address in the store's update answer, when it has one.
    static func updateIn(_ xml: String) -> (version: String, url: URL)? {
        guard let tag = xml.range(of: "<updatecheck[^>]*>", options: .regularExpression).map({ String(xml[$0]) }),
              tag.contains("status=\"ok\"") else { return nil }
        func attr(_ name: String) -> String? {
            guard let r = tag.range(of: "\(name)=\"[^\"]*\"", options: .regularExpression) else { return nil }
            return String(tag[r].dropFirst(name.count + 2).dropLast()).replacingOccurrences(of: "&amp;", with: "&")
        }
        guard let v = attr("version"), let c = attr("codebase"), let u = URL(string: c), u.scheme == "https" else { return nil }
        return (v, u)
    }

    /// Whether version `a` is later than `b`, compared part by part.
    static func newer(_ a: String, than b: String) -> Bool {
        let x = a.split(separator: ".").map { Int($0) ?? 0 }, y = b.split(separator: ".").map { Int($0) ?? 0 }
        for i in 0..<max(x.count, y.count) {
            let p = i < x.count ? x[i] : 0, q = i < y.count ? y[i] : 0
            if p != q { return p > q }
        }
        return false
    }

    /// Whether a new version asks for a permission or sites the old one did not.
    static func asksForMore(_ new: WKWebExtension, than old: WKWebExtension) -> Bool {
        let powers = Set(new.requestedPermissions.map(\.rawValue)).subtracting(old.requestedPermissions.map(\.rawValue))
        let sites = Set(new.allRequestedMatchPatterns.map(\.string)).subtracting(old.allRequestedMatchPatterns.map(\.string))
        return !powers.isEmpty || !sites.isEmpty
    }

    /// Show what an extension asks to do, before it is added.
    func confirm(_ ext: WKWebExtension) -> Bool {
        let alert = NSAlert()
        let name = ext.displayName ?? "This extension"
        alert.messageText = "Add \(name)?"
        let sites = ext.allRequestedMatchPatterns.map(\.string).sorted()
        let powers = ext.requestedPermissions.map(\.rawValue).sorted()
        var lines: [String] = []
        if sites.contains(where: { $0 == "<all_urls>" || $0.hasPrefix("*://*/") || $0.hasPrefix("https://*/") }) {
            lines.append("It can read and change every page you open.")
        } else if !sites.isEmpty {
            lines.append("It can read and change pages on: \(sites.joined(separator: ", ")).")
        }
        if !powers.isEmpty { lines.append("It asks for: \(powers.joined(separator: ", ")).") }
        lines.append("It gets only these. A later request for more is refused.")
        alert.informativeText = lines.joined(separator: "\n\n")
        alert.addButton(withTitle: "Add")
        alert.addButton(withTitle: "Cancel")
        return alert.runModal() == .alertFirstButtonReturn
    }

    func remove(_ id: String) {
        if let c = controller, let ctx = c.extensionContexts.first(where: { $0.uniqueIdentifier == id }) {
            try? c.unload(ctx)
        }
        try? FileManager.default.removeItem(at: folder.appendingPathComponent(id, isDirectory: true))
        emitList()
    }

    /// A CRX3 file is a header, then a zip.
    static func zipOf(crx: Data) -> Data? {
        let b = [UInt8](crx.prefix(12))
        guard b.count == 12, b[0] == 0x43, b[1] == 0x72, b[2] == 0x32, b[3] == 0x34 else {
            return crx.starts(with: [0x50, 0x4B]) ? crx : nil
        }
        let header = Int(b[8]) | Int(b[9]) << 8 | Int(b[10]) << 16 | Int(b[11]) << 24
        guard crx.count > 12 + header else { return nil }
        return crx.subdata(in: (12 + header)..<crx.count)
    }

    static func unzip(_ zip: URL, into dir: URL) throws {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/usr/bin/ditto")
        p.arguments = ["-x", "-k", zip.path, dir.path]
        try p.run()
        p.waitUntilExit()
        guard p.terminationStatus == 0 else { throw CocoaError(.fileReadCorruptFile) }
    }

    // MARK: buttons

    /// Send the added extensions, with each one's icon and badge for the page
    /// on screen. The watch sends it only when something changed.
    func emitList(onlyIfChanged: Bool = false) {
        let tab = current.flatMap { tabs[$0] }
        let list: [[String: Any]] = (controller?.extensionContexts ?? [])
            .sorted { ($0.webExtension.displayName ?? "") < ($1.webExtension.displayName ?? "") }
            .map { ctx in
                let action = ctx.action(for: tab)
                let id = ctx.uniqueIdentifier
                var item: [String: Any] = [
                    "id": id, "name": ctx.webExtension.displayName ?? id,
                    "label": action?.label ?? "", "badge": action?.badgeText ?? "",
                    "version": ctx.webExtension.version ?? "",
                ]
                let icon = action?.icon(for: CGSize(width: 16, height: 16)) ?? ctx.webExtension.icon(for: CGSize(width: 16, height: 16))
                if let png = Extensions.png(icon) { item["icon"] = png }
                if let v = waiting[id] { item["update"] = v }
                return item
            }
        let key = (try? JSONSerialization.data(withJSONObject: list, options: [.sortedKeys]))
            .map { String(decoding: $0, as: UTF8.self) } ?? ""
        let on = controller != nil
        if onlyIfChanged && key == lastList { return }
        lastList = key
        emit(["type": "extensions", "on": on, "list": list])
    }

    /// An icon as a 32-pixel PNG, for a 16-point button on a Retina screen.
    static func png(_ image: NSImage?) -> String? {
        guard let image, let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: 32, pixelsHigh: 32, bitsPerSample: 8, samplesPerPixel: 4,
            hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)
        else { return nil }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
        image.draw(in: NSRect(x: 0, y: 0, width: 32, height: 32))
        NSGraphicsContext.restoreGraphicsState()
        guard let data = rep.representation(using: .png, properties: [:]) else { return nil }
        return "data:image/png;base64," + data.base64EncodedString()
    }

    /// Press an extension's button, drawn by the app at `rect` (CSS pixels).
    func press(_ id: String, rect: NSRect) {
        guard let ctx = controller?.extensionContexts.first(where: { $0.uniqueIdentifier == id }) else { return }
        anchor = rect
        ctx.performAction(for: current.flatMap { tabs[$0] })
    }

    // MARK: WKWebExtensionWindow

    func tabs(for context: WKWebExtensionContext) -> [any WKWebExtensionTab] { Array(tabs.values) }
    func activeTab(for context: WKWebExtensionContext) -> (any WKWebExtensionTab)? { current.flatMap { tabs[$0] } }
    func windowType(for context: WKWebExtensionContext) -> WKWebExtension.WindowType { .normal }
    func windowState(for context: WKWebExtensionContext) -> WKWebExtension.WindowState { .normal }

    // MARK: WKWebExtensionControllerDelegate

    func webExtensionController(_ controller: WKWebExtensionController,
                                openWindowsFor extensionContext: WKWebExtensionContext) -> [any WKWebExtensionWindow] { [self] }

    func webExtensionController(_ controller: WKWebExtensionController,
                                focusedWindowFor extensionContext: WKWebExtensionContext) -> (any WKWebExtensionWindow)? { self }

    func webExtensionController(_ controller: WKWebExtensionController, presentActionPopup action: WKWebExtension.Action,
                                for context: WKWebExtensionContext, completionHandler: @escaping (Error?) -> Void) {
        guard let popover = action.popupPopover, let host = Core.shared.host else {
            completionHandler(nil)
            return
        }
        let r = Core.shared.frame(x: anchor.minX, y: anchor.minY, w: max(anchor.width, 1), h: max(anchor.height, 1))
        popover.behavior = .transient
        popover.show(relativeTo: r, of: host, preferredEdge: .minY)
        completionHandler(nil)
    }

    // Anything asked for after install is refused (see the file's note).
    func webExtensionController(_ controller: WKWebExtensionController,
                                promptForPermissions permissions: Set<WKWebExtension.Permission>,
                                in tab: (any WKWebExtensionTab)?, for extensionContext: WKWebExtensionContext,
                                completionHandler: @escaping (Set<WKWebExtension.Permission>, Date?) -> Void) {
        completionHandler([], nil)
    }

    func webExtensionController(_ controller: WKWebExtensionController,
                                promptForPermissionToAccess urls: Set<URL>,
                                in tab: (any WKWebExtensionTab)?, for extensionContext: WKWebExtensionContext,
                                completionHandler: @escaping (Set<URL>, Date?) -> Void) {
        completionHandler([], nil)
    }

    func webExtensionController(_ controller: WKWebExtensionController,
                                promptForPermissionMatchPatterns matchPatterns: Set<WKWebExtension.MatchPattern>,
                                in tab: (any WKWebExtensionTab)?, for extensionContext: WKWebExtensionContext,
                                completionHandler: @escaping (Set<WKWebExtension.MatchPattern>, Date?) -> Void) {
        completionHandler([], nil)
    }
}

#endif

extension Core {
    /// Extensions need macOS 15.4 and a build with its SDK. Elsewhere the
    /// commands answer that they are not available.
    func extensionCommand(_ cmd: String, _ m: [String: Any]) {
        #if compiler(>=6.1)
        if #available(macOS 15.4, *) {
            let x = Extensions.shared
            switch cmd {
            case "extensions_on": x.turn(on: m["on"] as? Bool ?? false)
            case "extensions_list": x.emitList()
            case "extension_add": x.add(m["address"] as? String ?? "")
            case "extension_remove": x.remove(m["ext"] as? String ?? "")
            case "extension_press":
                x.press(m["ext"] as? String ?? "", rect: NSRect(x: m["x"] as? Double ?? 0, y: m["y"] as? Double ?? 0,
                                                              width: m["w"] as? Double ?? 0, height: m["h"] as? Double ?? 0))
            default: break
            }
            return
        }
        #endif
        emit(["type": "extensions", "on": false, "list": [Any](), "unavailable": true])
    }

    func extensionsConfigure(_ c: WKWebViewConfiguration) {
        #if compiler(>=6.1)
        if #available(macOS 15.4, *) { Extensions.shared.configure(c) }
        #endif
    }

    func extensionsPage(_ id: String, event: String) {
        #if compiler(>=6.1)
        if #available(macOS 15.4, *) {
            switch event {
            case "made": Extensions.shared.pageMade(id)
            case "shown": Extensions.shared.pageShown(id)
            default: Extensions.shared.pageClosed(id)
            }
        }
        #endif
    }
}
