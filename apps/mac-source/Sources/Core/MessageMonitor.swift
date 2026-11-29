import CollectorPolicy
import Foundation
import SQLite3

class MessageMonitor {
    private let queue: Queue
    /// The forward cursor: the highest chat.db `message.ROWID` that is safely
    /// in the local queue. See `MessageCursors` for why it is a ROWID, not a
    /// date.
    private var lastRowId: Int64?
    /// The history cursor: rows below this ROWID are not read yet. `nil` when
    /// no history is left, which is also the state of an install that started
    /// before the history walk existed and read forward from the first row.
    private var historyBelow: Int64?
    /// The newest message date an install that synced by date reached. Read
    /// once, to move that install onto the ROWID cursor (`startingCursors`).
    private var lastSyncDate: Date?
    private static let rowCursorKey = "virtues.messages.lastRowId"
    private static let historyCursorKey = "virtues.messages.historyBelowRowId"
    private let dbPath = NSString(string: "~/Library/Messages/chat.db").expandingTildeInPath
    private var timer: DispatchSourceTimer?
    /// Every sync runs here, one at a time: the timer, the startup sync, a
    /// signalled re-check (`recheckPermissions`) and the passes of a catch-up
    /// would otherwise overlap on a concurrent queue and race on the cursors.
    private let syncQueue = DispatchQueue(label: "com.virtues.collector.messages", qos: .background)
    private let syncInterval: TimeInterval = 300 // 5 minutes

    /// Called after a catch-up pass queued messages, so the uploader can send
    /// them now instead of on its next 5-minute tick. Set before `start()`.
    var onBacklogQueued: (() -> Void)?
    /// Whether the next catch-up pass is already queued on `syncQueue`. A tick
    /// or a re-check that lands during a catch-up then adds no second run of
    /// passes beside it. Only touched on `syncQueue`.
    private var catchUpQueued = false

    // The whole of chat.db is read, not a recent window. It holds years, often
    // the richest record a person has of their own relationships, and the
    // messages are already on this disk. The box dedups on GUID, so a re-read
    // costs nothing.
    //
    // A first run reads the last `MessageReadPolicy.recentDays` first, then
    // older history, newest first, in reads of `MessageReadPolicy.batchSize`
    // rows. Each pass is queued straight after the one before until nothing is
    // left. Each pass reads new messages before history, so during a catch-up
    // a live message waits behind at most one history read. Once caught up,
    // the 5-minute tick picks up new messages.

    /// How far before the old date watermark an install moving off the date
    /// cursor re-reads, once. It recovers the late arrivals the date cursor
    /// skipped (see `syncMessages`); the box dedups on GUID.
    private let dateCursorRescanDays = 30
    
    // Full Disk Access detection. Probed on every tick while missing, so a
    // grant is picked up by the next tick at the latest.
    private var hasFullDiskAccess = false
    private var permissionCheckAttempts = 0

    // Attachments (see `runAttachmentJobs`).
    private var lastDeletionCheck = Date.distantPast
    private let deletionCheckInterval: TimeInterval = 3600
    /// Messages per tick the one-time attachment backfill walks.
    private let attachmentBackfillWindow: Int64 = 5000
    
    init(queue: Queue) {
        self.queue = queue
        loadLastSyncDate()
        loadCursors()
        // Check initial permission state, and publish it: this process is the
        // daemon, so its probe is the only one that describes the daemon. See
        // CollectorHealth.
        hasFullDiskAccess = canAccessMessagesDB()
        CollectorHealth.recordFromDaemon()
    }
    
    func start() {
        print("Starting message monitor...")
        print("  Database path: \(dbPath)")
        print("  Has Full Disk Access: \(hasFullDiskAccess)")
        if let rowId = lastRowId {
            print("  Sync cursor: message row \(rowId)")
            if let below = historyBelow {
                print("  History left to read: rows below \(below)")
            }
        } else if let lastSync = lastSyncDate {
            print("  Last sync date: \(ISO8601DateFormatter().string(from: lastSync)) (moving to the row cursor)")
        } else {
            print("  Sync cursor: none (first sync: the last \(MessageReadPolicy.recentDays) days, then all older messages)")
        }

        // Perform initial sync asynchronously to avoid blocking caller
        syncQueue.async { [weak self] in
            self?.syncMessages()
        }

        // Set up periodic sync using DispatchSourceTimer (more reliable than Timer for background execution)
        let syncTimer = DispatchSource.makeTimerSource(queue: syncQueue)
        syncTimer.schedule(deadline: .now() + syncInterval, repeating: syncInterval)
        syncTimer.setEventHandler { [weak self] in
            self?.syncMessages()
        }
        syncTimer.resume()
        self.timer = syncTimer

        print("Message monitor started (syncing every \(Int(syncInterval)) seconds)")
    }
    
    /// The cursors need no saving here: every pass saves them as it moves them.
    func stop() {
        timer?.cancel()
        timer = nil
        print("Message monitor stopped")
    }
    
    /// Re-probe permissions now instead of waiting for the next tick: rewrites
    /// the health record and, if Full Disk Access has just been granted, starts
    /// syncing. The daemon calls this on SIGUSR1 (see StartCommand), which is
    /// how the desktop app reflects a grant while the person is still looking.
    func recheckPermissions() {
        syncQueue.async { [weak self] in
            self?.syncMessages()
        }
    }

