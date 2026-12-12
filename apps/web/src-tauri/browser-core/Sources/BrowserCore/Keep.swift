// Keeping a piece of a page with ⌘D (agents/plan/mac-browser-plan.md,
// slice 4). The core reads what the piece is: the words you selected, else
// where the page's video or audio is, else nothing, which keeps the page.
// The app saves it as a bookmark and asks for the rest in the page's row.

import WebKit

/// Runs in the app's own content world, so the page cannot see or change
/// what it reads.
let captureScript = """
const text = String(window.getSelection() || '').trim();
const media = [...document.querySelectorAll('video, audio')];
const m = media.find((e) => !e.paused) || media.find((e) => e.currentTime > 0);
return { text, t: m ? m.currentTime : null };
"""

extension Core {
    func capture(_ wv: WKWebView?, id: String) {
        guard let wv, let url = wv.url?.absoluteString else { return }
        let title = wv.title ?? ""
        wv.callAsyncJavaScript(captureScript, arguments: [:], in: nil, in: .defaultClient) { r in
            var found: [String: Any] = [:]
            if case .success(let v) = r, let d = v as? [String: Any] { found = d }
            emit(["type": "captured", "id": id, "url": url, "title": title,
                  "text": found["text"] as? String ?? "", "t": found["t"] as? Double ?? NSNull()])
        }
    }
}
