import Foundation
import UIKit
import WebKit

/// Keeps the page running while a wake or a voice session needs it.
///
/// The app keeps running in the background for the recorder, but iOS suspends
/// the web view's own processes soon after the app leaves the screen. A
/// message from the app wakes the page for as long as its handler runs, which
/// is why a backgrounded page can claim a wake. The request it then makes to
/// your server goes through the web view's network process, and the answer
/// reaches nobody until the app is opened.
///
/// WebKit keeps those processes running while a call into the page is waiting
/// for its answer. So while anyone holds the page, one call that takes two
/// seconds is always waiting: a new one starts every second.
enum PageAwake {
  private static let every: TimeInterval = 1
  private static let callSeconds = 2

  // Main thread only.
  private static var reasons = Set<String>()
  private static var timer: DispatchSourceTimer?
  private static weak var page: WKWebView?
  /// The first call of a hold says in the log how long its answer took. In a
  /// page that is running that is `callSeconds`.
  private static var noted = true

  /// Keep the page running until `release` is called with the same reason.
  static func hold(_ reason: String) {
    DispatchQueue.main.async {
      guard reasons.insert(reason).inserted, timer == nil else { return }
      noted = false
      let next = DispatchSource.makeTimerSource(queue: .main)
      next.schedule(deadline: .now(), repeating: every)
      next.setEventHandler { call() }
      timer = next
      next.resume()
    }
  }

  static func release(_ reason: String) {
    DispatchQueue.main.async {
      reasons.remove(reason)
      guard reasons.isEmpty else { return }
      timer?.cancel()
      timer = nil
    }
  }

  private static func call() {
    if page == nil { page = find() }
    let first = !noted
    noted = true
    guard let page else {
      if first { WakeTalk.shared.diag?("page: no web view to keep awake") }
      return
    }
    let asked = CACurrentMediaTime()
    page.callAsyncJavaScript(
      "await new Promise((done) => setTimeout(done, \(callSeconds * 1000)))",
      arguments: [:], in: nil, in: .page
    ) { result in
      guard first else { return }
      let took = CACurrentMediaTime() - asked
      switch result {
      case .success: WakeTalk.shared.diag?(String(format: "page: kept awake, first call answered in %.1fs", took))
      case .failure(let error):
        // The page's own message, when there is one, says more than the code.
        let ns = error as NSError
        let said = ns.userInfo["WKJavaScriptExceptionMessage"] as? String
        WakeTalk.shared.diag?(
          "page: the call to keep it awake failed after \(String(format: "%.1f", took))s: "
            + "\(ns.domain) \(ns.code)" + (said.map { ", \($0)" } ?? ""))
      }
    }
  }

  /// The app's page. The plugin is not handed the web view anywhere this
  /// file can reach, and the app has one window, so it is looked up.
  private static func find() -> WKWebView? {
    for scene in UIApplication.shared.connectedScenes {
      guard let scene = scene as? UIWindowScene else { continue }
      for window in scene.windows {
        if let found = search(window) { return found }
      }
    }
    return nil
  }

  private static func search(_ view: UIView) -> WKWebView? {
    if let web = view as? WKWebView, web.url?.scheme == "virtues" { return web }
    for child in view.subviews {
      if let found = search(child) { return found }
    }
    return nil
  }
}