    /// One pass over chat.db (see `MessageReadPolicy.pass`). When rows are
    /// left to read, the next pass is queued straight away with `continuing`
    /// set, so a catch-up runs back to back instead of one batch per tick.
    private func syncMessages(continuing: Bool = false) {
        if continuing { catchUpQueued = false }

        // Republish permissions FIRST, on every tick, before any early return.
        //
        // This used to live inside the `!hasFullDiskAccess` branch below, which
        // made the record fresh only while something was broken: the moment a
        // user granted the permission, the branch became unreachable and the
        // record froze at its last value forever. A permission REVOKED after
        // startup was then never noticed — the box kept being told "granted"
        // indefinitely — and `isStale` flipped true 15 minutes into normal,
        // healthy operation, which is what taught readers to ignore it.
        //
        // Before the pause check too: pausing collection is a statement about
        // data, not about permissions, and a paused Mac still owes the box an
        // honest answer about what it can read.
        CollectorHealth.recordFromDaemon()

        // Check pause state - skip syncing when paused
        let pausePath = Config.configDir.appendingPathComponent("paused").path
        if FileManager.default.fileExists(atPath: pausePath) {
            return
        }

        // Check for Full Disk Access if we don't have it yet. Every tick, with
        // no interval gate of its own: the tick IS the interval, and a second
        // `>= 300s` clock started a moment after the tick fired skipped every
        // other one, so a grant took up to ten minutes to register.
        if !hasFullDiskAccess {
            permissionCheckAttempts += 1

            if canAccessMessagesDB() {
                print("✅ Full Disk Access detected! Starting iMessage sync...")
                hasFullDiskAccess = true
                permissionCheckAttempts = 0
                // Fall through to perform sync
            } else {
                if permissionCheckAttempts == 1 {
                    print("⚠️ Cannot read Messages database - Full Disk Access required")
                    print("   To enable: System Settings → Privacy & Security → Full Disk Access → turn on virtues-collector (or click + and add ~/.virtues/bin/virtues-collector)")
                    print("   Virtues will automatically detect when permission is granted (checking every 5 minutes, or now on SIGUSR1)")
                } else if permissionCheckAttempts % 12 == 0 { // Log every hour
                    print("⏳ Still waiting for Full Disk Access (checked \(permissionCheckAttempts) times)")
                }
                return
            }
        }
        
        print("Syncing messages...")
        
        guard FileManager.default.fileExists(atPath: dbPath) else {
            print("⚠️ Messages database not found at: \(dbPath)")
            return
        }
        
        var db: OpaquePointer?
        defer {
            if db != nil {
                sqlite3_close(db)
            }
        }
        
        // Open database in read-only mode
        if sqlite3_open_v2(dbPath, &db, SQLITE_OPEN_READONLY, nil) != SQLITE_OK {
            let error = String(cString: sqlite3_errmsg(db))
            // If we lose access, reset the flag
            if error.contains("authorization denied") || error.contains("Operation not permitted") {
                hasFullDiskAccess = false
                print("⚠️ Lost Full Disk Access - will check again in 5 minutes")
            } else {
                print("⚠️ Unable to open messages database: \(error)")
            }
            return
        }
        
        print("✓ Opened Messages database successfully")

        // Attachment housekeeping runs on every tick that can read chat.db,
        // whatever happens to message sync below (several paths return early).
        // Declared after the close above, so it runs before it.
        defer { runAttachmentJobs(db: db) }
        defer { recheckRecentOwnMessages(db: db) }
        
        // The cursors are chat.db ROWIDs, not message dates.
        //
        // The cursor used to be the newest `message.date` seen, read forward
        // with `date > ?`. A message keeps the date it was SENT, not the date
        // it reached this Mac: a text from the phone that iCloud delivered
        // after a newer message had already been read sat behind the watermark
        // and was never read at all, while the collector reported itself
        // healthy. ROWID is assigned on insert and only grows, so whatever
        // lands after the last pass is read on the next one, whatever its date.
        guard let start = startingCursors(db: db) else { return }

        var queued = 0
        let (cursors, more) = MessageReadPolicy.pass(from: start) { window, limit in
            guard let read = readWindow(window, limit: limit, db: db) else { return nil }
            queued += read.queued
            return read.rowIds
        }
        saveCursors(cursors)

        if queued > 0 && (more || continuing) {
            onBacklogQueued?()
        }
        if more {
            if !catchUpQueued {
                catchUpQueued = true
                syncQueue.async { [weak self] in
                    self?.syncMessages(continuing: true)
                }
            }
        } else if continuing {
            print("✓ Messages caught up at row \(cursors.forwardAfter)")
        }
    }

