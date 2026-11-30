import CollectorPolicy
import Foundation
import Network

class Uploader {
    private let queue: Queue
    private let config: Config
    private var timer: DispatchSourceTimer?

    /// Resolved `mac_ingest` webhook applet id. Normally comes from
    /// `config.skillIds`; refetched into here when that one is dead.
    ///
    /// Takes precedence over `config.skillIds` once set. It has to: the
    /// config is a `let` read from disk at pair time, so if the id there ever
    /// stops existing box-side there is no other way to move off it.
    private var cachedAppletId: String?

    /// Set when the box answers 404 for the id we used, which means that id is
    /// gone — the applet was deleted, re-created, or renamed. Distinct from the
    /// transient failures the backoff is for: retrying a 404 with the same id
    /// never succeeds, however long you wait. Cleared once a refetch produces
    /// a new one.
    private var appletIdIsStale = false

    // Thread-safe state management
    private let stateQueue = DispatchQueue(label: "com.virtues.uploader.state")
    private var _consecutive401Errors = 0
    private let max401Errors = 3 // Pause after 3 consecutive 401s (~15 minutes)
    private var _isAuthPaused = false
    private var _authPauseUntil: Date?
    private var _authPauseDuration: TimeInterval = 3600 // Start with 1 hour
    /// One cycle at a time (see `runCycles`).
    private var _cycleRunning = false
    private var _cycleRequested = false

    private var consecutive401Errors: Int {
        get { stateQueue.sync { _consecutive401Errors } }
        set { stateQueue.sync(flags: .barrier) { _consecutive401Errors = newValue } }
    }

    private var isAuthPaused: Bool {
        get { stateQueue.sync { _isAuthPaused } }
        set { stateQueue.sync(flags: .barrier) { _isAuthPaused = newValue } }
    }

    private var authPauseUntil: Date? {
        get { stateQueue.sync { _authPauseUntil } }
        set { stateQueue.sync(flags: .barrier) { _authPauseUntil = newValue } }
    }

    private var authPauseDuration: TimeInterval {
        get { stateQueue.sync { _authPauseDuration } }
        set { stateQueue.sync(flags: .barrier) { _authPauseDuration = newValue } }
    }

    /// Messages per post. A first sync queues a whole history at once, and
    /// the cycle posts back to back until it is sent. A message is under 1 KB
    /// on the wire, so a post is at most about 2.5 MB: a few seconds over the
    /// relay and the box's insert, inside the iroh client's 30-second request
    /// cap with room for a slow link.
    private static let messagesPerPost = 2500
    /// The size the next post uses (`UploadPolicy.MessageBatchSizer`). A post
    /// that fails to arrive halves it down to 250, since on a link too slow
    /// for 2 MB inside the cap a fixed size would time out on the same batch
    /// at every tick. A 5xx halves it down to one message, so a message the
    /// server refuses can be set aside. Each delivered post doubles it back.
    /// Only used inside a cycle.
    private var batchSizer = UploadPolicy.MessageBatchSizer(
        maximum: Uploader.messagesPerPost, transportFloor: 250)
    /// App events and browser visits per post.
    private let recordsPerPost = 500

    /// Attachments go at most once per 5-minute tick. The extra cycles a
    /// backlog asks for skip them, so a first sync does not send gigabytes at
    /// once. The spacing is a little under five minutes so the ticks keep
    /// sending them.
    private let attachmentSpacing: TimeInterval = 240
    /// Only read and written inside a cycle, and cycles never overlap.
    private var lastAttachmentRun = Date.distantPast

    /// Callback invoked after successful upload
    var onUploadComplete: (() -> Void)?

    /// Callback invoked when auth fails repeatedly
    var onAuthFailure: (() -> Void)?

    /// Whether the current network path is expensive or constrained, for
    /// holding attachment bytes (`UploadPolicy.mayUploadAttachments`).
    private let pathMonitor = NWPathMonitor()
    private var _linkIsMetered = false
    private var linkIsMetered: Bool {
        get { stateQueue.sync { _linkIsMetered } }
        set { stateQueue.sync(flags: .barrier) { _linkIsMetered = newValue } }
    }

    init(queue: Queue, config: Config) {
        self.queue = queue
        self.config = config
    }

