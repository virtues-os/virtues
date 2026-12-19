import CoreLocation
import Foundation
import Photos
import UIKit

// The shared outbox and the link to the server (the reach plugin's ffi.rs).
@_silgen_name("virtues_enqueue")
private func virtues_enqueue(_ stream: UnsafePointer<CChar>, _ json: UnsafePointer<CChar>) -> Int32

// The reach plugin (ffi.rs, same linkage) asks this before each upload and
// sends the answer to the server, so the server knows what this stream is
// doing. The function writes one word into the buffer and returns its length.
@_silgen_name("virtues_set_stream_state_provider")
private func virtues_set_stream_state_provider(
  _ stream: UnsafePointer<CChar>,
  _ provider: (@convention(c) (UnsafeMutablePointer<CChar>?, Int32) -> Int32)?)

private func writeStreamState(_ state: String, _ buffer: UnsafeMutablePointer<CChar>?, _ size: Int32) -> Int32 {
  guard let buffer = buffer, size > 1 else { return -1 }
  return state.withCString { s in
    let n = min(strlen(s), Int(size) - 1)
    memcpy(buffer, s, n)
    buffer[n] = 0
    return Int32(n)
  }
}
@_silgen_name("virtues_outbox_queued")
private func virtues_outbox_queued(_ stream: UnsafePointer<CChar>) -> Int64
@_silgen_name("virtues_pairing_key")
private func virtues_pairing_key(_ buffer: UnsafeMutablePointer<CChar>, _ length: Int) -> Int32
@_silgen_name("virtues_drain_blocking")
private func virtues_drain_blocking(_ timeoutSecs: Int32) -> Int32
// When history may go, and whether the phone charges on an unmetered network
// (the reach plugin's HistoryPolicy.swift).
@_silgen_name("virtues_history_allowance")
private func virtues_history_allowance() -> Int32
@_silgen_name("virtues_power_unmetered")
private func virtues_power_unmetered() -> Int32
// Ask iOS for a background window on charge (the health plugin's BackgroundSync).
@_silgen_name("virtues_history_schedule")
private func virtues_history_schedule()

// RFC 3339 in UTC, ending in Z: the formatter's default time zone is GMT.
private let iso: ISO8601DateFormatter = {
  let f = ISO8601DateFormatter()
  f.formatOptions = [.withInternetDateTime]
  return f
}()

/// Photos collector: one record per photo or video in the library → shared
/// outbox → server. The Hidden album and shared albums are never read.
///
/// Every record carries what PhotoKit says about the photo: when and where it
/// was taken, its kind and its size. A favorite's record also carries a JPEG
/// at most 2048 pixels on its longest side. The original stays on the phone.
///
/// A pass compares the library now with the ledger: what this phone has
/// already sent to this server. A photo the ledger does not have, or has at an
/// older edit or with the other favorite state, is sent. One the ledger has and
/// the library no longer offers (deleted, hidden, or left out of Limited
/// access) is sent as removed. The ledger names the pairing it belongs to, so a
/// phone paired again sends everything again.
///
/// History, a photo older than two weeks that the ledger has never had, waits
/// for `HistoryPolicy`: it goes while the phone charges on an unmetered
/// network, or a small batch a pass once it has waited a few days and the app
/// is open. Everything newer, every edit and every removal goes at once. A
/// favorite's picture is fetched from iCloud only while the phone charges on
/// an unmetered network; until then a picture not on the phone waits.
public final class PhotosCollector: NSObject, PHPhotoLibraryChangeObserver {
  public static let shared = PhotosCollector()

  private static let stream = "photos"

  /// The longest side of a favorite's picture, in pixels.
  private static let pictureMaxPixel: CGFloat = 2048
  /// Records waiting in the outbox before a pass stops to let them leave, when
  /// the next record carries a picture. A picture is several hundred
  /// kilobytes, and the photo library keeps every one, so there is no reason
  /// to hold many copies in the queue.
  private static let maxWaitingWithPicture: Int64 = 20
  /// The same, when the next record is details only. A few hundred bytes each,
  /// and one drain sends up to a thousand records in one request, so a first
  /// sync of a large library is not sent twenty at a time.
  private static let maxWaitingDetails: Int64 = 1000
  /// Work sent between two saves of the ledger, where a favorite's picture
  /// counts `pictureWeight` and a record of details counts one. The ledger has
  /// one entry per photo in the library, so it is saved by work done, not
  /// after every few records.
  private static let saveEvery = 500
  private static let pictureWeight = 50
  /// How long one picture may take, including its download from iCloud.
  private static let pictureTimeout: TimeInterval = 60
  /// The last days always sent, as HistoryPolicy's `recentDays`.
  private static let recentDays = 14
  /// History work one pass may send when history is allowed only slowly, in
  /// the same units as `saveEvery`.
  private static let slowWork = 200
  /// Whether the last pass left history unsent, kept across launches so a
  /// background window started cold knows whether to ask for another.
  private static let historyHeldKey = "virtues.photos.historyHeld"