    /// Read one window of chat.db into the local queue: the ROWIDs read and
    /// how many messages were queued, or `nil` when the window could not be
    /// read in full or stored, so its cursor holds and the rows are read again.
    private func readWindow(
        _ window: MessageWindow, limit: Int, db: OpaquePointer?
    ) -> (rowIds: [Int64], queued: Int)? {
        let query = Self.messageSelect + "\n" + window.sql
        var statement: OpaquePointer?
        defer { sqlite3_finalize(statement) }
        guard sqlite3_prepare_v2(db, query, -1, &statement, nil) == SQLITE_OK, let statement else {
            print("Failed to prepare query: \(String(cString: sqlite3_errmsg(db)))")
            return nil
        }
        sqlite3_bind_int64(statement, 1, window.bound)
        sqlite3_bind_int(statement, 2, Int32(limit))

        var messages: [Message] = []
        // Parallel to `messages`; chat.db-local, never uploaded. Every row
        // read, valid date or not: a malformed row is dropped below and must
        // not hold the cursor.
        var rowIds: [Int64] = []
        var rc = sqlite3_step(statement)
        while rc == SQLITE_ROW {
            messages.append(parseMessageRow(statement: statement))
            rowIds.append(sqlite3_column_int64(statement, 19))
            rc = sqlite3_step(statement)
        }
        // A read that stopped early looks like a short one, and a short
        // history read means the walk reached the first row. Treat it as a
        // failure, or the history below it would never be read.
        guard rc == SQLITE_DONE else {
            print("⚠️ Message read stopped early (\(window)): \(String(cString: sqlite3_errmsg(db)))")
            return nil
        }
        guard !messages.isEmpty else { return ([], 0) }

        // Enrich with attachment metadata. A message whose only content is a photo
        // arrives as a single U+FFFC — an invisible box — so without this, 7% of the
        // thread is literally blank.
        let attachmentsByRow = fetchAttachments(db: db, rowIds: rowIds)
        for i in messages.indices {
            messages[i].attachmentInfo = attachmentsByRow[rowIds[i]]
        }

        // Messages whose date is outside the plausible window are dropped
        // here. `addMessages` skips them too, and their attachments must not
        // be queued without them: a message that is not in the queue reads as
        // delivered, so the attachment would go to a box that has no message
        // to hang it on.
        let calendar = Calendar.current
        let storable = messages.filter { m in
            let year = calendar.component(.year, from: m.date)
            guard year >= 2000 && year <= 2100 else {
                print("⚠️ Skipping message with invalid date: \(m.date) (year: \(year))")
                return false
            }
            return true
        }

        // A cursor is a durability claim: it may only pass a message once that
        // message is committed to the local queue. `addMessages` is one
        // synchronous transaction, so a failure (disk full, a corrupt queue)
        // holds the cursor and the next pass reads the same rows again. The
        // box dedups on GUID, so the retry costs nothing.
        do {
            try queue.addMessages(storable)
        } catch {
            print("⚠️ Messages failed to queue (\(window)), holding the cursor so they are read again: \(error)")
            return nil
        }

        // Queue their attachments. They are sent only once the message
        // itself has reached the box (see Queue.getSendableAttachments).
        // A failure here is logged, not fatal: attachments enrich
        // messages and must never hold the message cursor.
        do {
            try queue.enqueueAttachments(storable.flatMap(Self.queuedAttachments(of:)))
        } catch {
            print("⚠️ Could not queue attachments (messages unaffected): \(error)")
        }

        let withAttachments = storable.filter { $0.attachmentInfo != nil }.count
        print("Queued \(storable.count) messages, \(withAttachments) with attachments (\(window), rows \(rowIds.min() ?? 0)–\(rowIds.max() ?? 0))")
        return (rowIds, storable.count)
    }
    
    static func queuedAttachments(of message: Message) -> [QueuedAttachment] {
        guard let infos = message.attachmentInfo else { return [] }
        return infos.enumerated().compactMap { i, info in
            QueuedAttachment(info: info, index: i, messageGuid: message.messageId,
                             messageDate: message.date)
        }
    }

    // MARK: - Attachment jobs

    private func runAttachmentJobs(db: OpaquePointer?) {
        guard let db else { return }
        backfillAttachments(db: db)
        let now = Date()
        if now.timeIntervalSince(lastDeletionCheck) >= deletionCheckInterval {
            lastDeletionCheck = now
            checkForDeletedMessages(db: db)
        }
    }

    private static let backfillCursorKey = "virtues.messages.attachmentBackfill.cursor"
    private static let backfillEndKey = "virtues.messages.attachmentBackfill.end"
    private static let backfillDoneKey = "virtues.messages.attachmentBackfill.done"