    func start() {
        print("Starting uploader (5-minute intervals)...")

        pathMonitor.pathUpdateHandler = { [weak self] path in
            guard let self else { return }
            let metered = !UploadPolicy.mayUploadAttachments(
                isExpensive: path.isExpensive, isConstrained: path.isConstrained)
            if metered != self.linkIsMetered {
                print(metered
                    ? "📎 This network is metered or in Low Data Mode: attachments wait until it isn't"
                    : "📎 Network no longer metered: attachments resume")
            }
            self.linkIsMetered = metered
        }
        pathMonitor.start(queue: DispatchQueue(label: "com.virtues.uploader.path"))

        // Upload immediately on start
        Task {
            await runCycles()
        }

        // Create dispatch timer for reliable firing in menu bar app
        // This works even when menus are open, unlike NSTimer/RunLoop
        let newTimer = DispatchSource.makeTimerSource(queue: .main)
        newTimer.schedule(deadline: .now() + 300, repeating: 300) // 5 minutes
        newTimer.setEventHandler { [weak self] in
            guard let self = self else { return }
            Task {
                await self.runCycles()
            }
        }
        newTimer.resume()
        self.timer = newTimer
    }

    func stop() {
        timer?.cancel()
        timer = nil
        pathMonitor.cancel()
        print("Uploader stopped")
    }

    /// Upload now rather than on the next tick: the message monitor calls this
    /// while it is queueing a backlog. A cycle already running goes round once
    /// more instead of a second one starting beside it.
    func kick() {
        Task {
            await runCycles()
        }
    }

    /// Run cycles until no one asked for another.
    ///
    /// Cycles never overlap. Two at once would read the same pending rows and
    /// post them twice, and the box runs one `mac_ingest` at a time, so the
    /// second post would be refused anyway. A tick or kick that arrives while
    /// a cycle runs asks for one more pass instead.
    private func runCycles() async {
        let claimed: Bool = stateQueue.sync {
            if _cycleRunning {
                _cycleRequested = true
                return false
            }
            _cycleRunning = true
            _cycleRequested = false
            return true
        }
        guard claimed else { return }
        while true {
            await upload()
            let again: Bool = stateQueue.sync {
                if _cycleRequested {
                    _cycleRequested = false
                    return true
                }
                _cycleRunning = false
                return false
            }
            if !again { return }
        }
    }

    @discardableResult
    private func upload() async -> (uploaded: Int, failed: Int) {
        // Check if uploads are paused due to auth failures
        if isAuthPaused {
            if let pauseUntil = authPauseUntil, Date() < pauseUntil {
                let timeRemaining = Int(pauseUntil.timeIntervalSinceNow / 60)
                print("⏸️ Uploads paused due to auth failure (resuming in \(timeRemaining) minutes)")
                return (0, 0)
            } else {
                // Pause expired, try again
                print("🔄 Auth pause expired, resuming uploads...")
                isAuthPaused = false
                authPauseUntil = nil
                consecutive401Errors = 0
            }
        }

        var totalUploaded = 0
        var totalFailed = 0

        // Combined batches → the single `mac_ingest` webhook applet, posted
        // back to back while any stream filled its batch. A post that fails
        // ends the run of posts and the next tick tries again, except while a
        // 5xx is being narrowed to one message: those posts go at once, up to
        // `UploadPolicy.maxNarrowingPostsPerCycle`.
        var narrowingPosts = 0
        while true {
            let result = await uploadBatch()
            totalUploaded += result.uploaded
            totalFailed += result.failed
            guard result.backlog else { break }
            if result.failed > 0 {
                narrowingPosts += 1
                if narrowingPosts >= UploadPolicy.maxNarrowingPostsPerCycle { break }
            }
        }
        // Once per cycle rather than per post: each one walks every uploaded
        // row, and a first sync leaves a whole history of them.
        if totalUploaded > 0 {
            do {
                try queue.cleanupOldEvents()
                try queue.cleanupOldMessages()
                try queue.cleanupOldBrowserVisits()
                try queue.cleanupOldBookmarkSnapshots()
            } catch {
                print("⚠️ Queue cleanup failed (uploads unaffected): \(error)")
            }
        }

        // Then attachment bytes and deletions, on posts of their own, after
        // the messages they belong to (see uploadAttachments).
        // Not on a metered link: a cycle can send 48 MB of attachments.
        if !isAuthPaused && !linkIsMetered
            && Date().timeIntervalSince(lastAttachmentRun) >= attachmentSpacing
        {
            lastAttachmentRun = Date()
            await uploadAttachments()
        }

        // Log summary
        if totalUploaded > 0 || totalFailed > 0 {
            print("📤 Upload summary: \(totalUploaded) successful, \(totalFailed) failed")
        }

        // Call completion callback if any records were uploaded
        if totalUploaded > 0 {
            onUploadComplete?()
        }

        return (totalUploaded, totalFailed)
    }

