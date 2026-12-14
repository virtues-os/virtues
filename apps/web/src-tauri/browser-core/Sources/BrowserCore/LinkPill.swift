// The address of the link under the pointer, at the page's lower left corner,
// as a browser shows it. The page is a native view drawn over the app's own
// page, so the pill is native too: anything the app drew in HTML would be
// under the page.
//
// A script in a content world of its own reports the link under the pointer.
// Scripts on the page cannot see that world or post to its handler, so a page
// cannot put its own words in the pill.

import AppKit
import WebKit

@MainActor let linkWorld = WKContentWorld.world(name: "virtuesLinks")

let linkScript = """
(() => {
  let last = '';
  const linkOf = (t) => {
    const a = t instanceof Element ? t.closest('a[href],area[href]') : null;
    const h = a && typeof a.href === 'string' ? a.href : '';
    return /^(https?|file|mailto):/i.test(h) ? h : '';
  };
  // The pill moves to the right corner when the pointer is over its place.
  const post = (href, e) => {
    const side = e && e.clientY > innerHeight - 56 && e.clientX < Math.min(560, innerWidth / 2) ? 'right' : 'left';
    const key = href && href + ' ' + side;
    if (key === last) return;
    last = key;
    window.webkit.messageHandlers.virtuesLink.postMessage({ href, side });
  };
  document.addEventListener('mouseover', (e) => post(linkOf(e.target), e), true);
  document.addEventListener('mouseout', (e) => { if (!e.relatedTarget) post('', null); }, true);
  addEventListener('blur', () => post('', null));
  addEventListener('pagehide', () => post('', null));
})();
"""

@MainActor
final class LinkPill: NSObject, WKScriptMessageHandler {
    static let shared = LinkPill()

    let pill = PillView()
    /// The page whose link the pill shows.
    var owner: String?
    var right = false

    func install(_ c: WKWebViewConfiguration) {
        c.userContentController.addUserScript(WKUserScript(
            source: linkScript, injectionTime: .atDocumentEnd, forMainFrameOnly: true, in: linkWorld))
        c.userContentController.add(self, contentWorld: linkWorld, name: "virtuesLink")
    }

    nonisolated func userContentController(_ ucc: WKUserContentController, didReceive message: WKScriptMessage) {
        MainActor.assumeIsolated { received(message) }
    }

    func received(_ message: WKScriptMessage) {
        // Pages only: a sign-in window opened by a page has no pill.
        guard let wv = message.webView,
              let id = Core.shared.pages.first(where: { $0.value === wv })?.key,
              let body = message.body as? [String: Any] else { return }
        let href = body["href"] as? String ?? ""
        guard !href.isEmpty, !wv.isHidden, let url = URL(string: href) else {
            hide(id)
            return
        }
        owner = id
        right = body["side"] as? String == "right"
        pill.say(url, appearance: wv.effectiveAppearance)
        place(id)
        // It appears at once and fades out (`hide`).
        pill.layer?.removeAllAnimations()
        pill.alphaValue = 1
        pill.isHidden = false
    }

    /// Keep the pill at its page's corner, as the page moves.
    func place(_ id: String) {
        guard owner == id, let wv = Core.shared.pages[id], let host = wv.superview else { return }
        if pill.superview !== host || host.subviews.last !== pill {
            pill.removeFromSuperview()
            host.addSubview(pill, positioned: .above, relativeTo: nil)
        }
        let f = wv.frame
        let inset: CGFloat = 12
        let size = pill.fit(maxWidth: min(520, f.width - inset * 2))
        let x = right ? f.maxX - inset - size.width : f.minX + inset
        let y = host.isFlipped ? f.maxY - inset - size.height : f.minY + inset
        pill.frame = NSRect(x: x, y: y, width: size.width, height: size.height)
    }

    /// Fade the pill out, if it is showing `id`'s link; `now` takes it away at once.
    func hide(_ id: String?, now: Bool = false) {
        guard owner != nil, id == nil || owner == id else { return }
        owner = nil
        if now {
            pill.isHidden = true
            return
        }
        NSAnimationContext.runAnimationGroup { ctx in
            ctx.duration = 0.2
            ctx.timingFunction = CAMediaTimingFunction(controlPoints: 0.2, 0, 0, 1)
            pill.animator().alphaValue = 0
        }
    }
}

/// The pill itself: the address on one line, its host in the brighter ink.
final class PillView: NSView {
    let label = NSTextField(labelWithString: "")
    static let height: CGFloat = 24
    static let padding: CGFloat = 10

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.cornerRadius = PillView.height / 2
        layer?.borderWidth = 1
        layer?.shadowOpacity = 1
        layer?.shadowRadius = 7
        layer?.shadowOffset = NSSize(width: 0, height: -4)
        label.lineBreakMode = .byTruncatingMiddle
        label.maximumNumberOfLines = 1
        label.cell?.truncatesLastVisibleLine = true
        addSubview(label)
        isHidden = true
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    /// Clicks go to the page under the pill.
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    func say(_ url: URL, appearance: NSAppearance) {
        let dark = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        let ink = dark ? NSColor(white: 1, alpha: 1) : NSColor(white: 0.11, alpha: 1)
        let dim = dark ? NSColor(srgbRed: 0.85, green: 0.85, blue: 0.86, alpha: 1) : NSColor(white: 0.36, alpha: 1)
        layer?.backgroundColor = dark
            ? NSColor(srgbRed: 0.11, green: 0.11, blue: 0.12, alpha: 0.94).cgColor
            : NSColor(white: 1, alpha: 0.96).cgColor
        layer?.borderColor = (dark ? NSColor(white: 1, alpha: 0.06) : NSColor(white: 0, alpha: 0.08)).cgColor
        layer?.shadowColor = NSColor(white: 0, alpha: 0.18).cgColor

        let font = NSFont(name: "Avenir-Book", size: 12) ?? .systemFont(ofSize: 12)
        let (host, rest) = PillView.parts(url)
        let text = NSMutableAttributedString(string: host, attributes: [.font: font, .foregroundColor: ink])
        text.append(NSAttributedString(string: rest, attributes: [.font: font, .foregroundColor: dim]))
        let style = NSMutableParagraphStyle()
        style.lineBreakMode = .byTruncatingMiddle
        text.addAttribute(.paragraphStyle, value: style, range: NSRange(location: 0, length: text.length))
        label.attributedStringValue = text
    }

    /// The address as a person reads it: no `https://`, the host first.
    static func parts(_ url: URL) -> (String, String) {
        let s = url.absoluteString
        if url.scheme == "mailto" { return (String(s.dropFirst("mailto:".count)), "") }
        guard let scheme = url.scheme, ["http", "https"].contains(scheme), let host = url.host() else { return ("", s) }
        let after = s.dropFirst(scheme.count + 3)
        guard let at = after.range(of: host) else { return ("", String(after)) }
        let rest = after[at.upperBound...]
        return (String(after[..<at.upperBound]), rest == "/" ? "" : String(rest))
    }

    /// Size the pill to its text, no wider than `maxWidth`.
    func fit(maxWidth: CGFloat) -> NSSize {
        let p = PillView.padding
        let textWidth = ceil(label.attributedStringValue.size().width) + 4
        let w = max(PillView.height, min(maxWidth, textWidth + p * 2))
        let h = PillView.height
        let lh = ceil(label.intrinsicContentSize.height)
        label.frame = NSRect(x: p, y: (h - lh) / 2, width: w - p * 2, height: lh)
        return NSSize(width: w, height: h)
    }
}