  /// Every pass runs here, one at a time, so a launch, a "Sync now" and a
  /// library change can never read the library twice at once.
  private let queue = DispatchQueue(label: "com.virtues.photos", qos: .utility)
  private let lock = NSLock()
  private var running = false
  private var scheduled = false
  private var observing = false
  private var changeDebounce: DispatchWorkItem?
  private var retry: DispatchWorkItem?

  /// The last pass left out a favorite whose picture was not available.
  private var picturesMissing = false

  private override init() {
    super.init()
    "photos".withCString { name in
      virtues_set_stream_state_provider(name) { buffer, size in
        writeStreamState(PhotosCollector.shared.isCollecting ? "on" : "off", buffer, size)
      }
    }
  }

  // MARK: Status

  public var isCollecting: Bool {
    lock.lock()
    defer { lock.unlock() }
    return running
  }

  private var accessStatus: PHAuthorizationStatus {
    PHPhotoLibrary.authorizationStatus(for: .readWrite)
  }

  /// Full or limited access. Limited access sees only the photos the person
  /// picked in the iOS sheet, and `limited()` says so to the device screen.
  public func authorized() -> Bool {
    let s = accessStatus
    return s == .authorized || s == .limited
  }

  public func limited() -> Bool { accessStatus == .limited }

  public func statusDict() -> [String: Any?] {
    [
      "authorized": authorized(),
      "limited": limited(),
      "collecting": isCollecting,
    ]
  }

  // MARK: Entry points

  /// Explicit opt-in: ask for library access, then start. Reading the library
  /// needs the `.readWrite` level; PhotoKit offers no read-only level and no
  /// favorites-only one.
  public func enable(_ completion: @escaping (Bool) -> Void) {
    PHPhotoLibrary.requestAuthorization(for: .readWrite) { [weak self] status in
      let ok = status == .authorized || status == .limited
      DispatchQueue.main.async {
        if ok { self?.start() }
        completion(ok)
      }
    }
  }

  /// Launch: start only if access was already given. It never prompts.
  public func resume() {
    guard authorized() else { return }
    start()
  }

  /// "Sync now": send whatever changed since the last pass.
  public func collect() {
    guard authorized() else { return }
    start()
  }

  private func start() {
    observe()
    schedule()
  }

  /// Registering before access is given can show the permission prompt, so
  /// this runs only once access exists.
  private func observe() {
    lock.lock()
    let already = observing
    observing = true
    lock.unlock()
    if already { return }
    PHPhotoLibrary.shared().register(self)
    // History may go now (the phone went on charge, or the app came on screen
    // after history waited): send what was waiting.
    NotificationCenter.default.addObserver(
      forName: Notification.Name("virtues.history.open"), object: nil, queue: nil
    ) { [weak self] _ in
      guard let self = self else { return }
      if self.picturesMissing || self.historyHeld() { self.schedule() }
    }
  }

  /// Whether a pass has left history unsent.
  public func historyHeld() -> Bool {
    UserDefaults.standard.bool(forKey: Self.historyHeldKey)
  }