    /// Upload pending app events + iMessages as ONE batch to the
    /// `mac_ingest` webhook applet, authenticated by this device's iroh key.
    /// The action expects a flat payload with top-level `app_events` /
    /// `browser_history` / `imessages` arrays (see `applets/mac_ingest`).
    /// `backlog` is true when the next post should go at once: this one
    /// succeeded and a stream filled its batch, so more are probably waiting,
    /// or a 5xx is being narrowed to one message.
    private func uploadBatch() async -> (uploaded: Int, failed: Int, backlog: Bool) {
        do {
            // While a 5xx is narrowed, posts carry messages only, so a refused
            // app event or visit cannot make a message look like the cause.
            let isolating = batchSizer.isolating
            let messageBatch = batchSizer.size
            let messagesWithIds = try queue.getPendingMessages(limit: messageBatch)
            if isolating && messagesWithIds.isEmpty {
                batchSizer.queueEmpty()
            }
            let messagesOnly = isolating && !messagesWithIds.isEmpty
            let eventsWithIds = messagesOnly ? [] : try queue.getPendingEvents(limit: recordsPerPost)
            let visitsWithIds = messagesOnly ? [] : try queue.getPendingBrowserVisits(limit: recordsPerPost)
            let snapshotsWithIds = messagesOnly ? [] : try queue.getPendingBookmarkSnapshots()
            let pending =
                eventsWithIds.count + messagesWithIds.count + visitsWithIds.count
                + snapshotsWithIds.count
            if pending == 0 {
                return (0, 0, false)
            }
            let full =
                messagesWithIds.count >= messageBatch
                || eventsWithIds.count >= recordsPerPost
                || visitsWithIds.count >= recordsPerPost

            // Resolve the webhook target (from pair, else a one-shot refetch).
            guard let appletId = await macActivityAppletId() else {
                print("⚠️ No 'mac_ingest' action id — re-pair this collector " +
                      "(`virtues-collector init <token>`). Skipping upload.")
                return (0, pending, false)
            }

            print(
                "Uploading \(eventsWithIds.count) app events + \(visitsWithIds.count) visits "
                    + "+ \(messagesWithIds.count) messages…")

            // Map records to the action's field contract. app_events already
            // match (`timestamp`, `bundle_id`, `app_name`); iMessages need
            // `message_id`→`guid` and `handle_id`→`from_handle`. Browser visits
            // already match (`url`, `title`, `timestamp`, `browser`).
            let appEvents = eventsWithIds.map { $0.event.toDictionary }
            let iso = ISO8601DateFormatter()
            let imessages = messagesWithIds.map { mapMessageForWebhook($0.message.toDictionary(iso)) }
            let browserHistory = visitsWithIds.map { $0.visit.toDictionary() }
            // Per-browser FULL snapshots (absence is the delete signal on the
            // box, so a snapshot must never be sent partially). Rarely present —
            // the monitor only queues one when a bookmark file's hash moved.
            // Track WHICH ids made it into the payload: a row that fails to
            // re-parse is dropped here, and marking it uploaded anyway would
            // orphan it as sent-but-never-sent.
            var sentSnapshotIds: [Int64] = []
            var bookmarkSnapshots: [[String: Any]] = []
            for snap in snapshotsWithIds {
                guard let data = snap.recordsJSON.data(using: .utf8),
                    let records = try? JSONSerialization.jsonObject(with: data)
                else {
                    print("⚠️ bookmark snapshot[\(snap.browser)] failed to re-parse — skipping")
                    continue
                }
                bookmarkSnapshots.append(["browser": snap.browser, "records": records])
                sentSnapshotIds.append(snap.id)
            }
            var payload: [String: Any] = [
                // Sessions are stateful on the box: it holds an app's session open
                // across batches and closes it when the matching unfocus arrives. So
                // it has to know WHOSE session — two Macs (a laptop and a desktop)
                // would otherwise close each other's and produce nonsense. The action
                // receives no device identity of its own, so we send it.
                "device_id": config.deviceId,
                "app_events": appEvents,
                "browser_history": browserHistory,
                "imessages": imessages,
                // Why the box needs this: an upload carrying zero messages
                // because the user has no new messages and one carrying zero
                // because macOS is denying us `chat.db` are otherwise
                // byte-identical. Without this field the box can only notice
                // the silence, days later, and never learn the reason — which
                // is exactly how a four-day iMessage outage looked "healthy".
                "collector_health": collectorHealthPayload(),
            ]
            if !bookmarkSnapshots.isEmpty {
                payload["bookmarks"] = bookmarkSnapshots
            }

            // Host is ignored over iroh (the box is dialed by EndpointId); only
            // the path matters. Auth is this device's allowlisted key — no bearer.
            guard let url = URL(string: "\(config.apiEndpoint)/webhook/\(appletId)") else {
                print("Invalid API endpoint")
                return (0, pending, false)
            }

            var request = URLRequest(url: url)
            request.httpMethod = "POST"
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            // The box records this on the device row (middleware/auth.rs), so
            // Devices can show which collector build is delivering.
            request.setValue(Version.clientHeader, forHTTPHeaderField: "X-Virtues-Client")
            request.setValue(Version.userAgent, forHTTPHeaderField: "User-Agent")
            request.httpBody = try JSONSerialization.data(withJSONObject: payload)

            let (data, httpResponse) = try await BoxTransport.shared.send(request)

            if httpResponse.statusCode == 200 {
                try queue.markEventsAsUploaded(eventsWithIds.map { $0.id })
                try queue.markMessagesAsUploaded(messagesWithIds.map { $0.id })
                try queue.markBrowserVisitsUploaded(ids: visitsWithIds.map { $0.id })
                try queue.markBookmarkSnapshotsUploaded(ids: sentSnapshotIds)

                print(
                    "✓ Uploaded \(eventsWithIds.count) events + \(visitsWithIds.count) visits "
                        + "+ \(messagesWithIds.count) messages")
                consecutive401Errors = 0
                batchSizer.delivered()
                if isAuthPaused {
                    print("🔄 Auth successful - resuming normal uploads")
                    isAuthPaused = false
                    authPauseUntil = nil
                    authPauseDuration = 3600
                }
                return (pending, 0, full)
            } else if httpResponse.statusCode == 401 {
                handle401(data)
                return (0, pending, false)
            } else if httpResponse.statusCode == 404 {
                // The box does not know this applet id. That is terminal for
                // the id, not for the upload: nothing is dropped, the records
                // stay pending, and the next cycle resolves a fresh id rather
                // than posting to the same dead one.
                print(
                    "⚠️ Webhook 404 for applet id \(appletId) — it no longer exists on the box. "
                        + "Refetching on the next cycle; \(pending) records held.")
                appletIdIsStale = true
                cachedAppletId = nil
                consecutive401Errors = 0
                return (0, pending, false)
            } else if httpResponse.statusCode >= 500 {
                print("Upload failed with status: \(httpResponse.statusCode)")
                if let body = String(data: data, encoding: .utf8) {
                    print("Response: \(body)")
                }
                consecutive401Errors = 0
                let others = eventsWithIds.count + visitsWithIds.count + sentSnapshotIds.count
                switch batchSizer.serverFailed(
                    postedMessages: messagesWithIds.count, postedOtherRecords: others > 0)
                {
                case .narrowing:
                    print("  Next post carries up to \(batchSizer.size) messages, to find one the server refuses")
                    return (0, pending, true)
                case .suspectRecord:
                    guard let only = messagesWithIds.first else { return (0, pending, false) }
                    // The server refused this one message. Before blaming it,
                    // check the server takes a post with no records: if that
                    // fails too, the server is the problem and nothing is set aside.
                    guard await serverTakesAnEmptyPost(url) else {
                        print("  The server refuses an empty post too; holding everything until the next tick")
                        return (0, pending, false)
                    }
                    try queue.setMessageAside(only.id)
                    batchSizer.setAside()
                    print("⚠️ Set aside message \(only.message.messageId): the server refuses it on its own. "
                        + "It is tried again when the collector restarts.")
                    return (0, pending, true)
                case .notMessages:
                    return (0, pending, false)
                }
            } else {
                print("Upload failed with status: \(httpResponse.statusCode)")
                if let body = String(data: data, encoding: .utf8) {
                    print("Response: \(body)")
                }
                consecutive401Errors = 0
                return (0, pending, false)
            }
        } catch {
            // Mostly the transport: no answer inside the iroh client's 30 s.
            batchSizer.transportFailed()
            print("Upload error (next post carries up to \(batchSizer.size) messages): \(error)")
            return (0, 0, false)
        }
    }

