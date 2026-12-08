import Charts
import SwiftUI

struct StatsView: View {
    @EnvironmentObject private var store: TempoStore

    @State private var days: UInt32 = 30
    @State private var stats: StatsSummaryDTO?
    @State private var isLoading = false

    private let dayOptions: [(String, UInt32)] = [
        ("30 Days", 30),
        ("90 Days", 90),
        ("1 Year", 365),
        ("All Time", 0),
    ]

    var body: some View {
        ScrollView {
            VStack(spacing: 20) {
                Picker("Range", selection: $days) {
                    ForEach(dayOptions, id: \.1) { label, value in
                        Text(label).tag(value)
                    }
                }
                .pickerStyle(.segmented)

                if let stats {
                    todaySection(stats)
                    reviewsChart(stats)
                    cardCountsChart(stats)
                    hourlyChart(stats)
                    retentionSection(stats)
                } else if isLoading {
                    ProgressView("Loading statistics...")
                        .padding(.top, 40)
                } else {
                    Text("No statistics available.")
                        .foregroundStyle(.secondary)
                        .padding(.top, 40)
                }
            }
            .padding()
        }
        .navigationTitle("Statistics")
        .task(id: days) {
            await loadStats()
        }
        .refreshable {
            await loadStats()
        }
    }

    private func todaySection(_ stats: StatsSummaryDTO) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Today")
                .font(.headline)
            HStack(spacing: 12) {
                metricCard(title: "Studied", value: "\(stats.studiedTodayCards) cards")
                metricCard(title: "Time", value: String(format: "%.1f min", stats.studiedTodaySecs / 60))
                metricCard(title: "Avg Ease", value: String(format: "%.0f%%", stats.averageEase * 100))
            }
        }
    }

    private func reviewsChart(_ stats: StatsSummaryDTO) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Reviews")
                .font(.headline)
            if stats.reviewsByDay.isEmpty {
                Text("No reviews in this period.")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            } else {
                Chart(stats.reviewsByDay) { point in
                    BarMark(
                        x: .value("Day", point.day),
                        y: .value("Reviews", point.count)
                    )
                    .foregroundStyle(Color(rgbHex: store.palette.accent))
                }
                .frame(height: 180)
            }
        }
        .padding()
        .background(Color(rgbHex: store.palette.surface), in: RoundedRectangle(cornerRadius: 12))
    }

    private func cardCountsChart(_ stats: StatsSummaryDTO) -> some View {
        let slices: [(String, UInt32, Color)] = [
            ("New", stats.cardCountsNew, Color(rgbHex: store.palette.new)),
            ("Learning", stats.cardCountsLearning, Color(rgbHex: store.palette.learning)),
            ("Young", stats.cardCountsYoung, .teal),
            ("Mature", stats.cardCountsMature, Color(rgbHex: store.palette.due)),
            ("Suspended", stats.cardCountsSuspended, .gray),
            ("Buried", stats.cardCountsBuried, .secondary),
        ].filter { $0.1 > 0 }

        return VStack(alignment: .leading, spacing: 10) {
            Text("Card Counts")
                .font(.headline)
            if slices.isEmpty {
                Text("No cards in collection.")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            } else {
                Chart(slices, id: \.0) { label, count, color in
                    SectorMark(
                        angle: .value("Count", count),
                        innerRadius: .ratio(0.55),
                        angularInset: 1.5
                    )
                    .foregroundStyle(color)
                    .annotation(position: .overlay) {
                        if count > 0 {
                            Text("\(count)")
                                .font(.caption2.bold())
                                .foregroundStyle(.white)
                        }
                    }
                }
                .frame(height: 200)

                LazyVGrid(columns: [GridItem(.adaptive(minimum: 110))], alignment: .leading, spacing: 6) {
                    ForEach(slices, id: \.0) { label, count, color in
                        HStack(spacing: 6) {
                            Circle().fill(color).frame(width: 8, height: 8)
                            Text("\(label): \(count)")
                                .font(.caption)
                        }
                    }
                }
            }
        }
        .padding()
        .background(Color(rgbHex: store.palette.surface), in: RoundedRectangle(cornerRadius: 12))
    }

    private func hourlyChart(_ stats: StatsSummaryDTO) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Hourly Breakdown")
                .font(.headline)
            if stats.hourlyCounts.isEmpty {
                Text("No hourly data.")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            } else {
                Chart(stats.hourlyCounts) { point in
                    BarMark(
                        x: .value("Hour", point.bucket),
                        y: .value("Reviews", point.count)
                    )
                    .foregroundStyle(Color(rgbHex: store.palette.due))
                }
                .frame(height: 150)
            }
        }
        .padding()
        .background(Color(rgbHex: store.palette.surface), in: RoundedRectangle(cornerRadius: 12))
    }

    private func retentionSection(_ stats: StatsSummaryDTO) -> some View {
        let youngTotal = stats.trueRetentionYoungPassed + stats.trueRetentionYoungFailed
        let matureTotal = stats.trueRetentionMaturePassed + stats.trueRetentionMatureFailed
        let youngPct = youngTotal > 0 ? Double(stats.trueRetentionYoungPassed) / Double(youngTotal) * 100 : 0
        let maturePct = matureTotal > 0 ? Double(stats.trueRetentionMaturePassed) / Double(matureTotal) * 100 : 0

        return VStack(alignment: .leading, spacing: 10) {
            Text("True Retention")
                .font(.headline)
            HStack(spacing: 12) {
                metricCard(title: "Young", value: String(format: "%.1f%%", youngPct))
                metricCard(title: "Mature", value: String(format: "%.1f%%", maturePct))
                metricCard(title: "Retrievability", value: String(format: "%.1f%%", stats.averageRetrievability * 100))
            }
        }
    }

    private func metricCard(title: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title)
                .font(.caption)
                .foregroundStyle(.secondary)
            Text(value)
                .font(.headline.monospacedDigit())
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .background(Color(rgbHex: store.palette.surface), in: RoundedRectangle(cornerRadius: 10))
    }

    private func loadStats() async {
        isLoading = true
        defer { isLoading = false }
        do {
            stats = try await store.run(.statsSummary(query: "", days: days))
        } catch {
            store.errorMessage = error.localizedDescription
        }
    }
}