  /// A library change while the app runs. PhotoKit calls this on a background
  /// queue, often several times for one edit, so the pass waits a few seconds
  /// and runs once.
  public func photoLibraryDidChange(_ changeInstance: PHChange) {
    let work = DispatchWorkItem { [weak self] in self?.schedule() }
    lock.lock()
    changeDebounce?.cancel()
    changeDebounce = work
    lock.unlock()
    DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + 5, execute: work)
  }

  /// Queue one pass. A trigger that arrives while a pass is waiting is folded
  /// into it; one that arrives while a pass runs queues exactly one more, so
  /// a change made mid-pass is still read.
  private func schedule() {
    lock.lock()
    if scheduled {
      lock.unlock()
      return
    }
    scheduled = true
    lock.unlock()
    queue.async { [weak self] in
      guard let self = self else { return }
      self.lock.lock()
      self.scheduled = false
      self.running = true
      self.lock.unlock()
      self.run()
      self.lock.lock()
      self.running = false
      self.lock.unlock()
    }
  }

  private func run() {
    guard authorized(), let pairing = pairingKey() else { return }
    // Ask iOS for time to finish if the app is sent to the background
    // mid-pass. When the time runs out the pass just pauses.
    var task = UIBackgroundTaskIdentifier.invalid
    task = UIApplication.shared.beginBackgroundTask(withName: "virtues.photos") {
      UIApplication.shared.endBackgroundTask(task)
      task = .invalid
    }
    defer {
      if task != .invalid { UIApplication.shared.endBackgroundTask(task) }
    }
    pass(pairing)
  }

  // MARK: The pass

  private func pass(_ pairing: String) {
    let startedUnmetered = virtues_power_unmetered() == 1
    var ledger = loadLedger(pairing)
    let photos = fetchPhotos()

    if !sendRemovals(photos, &ledger) { return }

    var unsaved = 0
    var missing = false
    let recentFloor = Date().addingTimeInterval(-TimeInterval(Self.recentDays) * 86_400)
    // Asked at the first photo that is history, so a pass with none asks
    // nothing. Nil until then.
    var allowance: Int32? = nil
    var slowLeft = Self.slowWork
    var held = false
    for index in 0..<photos.count {
      let asset = photos.object(at: index)
      let stamp = Self.stamp(asset)
      if ledger[asset.localIdentifier] == stamp { continue }
      // History: never sent, and older than two weeks. An edit or a new
      // favorite on an old photo is in the ledger already, so it goes now.
      if ledger[asset.localIdentifier] == nil, let created = asset.creationDate, created < recentFloor {
        if allowance == nil { allowance = virtues_history_allowance() }
        let work = asset.isFavorite ? Self.pictureWeight : 1
        switch allowance {
        case 2:
          break
        case 1 where slowLeft >= work:
          slowLeft -= work
        default:
          held = true
          continue
        }
      }
      guard makeRoom(Self.limit(asset)) else {
        // The queue is full and the server did not take any of it. What is
        // left goes on a later pass: the next launch, library change, sync or
        // this retry, whichever comes first.
        saveLedger(ledger, pairing)
        retryLater()
        return
      }
      var ok = true
      autoreleasepool {
        guard let record = record(asset) else {
          // Only a favorite's picture can arrive later. A photo with no
          // creation date never will, so it does not ask for a retry.
          if asset.isFavorite { missing = true }
          return
        }
        ok = enqueue(record)
        if ok { ledger[asset.localIdentifier] = stamp }
      }
      guard ok else {
        saveLedger(ledger, pairing)
        return
      }
      unsaved += asset.isFavorite ? Self.pictureWeight : 1
      if unsaved >= Self.saveEvery {
        saveLedger(ledger, pairing)
        unsaved = 0
      }
    }
    saveLedger(ledger, pairing)
    UserDefaults.standard.set(held, forKey: Self.historyHeldKey)
    if held {
      // Ask iOS for a window on charge, and while history goes slowly come
      // back for the next batch in a few minutes.
      virtues_history_schedule()
      if allowance == 1 { retryLater() }
    }
    lock.lock()
    picturesMissing = missing
    lock.unlock()
    // The phone went on charge on an unmetered network during the pass, after
    // some pictures or some history were already left out.
    if (missing || held) && !startedUnmetered && virtues_power_unmetered() == 1 { schedule() }
  }

  /// Run another pass in a few minutes. A pass that asks again replaces the
  /// one waiting, so there is never more than one.
  private func retryLater() {
    let work = DispatchWorkItem { [weak self] in self?.schedule() }
    lock.lock()
    retry?.cancel()
    retry = work
    lock.unlock()
    DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + 300, execute: work)
  }

  /// Every photo and video, newest first, never the Hidden album.
  private func fetchPhotos() -> PHFetchResult<PHAsset> {
    let opts = PHFetchOptions()
    // PhotoKit's default, set here so that no later edit can turn it on by
    // accident.
    opts.includeHiddenAssets = false
    // The person's own library and photos synced from a computer. Shared
    // albums hold other people's photos, so they stay out.
    opts.includeAssetSourceTypes = [.typeUserLibrary, .typeiTunesSynced]
    opts.predicate = NSPredicate(
      format: "mediaType == %d OR mediaType == %d",
      PHAssetMediaType.image.rawValue, PHAssetMediaType.video.rawValue)
    opts.sortDescriptors = [NSSortDescriptor(key: "creationDate", ascending: false)]
    return PHAsset.fetchAssets(with: opts)
  }

  /// Send each photo the ledger has and the library no longer offers. A photo
  /// that is only unfavorited is still offered, and its new record says so.
  /// False when the outbox refused one.
  private func sendRemovals(_ photos: PHFetchResult<PHAsset>, _ ledger: inout [String: String]) -> Bool {
    if ledger.isEmpty { return true }
    // An empty library means it could not be read (it is still loading, or
    // iCloud Photos was just turned off), so it removes nothing.
    let any = PHFetchOptions()
    any.fetchLimit = 1
    if PHAsset.fetchAssets(with: any).count == 0 { return true }

    var now = Set<String>()
    photos.enumerateObjects { asset, _, _ in now.insert(asset.localIdentifier) }
    for id in ledger.keys.filter({ !now.contains($0) }) {
      guard enqueue(["local_id": id, "deleted": true]) else { return false }
      ledger[id] = nil
    }
    return true
  }

  /// How many records may wait in the outbox before this photo's is added.
  private static func limit(_ a: PHAsset) -> Int64 {
    a.isFavorite ? maxWaitingWithPicture : maxWaitingDetails
  }

  /// Wait for the outbox to have fewer than `limit` records, sending what is
  /// in it. False when it is still full afterward.
  private func makeRoom(_ limit: Int64) -> Bool {
    if waiting() < limit { return true }
    _ = virtues_drain_blocking(25)
    return waiting() < limit
  }

  /// Photo records in the outbox. An error reads as full, so a queue that
  /// cannot be counted is not added to.
  private func waiting() -> Int64 {
    let n = Self.stream.withCString { virtues_outbox_queued($0) }
    return n < 0 ? Int64.max : n
  }

  // MARK: The ledger

  private struct Ledger: Codable {
    var pairing: String
    /// PhotoKit's local identifier → the edit that was sent.
    var sent: [String: String]
  }

  /// The file keeps the name it had when only favorites were sent, so a phone
  /// that updates does not send its favorites' pictures again.
  private var ledgerURL: URL? {
    try? FileManager.default.url(
      for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true
    ).appendingPathComponent("photo-favorites.json")
  }

  /// What was sent to the server this phone is paired with. Empty for another
  /// pairing, so a new server gets every photo.
  private func loadLedger(_ pairing: String) -> [String: String] {
    guard let url = ledgerURL, let data = try? Data(contentsOf: url),
      let ledger = try? JSONDecoder().decode(Ledger.self, from: data), ledger.pairing == pairing
    else { return [:] }
    return ledger.sent
  }

  private func saveLedger(_ sent: [String: String], _ pairing: String) {
    guard let url = ledgerURL else { return }
    do {
      let data = try JSONEncoder().encode(Ledger(pairing: pairing, sent: sent))
      // Readable after the first unlock: a pass can run while the phone is locked.
      try data.write(to: url, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    } catch {
      NSLog("[Photos] could not save the ledger: %@", error.localizedDescription)
    }
  }

  /// Which pairing this is, or nil on a phone that is not paired.
  private func pairingKey() -> String? {
    var buffer = [CChar](repeating: 0, count: 256)
    guard virtues_pairing_key(&buffer, buffer.count) == 0 else { return nil }
    return String(cString: buffer)
  }

  /// The edit of a photo as this version of the collector sends it. A
  /// favorite's stamp names the picture's size, so a change to that size sends
  /// every picture again. Favoriting or unfavoriting a photo changes its stamp,
  /// so the new state is sent.
  private static func stamp(_ a: PHAsset) -> String {
    let edited = a.modificationDate ?? a.creationDate
    let sent = a.isFavorite ? "\(Int(pictureMaxPixel))" : "details"
    return "\(edited?.timeIntervalSince1970 ?? 0)|\(sent)"
  }

  // MARK: Records

  private static func kind(_ a: PHAsset) -> String {
    if a.mediaType == .video { return "video" }
    if a.mediaSubtypes.contains(.photoScreenshot) { return "screenshot" }
    if a.mediaSubtypes.contains(.photoLive) { return "live_photo" }
    return "photo"
  }

  /// One photo's record. Nil for a photo with no creation date, and for a
  /// favorite whose picture is not available now: it is only in iCloud and the
  /// phone is not charging on an unmetered network. Nothing goes in the ledger
  /// then, so the next pass tries again.
  private func record(_ a: PHAsset) -> [String: Any]? {
    guard let created = a.creationDate else { return nil }
    var rec: [String: Any] = [
      "local_id": a.localIdentifier,
      "created_at": iso.string(from: created),
      "kind": Self.kind(a),
      "is_favorite": a.isFavorite,
      "width_px": a.pixelWidth,
      "height_px": a.pixelHeight,
    ]
    if a.isFavorite {
      guard let jpeg = picture(a) else { return nil }
      rec["image_data"] = jpeg.base64EncodedString()
      rec["image_mime"] = "image/jpeg"
    }
    // JSONSerialization raises on NaN or infinity, so only finite, valid
    // coordinates go.
    if let c = a.location?.coordinate, CLLocationCoordinate2DIsValid(c),
      c.latitude.isFinite, c.longitude.isFinite
    {
      rec["latitude"] = c.latitude
      rec["longitude"] = c.longitude
    }
    if a.mediaType == .video, a.duration.isFinite, a.duration > 0 {
      rec["duration_seconds"] = a.duration
    }
    if let modified = a.modificationDate {
      rec["modified_at"] = iso.string(from: modified)
    }
    return rec
  }

  /// A photo as JPEG, at most `pictureMaxPixel` on its longest side. A video
  /// gives its poster frame. The result is delivered on the main thread and
  /// waited for here, so this must run off it, which every pass does.
  private func picture(_ a: PHAsset) -> Data? {
    let w = CGFloat(a.pixelWidth)
    let h = CGFloat(a.pixelHeight)
    let longest = max(w, h)
    guard longest > 0 else { return nil }
    let factor = min(1, Self.pictureMaxPixel / longest)
    let target = CGSize(width: (w * factor).rounded(), height: (h * factor).rounded())

    // A picture kept only in iCloud is downloaded only while the phone
    // charges on an unmetered network.
    let network = virtues_power_unmetered() == 1
    let opts = PHImageRequestOptions()
    opts.deliveryMode = .highQualityFormat
    opts.resizeMode = .exact
    opts.isNetworkAccessAllowed = network

    let done = DispatchSemaphore(value: 0)
    var image: UIImage?
    let request = PHImageManager.default().requestImage(
      for: a, targetSize: target, contentMode: .aspectFit, options: opts
    ) { result, info in
      // Offline, PhotoKit can hand back a small thumbnail in place of the
      // picture. That is not the picture.
      let degraded = (info?[PHImageResultIsDegradedKey] as? Bool) == true
      let onlyInCloud = !network && (info?[PHImageResultIsInCloudKey] as? Bool) == true
      if !degraded && !onlyInCloud { image = result }
      done.signal()
    }
    if done.wait(timeout: .now() + Self.pictureTimeout) == .timedOut {
      PHImageManager.default().cancelImageRequest(request)
      return nil
    }
    return image?.jpegData(compressionQuality: 0.8)
  }

  /// The outbox keeps one row per `id` and ignores a second record with the
  /// same `id` while the first waits, so each record gets an `id` of its own:
  /// a photo favorited, removed and favorited again is three. The photo's
  /// identifier travels as `local_id`, which the server keys the photo on, and
  /// the outbox sends photo records in the order they were queued.
  private func enqueue(_ record: [String: Any]) -> Bool {
    var rec = record
    rec["id"] = "\(record["local_id"] as? String ?? "")#\(UUID().uuidString)"
    guard
      let data = try? JSONSerialization.data(withJSONObject: rec),
      let json = String(data: data, encoding: .utf8)
    else {
      // A record that cannot be encoded will never encode; skipping it keeps
      // one bad photo from stopping the pass forever.
      NSLog("[Photos] could not encode a record; skipped")
      return true
    }
    let rc = Self.stream.withCString { s in json.withCString { j in virtues_enqueue(s, j) } }
    if rc != 0 {
      NSLog("[Photos] enqueue failed rc=%d", rc)
      return false
    }
    return true
  }
}
