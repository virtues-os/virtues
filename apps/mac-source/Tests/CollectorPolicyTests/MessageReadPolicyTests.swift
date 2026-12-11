import SQLite3
import XCTest
@testable import CollectorPolicy

/// An invented chat.db with only what the read windows touch: `message` with
/// its ROWID and chat.db's date (nanoseconds since 2001-01-01).
private final class FixtureChatDB {
    private var db: OpaquePointer?
    /// A fixed "now", so the recent window does not move under the test.
    static let now = Date(timeIntervalSince1970: 1_790_000_000)

    init() {
        XCTAssertEqual(sqlite3_open(":memory:", &db), SQLITE_OK)
        exec("CREATE TABLE message (ROWID INTEGER PRIMARY KEY AUTOINCREMENT, guid TEXT, date INTEGER)")
    }

    deinit { sqlite3_close(db) }

    static func coreDataNanos(_ date: Date) -> Int64 {
        Int64((date.timeIntervalSince1970 - 978_307_200) * 1_000_000_000)
    }

    static func daysAgo(_ days: Double) -> Date {
        now.addingTimeInterval(-days * 86_400)
    }

    @discardableResult
    func insert(daysAgo days: Double) -> Int64 {
        var stmt: OpaquePointer?
        defer { sqlite3_finalize(stmt) }
        XCTAssertEqual(sqlite3_prepare_v2(db, "INSERT INTO message (guid, date) VALUES (?, ?)", -1, &stmt, nil), SQLITE_OK)
        let guid = UUID().uuidString as NSString
        sqlite3_bind_text(stmt, 1, guid.utf8String, -1, unsafeBitCast(-1, to: sqlite3_destructor_type.self))
        sqlite3_bind_int64(stmt, 2, Self.coreDataNanos(Self.daysAgo(days)))
        XCTAssertEqual(sqlite3_step(stmt), SQLITE_DONE)
        return sqlite3_last_insert_rowid(db)
    }

    func rowBefore(daysAgo days: Double) -> Int64 {
        var stmt: OpaquePointer?
        defer { sqlite3_finalize(stmt) }
        XCTAssertEqual(sqlite3_prepare_v2(db, MessageReadPolicy.rowBeforeDateSQL, -1, &stmt, nil), SQLITE_OK)
        sqlite3_bind_int64(stmt, 1, Self.coreDataNanos(Self.daysAgo(days)))
        XCTAssertEqual(sqlite3_step(stmt), SQLITE_ROW)
        return sqlite3_column_int64(stmt, 0)
    }

    /// The ROWIDs one window returns, in its order, with the clause the
    /// collector appends to its own SELECT.
    func read(_ window: MessageWindow, limit: Int) -> [Int64] {
        var stmt: OpaquePointer?
        defer { sqlite3_finalize(stmt) }
        XCTAssertEqual(sqlite3_prepare_v2(db, "SELECT m.ROWID FROM message m " + window.sql, -1, &stmt, nil), SQLITE_OK)
        sqlite3_bind_int64(stmt, 1, window.bound)
        sqlite3_bind_int(stmt, 2, Int32(limit))
        var out: [Int64] = []
        while sqlite3_step(stmt) == SQLITE_ROW { out.append(sqlite3_column_int64(stmt, 0)) }
        return out
    }

    func dateNanos(of rowId: Int64) -> Int64 {
        var stmt: OpaquePointer?
        defer { sqlite3_finalize(stmt) }
        XCTAssertEqual(sqlite3_prepare_v2(db, "SELECT date FROM message WHERE ROWID = ?", -1, &stmt, nil), SQLITE_OK)
        sqlite3_bind_int64(stmt, 1, rowId)
        XCTAssertEqual(sqlite3_step(stmt), SQLITE_ROW)
        return sqlite3_column_int64(stmt, 0)
    }

    var allRowIds: Set<Int64> {
        Set(read(.forward(after: 0), limit: Int(Int32.max)))
    }

    private func exec(_ sql: String) {
        XCTAssertEqual(sqlite3_exec(db, sql, nil, nil, nil), SQLITE_OK)
    }
}

final class MessageReadPolicyTests: XCTestCase {
    /// Two years of history, one message every three days, oldest first.
    private func history(_ chat: FixtureChatDB) {
        for day in stride(from: 730.0, to: 0, by: -3) {
            chat.insert(daysAgo: day)
        }
    }

    private func firstRun(_ chat: FixtureChatDB) -> MessageCursors {
        MessageReadPolicy.firstRun(rowBeforeRecent: chat.rowBefore(daysAgo: Double(MessageReadPolicy.recentDays)))
    }

