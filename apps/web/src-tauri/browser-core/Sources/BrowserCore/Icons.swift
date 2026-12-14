// Each page's own icon, for its tab, its row in Recents and Go to. After a
// page loads, the core reads the icons the page names in its <head>, takes
// the best one (or the site's /favicon.ico), and sends it to the app as a
// 32-pixel PNG. The app's own web view loads no pictures from the web (its
// content security policy allows its own and data: images only), so the
// icon travels as data.
//
// The request goes to the address the page names for its icon, or to the
// page's own site. No icon service is asked, and no cookies are sent.

import AppKit
import WebKit

@MainActor
final class Icons {
    static let shared = Icons()

    /// One icon a page names: where it is, and how well it would fit 32 pixels.
    struct Link: Sendable {
        let url: URL
        /// Lower is better: a sized icon of 32 pixels or more, an unsized
        /// icon, a smaller icon, then a touch icon.
        let rank: Int
        /// Within a rank: the size nearest 32 pixels first.
        let near: Int
    }

    /// Icons already drawn, as PNG data addresses, by the address they came from.
    private var drawn: [URL: String] = [:]
    /// Addresses that gave no picture, so a page does not ask them again.
    private var failed: Set<URL> = []
    /// The most icons kept between pages, so a long session does not grow without end.
    private let keep = 200

    private let session: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.timeoutIntervalForRequest = 8
        c.httpShouldSetCookies = false
        c.httpCookieAcceptPolicy = .never
        return URLSession(configuration: c)
    }()

    private static let script = """
    return [...document.querySelectorAll('link[rel][href]')]
      .filter(l => /(^|\\s)(icon|apple-touch-icon|apple-touch-icon-precomposed)(\\s|$)/i.test(l.rel))
      .map(l => ({ href: l.href, rel: l.rel.toLowerCase(), sizes: l.getAttribute('sizes') || '' }))
    """

    /// Find the icon of the page that just loaded in `wv`, and send it for page `id`.
    func find(_ id: String, _ wv: WKWebView) {
        guard let page = wv.url, let scheme = page.scheme?.lowercased(),
              scheme == "http" || scheme == "https" else { return }
        wv.callAsyncJavaScript(Icons.script, arguments: [:], in: nil, in: .defaultClient) { r in
            let list = (try? r.get()) as? [[String: Any]] ?? []
            let links = list.compactMap(Icons.link)
            MainActor.assumeIsolated { Icons.shared.fetch(id, page: page, links: links) }
        }
    }

    /// An icon from the page's list, or nil for one the app cannot use.
    nonisolated static func link(_ l: [String: Any]) -> Link? {
        guard let href = l["href"] as? String, let url = URL(string: href),
              let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https" else { return nil }
        let rel = l["rel"] as? String ?? ""
        // "32x32 16x16" names each size; "any" is a picture that scales, as an SVG.
        let sizes = (l["sizes"] as? String ?? "").lowercased().split(separator: " ")
        let px = sizes.contains("any") ? 512
            : sizes.compactMap { Int($0.split(separator: "x").first ?? "") }.max() ?? 0
        if rel.contains("apple-touch-icon") { return Link(url: url, rank: 3, near: abs(px - 32)) }
        if px == 0 { return Link(url: url, rank: 1, near: 0) }
        return Link(url: url, rank: px >= 32 ? 0 : 2, near: abs(px - 32))
    }

    private func fetch(_ id: String, page: URL, links: [Link]) {
        var order = links.sorted { ($0.rank, $0.near) < ($1.rank, $1.near) }.map(\.url)
        if let fallback = URL(string: "/favicon.ico", relativeTo: page)?.absoluteURL { order.append(fallback) }
        var seen = Set<URL>()
        order = order.filter { seen.insert($0).inserted && !failed.contains($0) }
        Task {
            // Up to three tries, best first.
            for url in order.prefix(3) {
                if let png = drawn[url] { send(id, page: page, png: png); return }
                if let png = await draw(url) {
                    if drawn.count >= keep { drawn.removeAll() }
                    drawn[url] = png
                    send(id, page: page, png: png)
                    return
                }
                failed.insert(url)
            }
        }
    }

    /// The picture at `url` as a 32-pixel PNG, or nil when it is not one.
    private func draw(_ url: URL) async -> String? {
        guard let (data, response) = try? await session.data(from: url),
              let http = response as? HTTPURLResponse, http.statusCode == 200,
              !data.isEmpty, data.count <= 1_000_000,
              let image = NSImage(data: data), image.isValid,
              image.size.width > 0, image.size.height > 0 else { return nil }
        return png32(image)
    }

    /// The page's address goes with the icon, so the app can drop an icon
    /// that arrives after the page has gone on to another site.
    private func send(_ id: String, page: URL, png: String) {
        emit(["type": "icon", "id": id, "url": page.absoluteString, "icon": png])
    }
}

/// An icon as a 32-pixel PNG data address, for a 16-point icon on a Retina
/// screen: a page's icon here, and an extension's button.
@MainActor
func png32(_ image: NSImage?) -> String? {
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
