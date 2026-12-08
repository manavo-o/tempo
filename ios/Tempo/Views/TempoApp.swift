import SwiftUI

@main
struct TempoApp: App {
    @StateObject private var store = TempoStore()

    var body: some Scene {
        WindowGroup {
            ContentView()
                .environmentObject(store)
                .preferredColorScheme(store.palette.dark ? .dark : .light)
                .task {
                    await store.bootstrapIfNeeded()
                }
        }
    }
}