    func testAFirstRunReadsTheRecentMonthBeforeAnyOlderHistory() {
        let chat = FixtureChatDB()
        history(chat)
        // A text from the phone that iCloud delivered late: an old date on a
        // new row. It lands above the floor, so the forward walk reads it.
        let lateArrival = chat.insert(daysAgo: 400)

        var cursors = firstRun(chat)
        var order: [Int64] = []
        var passes = 0
        var more = true
        while more {
            (cursors, more) = MessageReadPolicy.pass(from: cursors, batchSize: 7) { window, limit in
                let rows = chat.read(window, limit: limit)
                order += rows
                return rows
            }
            passes += 1
            XCTAssertLessThan(passes, 1000, "the walk must end")
        }

        XCTAssertEqual(Set(order), chat.allRowIds, "every row is read")
        XCTAssertEqual(order.count, Set(order).count, "and none twice")
        XCTAssertNil(cursors.historyBelow, "history is finished")
        XCTAssertEqual(cursors.forwardAfter, lateArrival)

        // Every message dated in the recent window comes before the first row
        // of older history.
        let cutoff = FixtureChatDB.coreDataNanos(FixtureChatDB.daysAgo(Double(MessageReadPolicy.recentDays)))
        let recent = order.filter { chat.dateNanos(of: $0) > cutoff }
        XCTAssertFalse(recent.isEmpty)
        let firstOlder = order.firstIndex { chat.dateNanos(of: $0) <= cutoff && $0 != lateArrival }!
        XCTAssertTrue(recent.allSatisfy { order.firstIndex(of: $0)! < firstOlder })

        // Older history arrives newest first.
        let older = order.filter { chat.dateNanos(of: $0) <= cutoff && $0 != lateArrival }
        XCTAssertEqual(older, older.sorted(by: >))
    }

    func testALiveMessageDuringTheCatchUpIsReadOnTheNextPass() {
        let chat = FixtureChatDB()
        history(chat)
        var cursors = firstRun(chat)

        // Read the recent window and start on history.
        (cursors, _) = MessageReadPolicy.pass(from: cursors, batchSize: 5) { w, l in chat.read(w, limit: l) }
        (cursors, _) = MessageReadPolicy.pass(from: cursors, batchSize: 5) { w, l in chat.read(w, limit: l) }
        XCTAssertNotNil(cursors.historyBelow, "history is still being read")

        let live = chat.insert(daysAgo: 0)
        var readNext: [Int64] = []
        (cursors, _) = MessageReadPolicy.pass(from: cursors, batchSize: 5) { w, l in
            let rows = chat.read(w, limit: l)
            readNext += rows
            return rows
        }
        XCTAssertEqual(readNext.first, live, "the forward walk goes before history")
        XCTAssertEqual(cursors.forwardAfter, live)
    }

    func testARestartResumesFromTheSavedCursors() {
        let chat = FixtureChatDB()
        history(chat)
        var cursors = firstRun(chat)
        var read: [Int64] = []
        for _ in 0..<6 {
            (cursors, _) = MessageReadPolicy.pass(from: cursors, batchSize: 9) { w, l in
                let rows = chat.read(w, limit: l)
                read += rows
                return rows
            }
        }

        // What UserDefaults would hand back after a restart.
        var resumed = MessageCursors(forwardAfter: cursors.forwardAfter, historyBelow: cursors.historyBelow)
        chat.insert(daysAgo: 0)
        var more = true
        while more {
            (resumed, more) = MessageReadPolicy.pass(from: resumed, batchSize: 9) { w, l in
                let rows = chat.read(w, limit: l)
                read += rows
                return rows
            }
        }
        XCTAssertEqual(Set(read), chat.allRowIds)
        XCTAssertEqual(read.count, Set(read).count)
    }

    func testAFailedReadHoldsTheCursorAndStopsTheCatchUp() {
        let chat = FixtureChatDB()
        history(chat)
        let start = firstRun(chat)
        let (forwardDone, _) = MessageReadPolicy.pass(from: start, batchSize: 100) { w, l in
            if case .history = w { return nil }
            return chat.read(w, limit: l)
        }
        XCTAssertEqual(forwardDone.historyBelow, start.historyBelow, "history did not move")

        let (held, more) = MessageReadPolicy.pass(from: forwardDone, batchSize: 100) { _, _ in nil }
        XCTAssertEqual(held, forwardDone)
        XCTAssertFalse(more, "a failure waits for the next tick")
    }

    func testAMacWithOnlyRecentMessagesHasNoHistoryToRead() {
        let chat = FixtureChatDB()
        for day in [20.0, 10, 1] { chat.insert(daysAgo: day) }
        let cursors = firstRun(chat)
        XCTAssertEqual(cursors, MessageCursors(forwardAfter: 0, historyBelow: nil))
    }

    func testAMacWithNothingRecentStartsAfterTheLastRow() {
        let chat = FixtureChatDB()
        for day in [300.0, 200, 100] { chat.insert(daysAgo: day) }
        let cursors = firstRun(chat)
        XCTAssertEqual(cursors, MessageCursors(forwardAfter: 3, historyBelow: 4))
    }

    /// An install that read forward from the first row before the history
    /// walk existed has no history cursor. It keeps reading forward, now in
    /// back-to-back passes.
    func testAnInstallOnTheOldForwardCursorKeepsReadingForward() {
        let chat = FixtureChatDB()
        history(chat)
        var cursors = MessageCursors(forwardAfter: 40, historyBelow: nil)
        var read: [Int64] = []
        var more = true
        while more {
            (cursors, more) = MessageReadPolicy.pass(from: cursors, batchSize: 25) { w, l in
                if case .history = w { XCTFail("no history walk on the old cursor") }
                let rows = chat.read(w, limit: l)
                read += rows
                return rows
            }
        }
        XCTAssertEqual(read, read.sorted())
        XCTAssertEqual(Set(read), chat.allRowIds.filter { $0 > 40 })
    }
}
