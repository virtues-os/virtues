import XCTest
@testable import CollectorPolicy

final class UploadPolicyTests: XCTestCase {
    private func sizer() -> UploadPolicy.MessageBatchSizer {
        UploadPolicy.MessageBatchSizer(maximum: 2500, transportFloor: 250)
    }

    func testTransportFailuresStopAtTheFloor() {
        var s = sizer()
        for _ in 0..<10 { s.transportFailed() }
        XCTAssertEqual(s.size, 250)
        XCTAssertFalse(s.isolating)
    }

    func testServerFailuresNarrowToOneMessage() {
        var s = sizer()
        var posts = 0
        var verdict = UploadPolicy.ServerFailure.narrowing
        while verdict == .narrowing {
            verdict = s.serverFailed(postedMessages: s.size, postedOtherRecords: false)
            posts += 1
        }
        XCTAssertEqual(verdict, .suspectRecord)
        XCTAssertEqual(s.size, 1)
        XCTAssertTrue(s.isolating)
        XCTAssertLessThanOrEqual(posts, UploadPolicy.maxNarrowingPostsPerCycle)
    }

    func testNarrowingHalvesWhatWasSentNotTheCeiling() {
        // 40 messages waiting: the next post must be smaller than 40.
        var s = sizer()
        XCTAssertEqual(s.serverFailed(postedMessages: 40, postedOtherRecords: true), .narrowing)
        XCTAssertEqual(s.size, 20)
    }

    func testOneMessageBesideOtherRecordsIsNotBlamed() {
        var s = sizer()
        XCTAssertEqual(s.serverFailed(postedMessages: 1, postedOtherRecords: true), .narrowing)
        XCTAssertTrue(s.isolating, "the next post carries the message alone")
        XCTAssertEqual(s.serverFailed(postedMessages: 1, postedOtherRecords: false), .suspectRecord)
    }

    func testAPostWithNoMessagesIsNotNarrowed() {
        var s = sizer()
        XCTAssertEqual(s.serverFailed(postedMessages: 0, postedOtherRecords: true), .notMessages)
        XCTAssertEqual(s.size, 2500)
        XCTAssertFalse(s.isolating)
    }

    func testDeliveriesGrowBackAndEndTheNarrowing() {
        var s = sizer()
        _ = s.serverFailed(postedMessages: 2500, postedOtherRecords: false)
        _ = s.serverFailed(postedMessages: 1250, postedOtherRecords: false)
        XCTAssertTrue(s.isolating)
        s.delivered()
        XCTAssertEqual(s.size, 1250)
        XCTAssertTrue(s.isolating)
        s.delivered()
        XCTAssertEqual(s.size, 2500)
        XCTAssertFalse(s.isolating)
    }

    func testATransportFailureDoesNotUndoANarrowing() {
        var s = sizer()
        _ = s.serverFailed(postedMessages: 200, postedOtherRecords: false)
        XCTAssertEqual(s.size, 100)
        s.transportFailed()
        XCTAssertEqual(s.size, 100)
    }

    func testSettingAsideRestoresFullPosts() {
        var s = sizer()
        _ = s.serverFailed(postedMessages: 1, postedOtherRecords: false)
        s.setAside()
        XCTAssertEqual(s.size, 2500)
        XCTAssertFalse(s.isolating)
    }

    func testRetentionCoversTheDeliveryRecheck() {
        // MessageMonitor re-reads the owner's last 15 minutes of messages.
        XCTAssertGreaterThan(UploadPolicy.sentRowRetention, 15 * 60 + 5 * 60)
        XCTAssertLessThanOrEqual(UploadPolicy.sentRowRetention, 2 * 3600)
    }

    func testAttachmentsWaitOnAnExpensiveOrConstrainedLink() {
        XCTAssertTrue(UploadPolicy.mayUploadAttachments(isExpensive: false, isConstrained: false))
        XCTAssertFalse(UploadPolicy.mayUploadAttachments(isExpensive: true, isConstrained: false))
        XCTAssertFalse(UploadPolicy.mayUploadAttachments(isExpensive: false, isConstrained: true))
    }
}