    /// Whether the server answers 200 to a post that carries no records.
    /// Tells "the server refuses this message" apart from "the server refuses
    /// everything right now".
    private func serverTakesAnEmptyPost(_ url: URL) async -> Bool {
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue(Version.clientHeader, forHTTPHeaderField: "X-Virtues-Client")
        request.setValue(Version.userAgent, forHTTPHeaderField: "User-Agent")
        let payload: [String: Any] = [
            "device_id": config.deviceId,
            "app_events": [] as [Any],
            "browser_history": [] as [Any],
            "imessages": [] as [Any],
        ]
        guard let body = try? JSONSerialization.data(withJSONObject: payload) else { return false }
        request.httpBody = body
        do {
            let (_, http) = try await BoxTransport.shared.send(request)
            return http.statusCode == 200
        } catch {
            return false
        }
    }

    // MARK: - Attachments

    /// Bytes sent per cycle, across posts. At the 5-minute cadence this is
    /// ~14 GB a day at most — a large backfill drains in days without any one
    /// cycle holding the connection for long.
    private let attachmentBytesPerCycle = 48 * 1024 * 1024
    /// Bytes per post, before base64. One attachment over this still goes,
    /// alone (the cap on a single attachment is 10 MB).
    private let attachmentBytesPerPost = 12 * 1024 * 1024
    private let attachmentsPerPost = 8