    /// Queue the attachments of messages this collector delivered BEFORE it
    /// learned to send attachments — a one-time walk of chat.db by message
    /// ROWID, `attachmentBackfillWindow` messages per tick, up to the highest
    /// ROWID that existed when the walk began. Newer messages are queued as
    /// they sync, so the walk never needs to chase the end.
    ///
    /// Only messages at or before the sync cursor: those are the ones
    /// already in (or through) the message queue. A later one in the same
    /// window is skipped here and queued when it syncs.
    ///
    /// An install whose first sync reads history newest first never needs
    /// this walk, and must not run it: history below the history cursor is
    /// not in the queue yet, so its attachments would be sent before their
    /// messages. `startingCursors` marks the walk done on a first sync.
    private func backfillAttachments(db: OpaquePointer) {
        let defaults = UserDefaults.standard
        guard !defaults.bool(forKey: Self.backfillDoneKey), let watermark = lastRowId else { return }

        var end = (defaults.object(forKey: Self.backfillEndKey) as? NSNumber)?.int64Value
        if end == nil {
            var stmt: OpaquePointer?
            defer { sqlite3_finalize(stmt) }
            guard sqlite3_prepare_v2(db, "SELECT COALESCE(MAX(ROWID), 0) FROM message", -1, &stmt, nil) == SQLITE_OK,
                sqlite3_step(stmt) == SQLITE_ROW
            else {
                print("⚠️ Attachment backfill: cannot read chat.db extent: \(String(cString: sqlite3_errmsg(db)))")
                return
            }
            end = sqlite3_column_int64(stmt, 0)
            defaults.set(NSNumber(value: end!), forKey: Self.backfillEndKey)
        }
        guard let end else { return }
        let cursor = (defaults.object(forKey: Self.backfillCursorKey) as? NSNumber)?.int64Value ?? 0
        if cursor >= end {
            defaults.set(true, forKey: Self.backfillDoneKey)
            print("✓ Attachment backfill complete")
            return
        }
        let upper = min(cursor + attachmentBackfillWindow, end)

        // Same column caution as fetchAttachments: a separate statement, so a
        // column an older macOS lacks fails this walk and nothing else.
        let sql = """
            SELECT m.guid, m.date, a.guid, a.mime_type, a.transfer_name, a.total_bytes,
                   a.uti, a.filename
            FROM message m
            JOIN message_attachment_join maj ON maj.message_id = m.ROWID
            JOIN attachment a ON a.ROWID = maj.attachment_id
            WHERE m.ROWID > ? AND m.ROWID <= ? AND m.ROWID <= ?
            ORDER BY m.ROWID, maj.ROWID
        """
        var stmt: OpaquePointer?
        defer { sqlite3_finalize(stmt) }
        guard sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK else {
            print("⚠️ Attachment backfill unavailable: \(String(cString: sqlite3_errmsg(db)))")
            return
        }
        sqlite3_bind_int64(stmt, 1, cursor)
        sqlite3_bind_int64(stmt, 2, upper)
        sqlite3_bind_int64(stmt, 3, watermark)

        func text(_ col: Int32) -> String? {
            guard sqlite3_column_type(stmt, col) != SQLITE_NULL, let c = sqlite3_column_text(stmt, col)
            else { return nil }
            return String(cString: c)
        }

        var items: [QueuedAttachment] = []
        var lastMessage: String?
        var index = 0
        while sqlite3_step(stmt) == SQLITE_ROW {
            guard let messageGuid = text(0) else { continue }
            if messageGuid == lastMessage { index += 1 } else { index = 0; lastMessage = messageGuid }
            var info: [String: Any] = [:]
            if let v = text(2) { info["guid"] = v }
            if let v = text(3) { info["mime_type"] = v }
            if let v = text(4) { info["filename"] = v }
            if sqlite3_column_type(stmt, 5) != SQLITE_NULL {
                info["size_bytes"] = NSNumber(value: sqlite3_column_int64(stmt, 5))
            }
            if let v = text(6) { info["uti"] = v }
            if let v = text(7) { info["path"] = v }
            let date = Message.dateFromCoreDataTimestamp(Double(sqlite3_column_int64(stmt, 1)))
            if let item = QueuedAttachment(info: info, index: index, messageGuid: messageGuid,
                                           messageDate: date) {
                items.append(item)
            }
        }

        do {
            try queue.enqueueAttachments(items)
            defaults.set(NSNumber(value: upper), forKey: Self.backfillCursorKey)
            if !items.isEmpty {
                print("  Attachment backfill: queued \(items.count) (messages \(cursor + 1)–\(upper) of \(end))")
            }
        } catch {
            // Cursor held: the same window is read again next tick.
            print("⚠️ Attachment backfill could not queue: \(error)")
        }
    }

    /// Find messages whose attachments the box holds but chat.db no longer
    /// has — the owner deleted them — so the box can drop the pictures.
    ///
    /// Walks only messages with SENT attachments, so the cost is bounded by
    /// what the box holds, not by the library. Nothing is marked when the
    /// read fails or the answer is implausible (see
    /// `AttachmentPolicy.deletionReportIsTrustworthy`): a deletion cannot be
    /// taken back.
    private func checkForDeletedMessages(db: OpaquePointer) {
        let guids: [String]
        do {
            guids = try queue.uploadedAttachmentMessageGuids()
        } catch {
            print("⚠️ Deletion check: cannot read the attachment queue: \(error)")
            return
        }
        guard !guids.isEmpty else { return }

        var present = Set<String>()
        for start in stride(from: 0, to: guids.count, by: 500) {
            let chunk = Array(guids[start..<min(start + 500, guids.count)])
            let placeholders = chunk.map { _ in "?" }.joined(separator: ",")
            var stmt: OpaquePointer?
            defer { sqlite3_finalize(stmt) }
            guard sqlite3_prepare_v2(db, "SELECT guid FROM message WHERE guid IN (\(placeholders))", -1, &stmt, nil) == SQLITE_OK else {
                print("⚠️ Deletion check skipped: \(String(cString: sqlite3_errmsg(db)))")
                return
            }
            for (i, g) in chunk.enumerated() {
                sqlite3_bind_text(stmt, Int32(i + 1), (g as NSString).utf8String, -1, unsafeBitCast(-1, to: sqlite3_destructor_type.self))
            }
            var rc = sqlite3_step(stmt)
            while rc == SQLITE_ROW {
                if let c = sqlite3_column_text(stmt, 0) { present.insert(String(cString: c)) }
                rc = sqlite3_step(stmt)
            }
            guard rc == SQLITE_DONE else {
                print("⚠️ Deletion check aborted mid-read: \(String(cString: sqlite3_errmsg(db)))")
                return
            }
        }

        let missing = guids.filter { !present.contains($0) }
        guard !missing.isEmpty else { return }
        guard AttachmentPolicy.deletionReportIsTrustworthy(checked: guids.count, missing: missing.count) else {
            print("⚠️ Deletion check: \(missing.count) of \(guids.count) messages look deleted at once — not believed, nothing removed")
            return
        }
        do {
            try queue.markMessagesDeletedAtSource(missing)
            print("  \(missing.count) messages with sent attachments were deleted in Messages; the box will drop them")
        } catch {
            print("⚠️ Deletion check could not record: \(error)")
        }
    }

