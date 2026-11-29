import Foundation

/// The pure rules for posting the queue to the server: how many messages go
/// in one post, when one message is set aside, how long a sent row stays on
/// this Mac, and when attachment bytes wait for a cheaper link. `Uploader`
/// does the posting.
public enum UploadPolicy {
    /// What a post that the server answered with a 5xx means for the next one.
    public enum ServerFailure: Equatable {
        /// The next post carries fewer messages, at once, to find which of
        /// them the server refuses.
        case narrowing
        /// The post carried one message and the server refused it. If the
        /// server takes a post with no records, this message is the cause.
        case suspectRecord
        /// The post carried no messages, so making it smaller cannot help.
        case notMessages
    }

    /// The number of messages in the next post.
    ///
    /// The queue sends newest first, so a post the server keeps refusing
    /// would otherwise be the same newest messages on every tick, and nothing
    /// behind them would ever move. Two causes are told apart:
    /// - A transport failure (no answer in time) halves the size down to
    ///   `transportFloor`: a slow link needs smaller posts, not one message.
    /// - A 5xx halves it down to one message, so the message the server
    ///   refuses ends up alone in a post and can be set aside.
    /// Each delivered post doubles it back toward `maximum`.
    public struct MessageBatchSizer: Equatable {
        public let maximum: Int
        public let transportFloor: Int
        public private(set) var size: Int
        /// True while a 5xx is being narrowed down to one message. Posts then
        /// carry messages only, so a refused app event or visit cannot make a
        /// message look like the cause.
        public private(set) var isolating = false

        public init(maximum: Int, transportFloor: Int) {
            self.maximum = maximum
            self.transportFloor = min(transportFloor, maximum)
            self.size = maximum
        }

        public mutating func delivered() {
            size = min(maximum, size * 2)
            if size >= maximum { isolating = false }
        }

        public mutating func transportFailed() {
            // Never raise the size: a narrowing below the floor keeps going.
            size = max(min(size, transportFloor), size / 2)
        }

        /// A 5xx for a post that carried `postedMessages` messages and, when
        /// `postedOtherRecords`, app events, visits or bookmarks beside them.
        public mutating func serverFailed(postedMessages: Int, postedOtherRecords: Bool) -> ServerFailure {
            guard postedMessages > 0 else { return .notMessages }
            isolating = true
            if postedMessages <= 1 {
                size = 1
                // With other records in the post, any of them may be the
                // cause. The next post carries this one message alone.
                return postedOtherRecords ? .narrowing : .suspectRecord
            }
            // Halve what was actually sent: a queue holding fewer messages
            // than `size` would otherwise send the same post again.
            size = max(1, min(size, postedMessages) / 2)
            return .narrowing
        }

        /// The refused message was set aside. The rest go at full size again.
        public mutating func setAside() {
            size = maximum
            isolating = false
        }

        /// No messages are waiting, so there is nothing left to narrow.
        public mutating func queueEmpty() {
            isolating = false
            size = maximum
        }
    }

    /// The most posts one upload cycle makes while narrowing a 5xx. Halving
    /// 2,500 messages reaches one in 12 posts, so 16 finds the message within
    /// one cycle. A server that refuses everything stops the cycle at 16 posts
    /// instead of posting all day.
    public static let maxNarrowingPostsPerCycle = 16

    /// How long a row the server has acknowledged stays in the local queue.
    ///
    /// The queue holds copies of Messages and browser history, so a sent row
    /// is kept only while something still reads it. The longest such reader is
    /// the delivery recheck in `MessageMonitor`: it reads the owner's own
    /// messages from the last 15 minutes again, and the queue compares each
    /// re-read with its row so that only a changed delivery state is sent
    /// again. A row gone before the 15 minutes end would be sent again on
    /// every tick until they do. One hour covers those 15 minutes, plus a
    /// 5-minute upload tick and a late tick after sleep. Nothing reads an
    /// uploaded app event or browser visit, and they use the same hour.
    public static let sentRowRetention: TimeInterval = 60 * 60

    /// Whether attachment bytes may go now. On a link macOS marks expensive
    /// (a phone hotspot, a cellular modem) or constrained (Low Data Mode),
    /// they wait: a cycle can send 48 MB of them. Message text, app events and
    /// visits are small and still go.
    public static func mayUploadAttachments(isExpensive: Bool, isConstrained: Bool) -> Bool {
        !isExpensive && !isConstrained
    }
}