    /// Send pending deletions, then pending attachment bytes, to `mac_ingest`.
    ///
    /// Each post is its own applet run, so a failure holds only that post:
    /// anything not acknowledged with a 200 stays queued and goes next cycle.
    /// A file that is not on disk yet (Messages in iCloud downloads lazily) is
    /// marked unavailable and looked at again later — never an error, and it
    /// never touches message sync.
    private func uploadAttachments() async {
        guard let appletId = await macActivityAppletId(),
            let url = URL(string: "\(config.apiEndpoint)/webhook/\(appletId)")
        else { return }

        // Deletions first: the owner removed these, so the box should too
        // before it is handed anything new.
        do {
            let deleted = try queue.pendingDeletionMessageGuids()
            if !deleted.isEmpty {
                let payload: [String: Any] = [
                    "device_id": config.deviceId,
                    "imessage_deletions": deleted.map { ["message_guid": $0] },
                ]
                guard await postAttachmentPayload(payload, to: url) else { return }
                try queue.markDeletionsSent(deleted)
                print("✓ Told the box about \(deleted.count) messages deleted in Messages")
            }
        } catch {
            print("⚠️ Attachment deletions: \(error)")
            return
        }

        var budget = attachmentBytesPerCycle
        let candidates: [QueuedAttachment]
        do {
            candidates = try queue.getSendableAttachments(limit: 200)
        } catch {
            print("⚠️ Attachment queue unreadable: \(error)")
            return
        }
        if candidates.isEmpty { return }

        var batch: [(guid: String, record: [String: Any], bytes: Int)] = []
        var batchBytes = 0
        var sent = 0
        var notYet = 0

        func flush() async -> Bool {
            guard !batch.isEmpty else { return true }
            let payload: [String: Any] = [
                "device_id": config.deviceId,
                "imessage_attachments": batch.map { $0.record },
            ]
            guard await postAttachmentPayload(payload, to: url) else { return false }
            do {
                try queue.markAttachmentsUploaded(batch.map { $0.guid })
            } catch {
                // The box has them; a re-send is deduplicated there by key.
                print("⚠️ Could not mark attachments sent: \(error)")
            }
            sent += batch.count
            budget -= batchBytes
            batch.removeAll()
            batchBytes = 0
            return true
        }

        candidateLoop: for att in candidates {
            if budget <= 0 { break }
            switch AttachmentReader.read(att) {
            case .notYetDownloaded:
                notYet += 1
                try? queue.markAttachmentUnavailable(att.attachmentGuid, attempts: att.attempts + 1)
            case .skip(let why):
                try? queue.markAttachmentSkipped(att.attachmentGuid, reason: why)
            case .ready(let data, let mime):
                if !batch.isEmpty
                    && (batchBytes + data.count > attachmentBytesPerPost || batch.count >= attachmentsPerPost)
                {
                    guard await flush() else { return }
                    if budget <= 0 { break candidateLoop }
                }
                var record: [String: Any] = [
                    "message_guid": att.messageGuid,
                    "attachment_guid": att.attachmentGuid,
                    "index": att.index,
                    "mime_type": mime,
                    "data": data.base64EncodedString(),
                ]
                if let m = att.mimeType { record["original_mime_type"] = m }
                if let f = att.filename { record["filename"] = f }
                batch.append((att.attachmentGuid, record, data.count))
                batchBytes += data.count
            }
        }
        _ = await flush()
        if sent > 0 || notYet > 0 {
            print("📎 Attachments: \(sent) sent, \(notYet) not downloaded yet (will retry)")
        }
    }