    /// Attachment metadata for a batch of messages, keyed by message ROWID.
    ///
    /// # Why this is a separate query and not a join
    ///
    /// The `attachment` table's columns have drifted across macOS releases, and one
    /// unknown column name fails `sqlite3_prepare_v2` for the ENTIRE statement. Folded
    /// into the message SELECT, a column that doesn't exist on someone's older Mac
    /// would stop *message sync itself* — taking down the most valuable stream we have
    /// in order to add a nicety. Enrichment must never be able to kill the thing it
    /// enriches, so this fails on its own: log, return empty, messages still sync.
    ///
    /// # Metadata only — no bytes
    ///
    /// We take the filename, type, size, and the on-disk path. The path is the
    /// load-bearing field: chat.db keeps the file forever under
    /// `~/Library/Messages/Attachments/`, so recording where it lives makes a future
    /// image backfill a *backfill*, rather than archaeology against a thread we can no
    /// longer interpret.
    private func fetchAttachments(db: OpaquePointer?, rowIds: [Int64]) -> [Int64: [[String: Any]]] {
        guard let db, !rowIds.isEmpty else { return [:] }

        var out: [Int64: [[String: Any]]] = [:]

        // Chunked: SQLITE_MAX_VARIABLE_NUMBER is 999 on older SQLite, and one read is
        // `MessageReadPolicy.batchSize` rows, far over the line on exactly the older
        // Macs this fallback exists for.
        for chunk in stride(from: 0, to: rowIds.count, by: 500).map({
            Array(rowIds[$0..<min($0 + 500, rowIds.count)])
        }) {
            let placeholders = chunk.map { _ in "?" }.joined(separator: ",")
            // NOTE the naming, which is genuinely backwards in chat.db:
            //   attachment.filename      → the full PATH on disk
            //   attachment.transfer_name → the display filename ("IMG_4821.HEIC")
            let sql = """
                SELECT maj.message_id, a.guid, a.mime_type, a.transfer_name,
                       a.total_bytes, a.uti, a.is_sticker, a.filename
                FROM message_attachment_join maj
                JOIN attachment a ON a.ROWID = maj.attachment_id
                WHERE maj.message_id IN (\(placeholders))
                ORDER BY maj.ROWID
            """

            var stmt: OpaquePointer?
            guard sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK else {
                print("⚠️ Attachment metadata unavailable (messages still syncing): \(String(cString: sqlite3_errmsg(db)))")
                sqlite3_finalize(stmt)
                return [:]
            }
            defer { sqlite3_finalize(stmt) }

            for (i, rowId) in chunk.enumerated() {
                sqlite3_bind_int64(stmt, Int32(i + 1), rowId)
            }

            while sqlite3_step(stmt) == SQLITE_ROW {
                guard let s = stmt else { continue }
                let messageRowId = sqlite3_column_int64(s, 0)

                var info: [String: Any] = [:]
                func text(_ col: Int32) -> String? {
                    sqlite3_column_type(s, col) != SQLITE_NULL
                        ? String(cString: sqlite3_column_text(s, col))
                        : nil
                }
                if let v = text(1) { info["guid"] = v }
                if let v = text(2) { info["mime_type"] = v }
                if let v = text(3) { info["filename"] = v }
                if sqlite3_column_type(s, 4) != SQLITE_NULL {
                    info["size_bytes"] = sqlite3_column_int64(s, 4)
                }
                if let v = text(5) { info["uti"] = v }
                info["is_sticker"] = sqlite3_column_int(s, 6) != 0
                if let v = text(7) { info["path"] = v }   // the pointer for a v2 backfill

                out[messageRowId, default: []].append(info)
            }
        }

        return out
    }

    /// Every column `parseMessageRow` reads, in its order, and the joins they
    /// need. Callers add their own WHERE.
    private static let messageSelect = """
            SELECT
                m.guid as message_id,
                c.guid as chat_id,
                -- `m.handle_id` is a ROWID into `handle`, not an address. Selecting it
                -- raw shipped every message with from_identifier="173" instead of a
                -- phone number or email, so resolve it here.
                h.id as handle,
                m.text,
                m.attributedBody,
                m.service,
                m.is_from_me,
                m.date,
                m.date_read,
                m.date_delivered,
                m.is_read,
                m.is_delivered,
                m.is_sent,
                m.cache_has_attachments,
                c.display_name as group_title,
                m.associated_message_guid,
                m.associated_message_type,
                m.expressive_send_style_id,
                (SELECT COUNT(*) FROM message_attachment_join WHERE message_id = m.ROWID) as attachment_count,
                -- Needed to join attachments on afterwards. Local to chat.db; never uploaded.
                m.ROWID as row_id,
                m.error
            FROM message m
            LEFT JOIN chat_message_join cmj ON m.ROWID = cmj.message_id
            LEFT JOIN chat c ON cmj.chat_id = c.ROWID
            LEFT JOIN handle h ON m.handle_id = h.ROWID
        """

