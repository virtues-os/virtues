import Foundation

/// Where the Mac collector reads `chat.db` next, and the cursors that let a
/// restart resume where it stopped. No I/O here: `MessageMonitor` runs the SQL
/// and keeps the cursors in UserDefaults, and `swift test` runs the same SQL
/// against an invented database.
///
/// Both walks follow `message.ROWID`, which SQLite assigns on insert and only
/// grows (the table is AUTOINCREMENT):
///
/// - The forward walk reads rows above `forwardAfter`, lowest first. Every
///   message that reaches this Mac lands above it, whatever date it carries.
/// - The history walk reads rows below `historyBelow`, highest first, until it
///   passes the first row. `nil` means there is no history left to read.
///
/// A first run starts both walks at the row before the first message dated in
/// the last `recentDays`, so the recent month is read first and older history
/// follows. Every pass reads the forward walk before the history walk, so
/// while history is being read a new message waits behind at most one
/// history read.
public struct MessageCursors: Equatable {
    public var forwardAfter: Int64
    public var historyBelow: Int64?

    public init(forwardAfter: Int64, historyBelow: Int64?) {
        self.forwardAfter = forwardAfter
        self.historyBelow = historyBelow
    }
}

/// One read of `chat.db`: a range of ROWIDs and the order to read it in.
public enum MessageWindow: Equatable {
    case forward(after: Int64)
    case history(below: Int64)

    /// The clause after `FROM message m ...`: bind 1 is `bound`, bind 2 the
    /// row limit.
    public var sql: String {
        switch self {
        case .forward:
            return "WHERE m.ROWID > ? ORDER BY m.ROWID ASC LIMIT ?"
        case .history:
            return "WHERE m.ROWID < ? ORDER BY m.ROWID DESC LIMIT ?"
        }
    }

    public var bound: Int64 {
        switch self {
        case .forward(let after): return after
        case .history(let below): return below
        }
    }
}

public enum MessageReadPolicy {
    /// How far back a first run reads before it starts on older history.
    public static let recentDays = 30

    /// Rows per read. One read of this size takes well under a second on a
    /// Mac, so a decade of history is in the local queue within a minute or
    /// two of the grant.
    public static let batchSize = 5000

    /// The row before the first message dated after bind 1 (chat.db's
    /// nanoseconds since 2001). When no message is dated after it, the last
    /// row, so a walk starting there begins after everything.
    public static let rowBeforeDateSQL = """
        SELECT COALESCE(
            (SELECT MIN(ROWID) - 1 FROM message WHERE date > ?),
            (SELECT COALESCE(MAX(ROWID), 0) FROM message))
        """

    /// The cursors for a Mac that has never synced: the forward walk starts at
    /// the row before the recent window, and the history walk reads that row
    /// and everything below it.
    public static func firstRun(rowBeforeRecent row: Int64) -> MessageCursors {
        MessageCursors(forwardAfter: row, historyBelow: row > 0 ? row + 1 : nil)
    }

    /// Run one pass: a forward read, then a history read when the forward walk
    /// has caught up.
    ///
    /// `read` reads one window of at most `batchSize` rows, stores them in the
    /// local queue, and returns the ROWIDs it read, or `nil` when it could not
    /// store them. A cursor moves only past rows `read` stored, so a failed
    /// read is read again on the next pass.
    ///
    /// Returns the cursors to save and whether another pass should follow
    /// right away. A failed read never asks for one: the next timer tick
    /// retries, rather than a loop against a full disk.
    public static func pass(
        from start: MessageCursors,
        batchSize: Int = batchSize,
        read: (MessageWindow, Int) -> [Int64]?
    ) -> (cursors: MessageCursors, more: Bool) {
        var cursors = start

        guard let forward = read(.forward(after: cursors.forwardAfter), batchSize) else {
            return (cursors, false)
        }
        if let highest = forward.max() {
            cursors.forwardAfter = max(cursors.forwardAfter, highest)
        }
        // More new rows than one read holds: finish them before history.
        if forward.count >= batchSize {
            return (cursors, true)
        }

        guard let below = cursors.historyBelow else { return (cursors, false) }
        guard let history = read(.history(below: below), batchSize) else {
            return (cursors, false)
        }
        // A short read reached the first row. Otherwise the next read starts
        // below the lowest row this one returned.
        if history.count >= batchSize, let lowest = history.min(), lowest > 1 {
            cursors.historyBelow = lowest
        } else {
            cursors.historyBelow = nil
        }
        return (cursors, cursors.historyBelow != nil)
    }
}