    /// POST one attachment/deletion payload. True only on a 200.
    private func postAttachmentPayload(_ payload: [String: Any], to url: URL) async -> Bool {
        do {
            var request = URLRequest(url: url)
            request.httpMethod = "POST"
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            request.setValue(Version.clientHeader, forHTTPHeaderField: "X-Virtues-Client")
            request.setValue(Version.userAgent, forHTTPHeaderField: "User-Agent")
            request.httpBody = try JSONSerialization.data(withJSONObject: payload)
            let (data, http) = try await BoxTransport.shared.send(request)
            switch http.statusCode {
            case 200:
                return true
            case 401:
                handle401(data)
            case 404:
                appletIdIsStale = true
                cachedAppletId = nil
            default:
                print("Attachment upload failed with status: \(http.statusCode)")
            }
            return false
        } catch {
            print("Attachment upload error: \(error)")
            return false
        }
    }

    /// Shared 401 handling — count, and pause uploads with exponential backoff
    /// after `max401Errors` consecutive failures (device likely unpaired).
    private func handle401(_ data: Data) {
        print("❌ Upload failed: Authentication error (401)")
        if let body = String(data: data, encoding: .utf8) {
            print("   Response: \(body)")
        }
        consecutive401Errors += 1
        print("   Consecutive 401 errors: \(consecutive401Errors)/\(max401Errors)")

        if consecutive401Errors >= max401Errors {
            let pauseMinutes = Int(authPauseDuration / 60)
            print("❌ CRITICAL: Auth failed \(consecutive401Errors) times - pausing uploads for \(pauseMinutes) minutes")
            print("   Your device may have been unpaired or the source deleted")
            print("   Re-pair this device to resume immediately")

            authPauseUntil = Date().addingTimeInterval(authPauseDuration)
            isAuthPaused = true
            authPauseDuration = min(authPauseDuration * 2, 24 * 3600) // Max 24 hours
            onAuthFailure?()
        }
    }

    /// The `mac_ingest` applet id: a refetched one if we have it, else the
    /// paired config, else a one-shot refetch.
    ///
    /// The refetch used to be unreachable whenever the config held any value —
    /// and the config is a `let` loaded at pair time, so a collector whose id
    /// had gone away box-side would post to it forever, take a 404, back off,
    /// and retry the same dead id until someone re-paired. Nothing surfaced but
    /// a `print`. So the order is deliberate: a value we fetched from the box
    /// beats a value we read off disk, and `appletIdIsStale` forces a refetch
    /// even when the config still has something to offer.
    private func macActivityAppletId() async -> String? {
        if !appletIdIsStale, let id = cachedAppletId {
            return id
        }
        if !appletIdIsStale, let id = config.skillIds["mac_ingest"] {
            return id
        }
        if let id = await refetchMacActivityAppletId() {
            cachedAppletId = id
            appletIdIsStale = false
            persistAppletId(id)
            return id
        }
        // The refetch failed (box unreachable, or it genuinely has no
        // mac_ingest applet). Keep the stale flag set so the next cycle tries
        // again rather than falling back to the id we already know is dead.
        return nil
    }