    /// How far back the owner's own messages are read again for their
    /// delivery state.
    private static let deliveryRecheckWindow: TimeInterval = 15 * 60

    /// Read the owner's recent messages again, for what changed after they
    /// were first read.
    ///
    /// A message is written to chat.db when it is sent and marked delivered,
    /// or failed, a moment later: an UPDATE to a row the ROWID cursor has
    /// already passed. The assistant sends through Messages and shows whether
    /// a message was delivered, so the last few minutes of the owner's own
    /// messages are read again each tick. The queue re-sends a row only when
    /// its delivery state changed.
    private func recheckRecentOwnMessages(db: OpaquePointer?) {
        guard let db, let watermark = lastRowId else { return }
        let sql = Self.messageSelect + "\n" + """
            WHERE m.is_from_me = 1 AND m.ROWID <= ? AND m.date >= ?
            ORDER BY m.ROWID ASC
            LIMIT 200
            """
        var stmt: OpaquePointer?
        defer { sqlite3_finalize(stmt) }
        guard sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK, let stmt else {
            print("⚠️ Could not prepare the delivery recheck: \(String(cString: sqlite3_errmsg(db)))")
            return
        }
        sqlite3_bind_int64(stmt, 1, watermark)
        let since = Date().addingTimeInterval(-Self.deliveryRecheckWindow)
        sqlite3_bind_int64(stmt, 2, Int64(dateToCoreDateTimestamp(since)))

        var messages: [Message] = []
        var rowIds: [Int64] = []
        while sqlite3_step(stmt) == SQLITE_ROW {
            messages.append(parseMessageRow(statement: stmt))
            rowIds.append(sqlite3_column_int64(stmt, 19))
        }
        guard !messages.isEmpty else { return }
        // The queue replaces attachment metadata on conflict, so read it again
        // too, or a re-read photo message would lose its attachments.
        let attachmentsByRow = fetchAttachments(db: db, rowIds: rowIds)
        for i in messages.indices {
            messages[i].attachmentInfo = attachmentsByRow[rowIds[i]]
        }
        do {
            try queue.addMessages(messages)
        } catch {
            print("⚠️ Delivery recheck could not queue: \(error)")
        }
    }

    private func parseMessageRow(statement: OpaquePointer) -> Message {
        // Extract all fields from the query result
        let messageId = sqlite3_column_type(statement, 0) != SQLITE_NULL
            ? String(cString: sqlite3_column_text(statement, 0))
            : ""
        let chatId = sqlite3_column_type(statement, 1) != SQLITE_NULL
            ? String(cString: sqlite3_column_text(statement, 1))
            : ""

        let handleId: String? = sqlite3_column_type(statement, 2) != SQLITE_NULL
            ? String(cString: sqlite3_column_text(statement, 2))
            : nil

        var text: String? = sqlite3_column_type(statement, 3) != SQLITE_NULL
            ? String(cString: sqlite3_column_text(statement, 3))
            : nil

        // Extract attributedBody blob for sent messages (column 4)
        if text == nil, sqlite3_column_type(statement, 4) == SQLITE_BLOB {
            if let blobPointer = sqlite3_column_blob(statement, 4) {
                let blobSize = sqlite3_column_bytes(statement, 4)
                let data = Data(bytes: blobPointer, count: Int(blobSize))
                text = extractTextFromAttributedBody(data)
            }
        }

        let service = sqlite3_column_type(statement, 5) != SQLITE_NULL
            ? String(cString: sqlite3_column_text(statement, 5))
            : "iMessage"

        let isFromMe = sqlite3_column_int(statement, 6) != 0

        // Convert Core Data timestamps to Date
        let dateTimestamp = Double(sqlite3_column_int64(statement, 7))
        let date = Message.dateFromCoreDataTimestamp(dateTimestamp)

        let dateRead: Date? = sqlite3_column_type(statement, 8) != SQLITE_NULL
            ? Message.dateFromCoreDataTimestamp(Double(sqlite3_column_int64(statement, 8)))
            : nil

        let dateDelivered: Date? = sqlite3_column_type(statement, 9) != SQLITE_NULL
            ? Message.dateFromCoreDataTimestamp(Double(sqlite3_column_int64(statement, 9)))
            : nil

        let isRead = sqlite3_column_int(statement, 10) != 0
        let isDelivered = sqlite3_column_int(statement, 11) != 0
        let isSent = sqlite3_column_int(statement, 12) != 0
        let cacheHasAttachments = sqlite3_column_int(statement, 13) != 0

        let groupTitle: String? = sqlite3_column_type(statement, 14) != SQLITE_NULL
            ? String(cString: sqlite3_column_text(statement, 14))
            : nil

        let associatedMessageGuid: String? = sqlite3_column_type(statement, 15) != SQLITE_NULL
            ? String(cString: sqlite3_column_text(statement, 15))
            : nil

        let associatedMessageType: Int? = sqlite3_column_type(statement, 16) != SQLITE_NULL
            ? Int(sqlite3_column_int(statement, 16))
            : nil

        let expressiveSendStyleId: String? = sqlite3_column_type(statement, 17) != SQLITE_NULL
            ? String(cString: sqlite3_column_text(statement, 17))
            : nil

        let attachmentCount: Int? = sqlite3_column_type(statement, 18) != SQLITE_NULL
            ? Int(sqlite3_column_int(statement, 18))
            : nil

        // Column 19 is the ROWID, read by the caller.
        let sendError: Int? = sqlite3_column_type(statement, 20) != SQLITE_NULL
            ? Int(sqlite3_column_int(statement, 20))
            : nil
        
        return Message(
            messageId: messageId,
            chatId: chatId,
            handleId: handleId,
            text: text,
            service: service,
            isFromMe: isFromMe,
            date: date,
            dateRead: dateRead,
            dateDelivered: dateDelivered,
            isRead: isRead,
            isDelivered: isDelivered,
            isSent: isSent,
            cacheHasAttachments: cacheHasAttachments,
            attachmentCount: attachmentCount,
            attachmentInfo: nil, // TODO: Query attachments separately if needed
            groupTitle: groupTitle,
            associatedMessageGuid: associatedMessageGuid,
            associatedMessageType: associatedMessageType,
            expressiveSendStyleId: expressiveSendStyleId,
            sendError: sendError
        )
    }

