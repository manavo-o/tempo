import XCTest
@testable import Tempo

final class TempoClientTests: XCTestCase {
    private var tempDir: URL!

    override func setUpWithError() throws {
        tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("tempo-ios-tests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        if let tempDir {
            try? FileManager.default.removeItem(at: tempDir)
        }
    }

    func testOpenDemoStudyGradeUndoBrowseStats() throws {
        let client = try TempoClient()
        let collectionPath = tempDir.appendingPathComponent("test.anki2").path

        let view: StudyViewDTO = try client.call(.open(path: collectionPath, create: true, demo: true))
        XCTAssertFalse(view.decks.isEmpty, "Demo collection should contain sample decks")

        let firstDeck = try XCTUnwrap(view.decks.first(where: { $0.counts.total > 0 }))
        let selected: StudyViewDTO = try client.call(.selectDeck(id: firstDeck.id))
        let card = try XCTUnwrap(selected.card, "Selected deck with due/new cards should yield a ReviewCard")

        let graded: StudyViewDTO = try client.call(.grade(ticket: card.ticket, rating: .good, milliseconds: 1200))
        XCTAssertTrue(graded.canUndo, "Grading a card should enable undo")

        let undone: StudyViewDTO = try client.call(.undo)
        XCTAssertEqual(undone.card?.cardId, card.cardId, "Undo should restore the previously graded card")

        let browse: BrowsePageDTO = try client.call(
            .browse(query: "", mode: .cards, sort: .none, reverse: false, offset: 0)
        )
        XCTAssertFalse(browse.rows.isEmpty, "Browse should return cards from the demo collection")

        let stats: StatsSummaryDTO = try client.call(.statsSummary(query: "", days: 30))
        XCTAssertGreaterThan(
            stats.cardCountsNew + stats.cardCountsLearning + stats.cardCountsYoung + stats.cardCountsMature,
            0,
            "Stats should reflect cards in the demo collection"
        )
    }

    func testStaticWebAssets() {
        XCTAssertFalse(TempoClient.baseWebCSS().isEmpty)
        XCTAssertFalse(TempoClient.cardRuntimeJS().isEmpty)
        XCTAssertNotNil(TempoClient.webAsset(path: "/.tempo-mathjax.js"))
        XCTAssertNotNil(TempoClient.webAsset(path: "/.tempo-image-occlusion.js"))
    }
}