    /// Write a recovered applet id back to `config.json`.
    ///
    /// Without this the recovery is in-memory only, so the id on disk stays
    /// dead forever: every restart posts to it, takes a 404, holds the batch,
    /// and refetches — a wasted cycle and a scary log line on every launch, in
    /// perpetuity. Observed twice on this machine before it was fixed.
    ///
    /// Best-effort: a failed write costs one more recovery cycle next launch,
    /// which is strictly better than taking collection down over it.
    private func persistAppletId(_ id: String) {
        var ids = config.skillIds
        guard ids["mac_ingest"] != id else { return }
        ids["mac_ingest"] = id
        do {
            try Config(
                deviceId: config.deviceId,
                apiEndpoint: config.apiEndpoint,
                skillIds: ids,
                boxNodeId: config.boxNodeId,
                relayUrl: config.relayUrl,
                createdAt: config.createdAt,
                deviceSeed: config.deviceSeed
            ).save()
            print("✓ recovered applet id written to config: \(id)")
        } catch {
            print("⚠️ could not persist recovered applet id: \(error.localizedDescription)")
        }
    }

    private func refetchMacActivityAppletId() async -> String? {
        // `skill-ids`, then `applet-ids`, which is all a server from before the
        // rename to skills answers.
        for path in ["/api/devices/skill-ids", "/api/devices/applet-ids"] {
            guard let url = URL(string: "\(config.apiEndpoint)\(path)") else {
                return nil
            }
            // Over iroh (BoxTransport) — authenticated by this device's proven key.
            var request = URLRequest(url: url)
            request.httpMethod = "GET"
            do {
                let (data, http) = try await BoxTransport.shared.send(request)
                if http.statusCode == 404 {
                    continue
                }
                guard http.statusCode == 200,
                      let json = try JSONSerialization.jsonObject(with: data) as? [String: Any],
                      let ids = (json["skill_ids"] as? [String: String]) ?? (json["applet_ids"] as? [String: String]) else {
                    return nil
                }
                return ids["mac_ingest"]
            } catch {
                return nil
            }
        }
        return nil
    }

    /// Rename the iMessage record keys to the `mac_ingest` applet's contract
    /// (`message_id`→`guid`, `handle_id`→`from_handle`). The action drops any
    /// message with an empty `guid`, so the rename is required.
    private func mapMessageForWebhook(_ dict: [String: Any]) -> [String: Any] {
        var out = dict
        if let mid = out["message_id"] {
            out["guid"] = mid
        }
        if let handle = out["handle_id"] {
            out["from_handle"] = handle
        }
        return out
    }

    /// The daemon's last self-reported capabilities, for the box.
    ///
    /// Read from the record rather than probed here so that what the box is
    /// told is the same thing `virtues-collector status` shows — one source of
    /// truth, no chance of the two disagreeing. Omitted entirely when no record
    /// exists, so the box can tell "denied" apart from "this collector is too
    /// old to say".
    private func collectorHealthPayload() -> [String: Any] {
        guard let health = CollectorHealth.load() else { return [:] }
        var payload: [String: Any] = [
            "full_disk_access": health.fullDiskAccess,
            "accessibility": health.accessibility,
            "denied": health.deniedCapabilities,
            "checked_at": ISO8601DateFormatter().string(from: health.updatedAt),
            "stale": health.isStale,
        ]
        // Sent only when the daemon has something to say about it. A Mac with
        // no Safari data reports nothing, and the box must read that as "not
        // asked", not as a denial.
        if let safari = health.safariLibrary {
            payload["safari_library"] = safari
        }
        // Same rule for the call-audio grants: not asked yet is not a denial.
        if let systemAudio = health.systemAudio {
            payload["system_audio"] = systemAudio
        }
        if let microphone = health.microphone {
            payload["microphone"] = microphone
        }
        return payload
    }
}