    /// Extract plain text from the `attributedBody` blob in chat.db.
    ///
    /// Modern Messages leaves `message.text` NULL and puts the body here, so this is
    /// the ONLY path for the large majority of messages — when it fails they arrive
    /// blank (it was failing for ~94% of them).
    ///
    /// The blob is NOT an NSKeyedArchiver plist: it's a legacy **typedstream**
    /// (`NSArchiver`, header "streamtyped"), which NSKeyedUnarchiver cannot decode at
    /// all — so both the secure and the "legacy" NSKeyedUnarchiver paths simply threw.
    /// NSUnarchiver, which could read it, is unavailable in Swift. So we parse out the
    /// string ourselves: find the NSString marker, then read the length-prefixed UTF-8
    /// payload that follows.
    private func extractTextFromAttributedBody(_ data: Data) -> String? {
        guard !data.isEmpty else { return nil }

        // Keep the keyed path first: harmless, and covers any blob that *is* keyed.
        if let s = try? NSKeyedUnarchiver.unarchivedObject(
            ofClass: NSAttributedString.self, from: data), !s.string.isEmpty {
            return s.string
        }

        return Self.parseTypedStreamString(data)
    }

    /// Pull the message body out of a typedstream archive.
    ///
    /// Layout after the class name: `NSString` ... `+` (0x2B) then a length, then the
    /// UTF-8 bytes. Lengths < 0x80 are a single byte; 0x81/0x82 introduce a 2- or
    /// 3-byte little-endian length (that's how anything longer than 127 chars encodes).
    static func parseTypedStreamString(_ data: Data) -> String? {
        guard let marker = data.range(of: Data("NSString".utf8)) else { return nil }
        let bytes = [UInt8](data)

        // The body is introduced by '+' shortly after the class name.
        let searchFrom = data.distance(from: data.startIndex, to: marker.upperBound)
        guard let plus = bytes[searchFrom...].firstIndex(of: 0x2B) else { return nil }
        var i = plus + 1
        guard i < bytes.count else { return nil }

        var length = Int(bytes[i])
        i += 1
        if length == 0x81 {
            guard i + 1 < bytes.count else { return nil }
            length = Int(bytes[i]) | (Int(bytes[i + 1]) << 8)
            i += 2
        } else if length == 0x82 {
            guard i + 2 < bytes.count else { return nil }
            length = Int(bytes[i]) | (Int(bytes[i + 1]) << 8) | (Int(bytes[i + 2]) << 16)
            i += 3
        }

        guard length > 0, i + length <= bytes.count else { return nil }
        let text = String(decoding: bytes[i..<(i + length)], as: UTF8.self)
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    private func dateToCoreDateTimestamp(_ date: Date) -> Double {
        // Convert Date to Core Data timestamp (nanoseconds since 2001-01-01)
        let coreDataEpochOffset: TimeInterval = 978307200
        let secondsSince2001 = date.timeIntervalSince1970 - coreDataEpochOffset
        // Convert to nanoseconds for Messages.app database
        return secondsSince2001 * 1_000_000_000
    }
    
    /// Where this pass reads from.
    ///
    /// - The stored cursors. An install that read forward from the first row
    ///   before the history walk existed has no history cursor and carries on
    ///   forward.
    /// - For an install that synced by date, the row just before the first
    ///   message dated within `dateCursorRescanDays` of that date, read
    ///   forward. Everything below it was read by date already.
    /// - On a first run, `MessageReadPolicy.firstRun`: the recent window
    ///   forward, then history newest first.
    ///
    /// `nil` when chat.db can't answer, so the pass ends and the next tick
    /// tries again.
    private func startingCursors(db: OpaquePointer?) -> MessageCursors? {
        if let rowId = lastRowId {
            return MessageCursors(forwardAfter: rowId, historyBelow: historyBelow)
        }
        if let lastSync = lastSyncDate {
            let rescanFrom = Calendar.current.date(byAdding: .day, value: -dateCursorRescanDays, to: lastSync) ?? lastSync
            guard let rowId = rowBefore(date: rescanFrom, db: db) else { return nil }
            print("Moving to the row cursor: re-reading from row \(rowId) (\(dateCursorRescanDays) days before \(ISO8601DateFormatter().string(from: lastSync)))")
            return MessageCursors(forwardAfter: rowId, historyBelow: nil)
        }
        let since = Calendar.current.date(byAdding: .day, value: -MessageReadPolicy.recentDays, to: Date()) ?? Date()
        guard let rowId = rowBefore(date: since, db: db) else { return nil }
        // Every message this sync reads queues its own attachments, so the
        // one-time attachment walk has nothing to do (see backfillAttachments).
        UserDefaults.standard.set(true, forKey: Self.backfillDoneKey)
        print("First sync: the last \(MessageReadPolicy.recentDays) days (rows after \(rowId)), then older history")
        return MessageReadPolicy.firstRun(rowBeforeRecent: rowId)
    }

    /// The row just before the first message dated after `date`
    /// (`MessageReadPolicy.rowBeforeDateSQL`).
    private func rowBefore(date: Date, db: OpaquePointer?) -> Int64? {
        var stmt: OpaquePointer?
        defer { sqlite3_finalize(stmt) }
        guard sqlite3_prepare_v2(db, MessageReadPolicy.rowBeforeDateSQL, -1, &stmt, nil) == SQLITE_OK else {
            print("⚠️ Cannot place the message cursor: \(String(cString: sqlite3_errmsg(db)))")
            return nil
        }
        sqlite3_bind_int64(stmt, 1, Int64(dateToCoreDateTimestamp(date)))
        guard sqlite3_step(stmt) == SQLITE_ROW else {
            print("⚠️ Cannot place the message cursor: \(String(cString: sqlite3_errmsg(db)))")
            return nil
        }
        return max(0, sqlite3_column_int64(stmt, 0))
    }

    private func loadCursors() {
        let defaults = UserDefaults.standard
        if let stored = defaults.object(forKey: Self.rowCursorKey) as? NSNumber,
           stored.int64Value >= 0 {
            lastRowId = stored.int64Value
        }
        if let stored = defaults.object(forKey: Self.historyCursorKey) as? NSNumber,
           stored.int64Value > 1 {
            historyBelow = stored.int64Value
        }
    }

    /// The history cursor is written before the forward cursor. A forward
    /// cursor saved without it would read as an install with no history left,
    /// and the history would never be read; the reverse order only repeats a
    /// first run.
    private func saveCursors(_ cursors: MessageCursors) {
        let defaults = UserDefaults.standard
        historyBelow = cursors.historyBelow
        if let below = cursors.historyBelow {
            defaults.set(NSNumber(value: below), forKey: Self.historyCursorKey)
        } else {
            defaults.removeObject(forKey: Self.historyCursorKey)
        }
        lastRowId = cursors.forwardAfter
        defaults.set(NSNumber(value: cursors.forwardAfter), forKey: Self.rowCursorKey)
    }

    private func loadLastSyncDate() {
        // Load from UserDefaults or local storage
        if let storedDate = UserDefaults.standard.object(forKey: "virtues.messages.lastSyncDate") as? Date {
            // Validate the date is reasonable (between 2000 and 2100)
            let calendar = Calendar.current
            let year = calendar.component(.year, from: storedDate)
            
            if year >= 2000 && year <= 2100 {
                lastSyncDate = storedDate
                print("Loaded last sync date: \(ISO8601DateFormatter().string(from: storedDate))")
            } else {
                print("⚠️ Discarding invalid stored sync date (year \(year)). Will perform initial sync.")
                // Clear the corrupted value
                UserDefaults.standard.removeObject(forKey: "virtues.messages.lastSyncDate")
                lastSyncDate = nil
            }
        }
    }
    
    private func canAccessMessagesDB() -> Bool {
        // Check file exists first
        guard FileManager.default.fileExists(atPath: dbPath) else {
            print("⚠️ Messages database file does not exist at: \(dbPath)")
            return false
        }

        // Try multiple times with small delays (WAL mode can cause transient locks)
        for attempt in 1...3 {
            if MessageMonitor.canReadMessagesDB() {
                return true
            }
            // If not last attempt, wait briefly and retry
            if attempt < 3 {
                Thread.sleep(forTimeInterval: 0.1)  // 100ms delay
            }
        }

        print("⚠️ Failed to open Messages database after 3 attempts")
        return false
    }

    /// One real read-open of the Messages DB. The single source of truth for
    /// "do we have Full Disk Access?" — shared by the monitor and by
    /// `status`/daemon startup.
    ///
    /// Why an `sqlite3_open_v2` and not `FileManager.isReadableFile`: a stat
    /// does NOT trip macOS TCC, so it neither reports FDA accurately nor gets
    /// this binary listed under System Settings → Full Disk Access. A real
    /// open() attempt does both — a *denied* open is exactly how macOS enrolls
    /// `virtues-collector` in the FDA list, giving the user a row to toggle on.
    static func canReadMessagesDB() -> Bool {
        let path = NSString(string: "~/Library/Messages/chat.db").expandingTildeInPath
        guard FileManager.default.fileExists(atPath: path) else { return false }
        var db: OpaquePointer?
        defer {
            if db != nil { sqlite3_close(db) }
        }
        return sqlite3_open_v2(path, &db, SQLITE_OPEN_READONLY, nil) == SQLITE_OK
    }
}