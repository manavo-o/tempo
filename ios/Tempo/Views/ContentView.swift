import SwiftUI

struct ContentView: View {
    @EnvironmentObject private var store: TempoStore
    @Environment(\.horizontalSizeClass) private var sizeClass

    var body: some View {
        Group {
            if sizeClass == .regular {
                iPadLayout
            } else {
                iPhoneLayout
            }
        }
        .tint(Color(rgbHex: store.palette.accent))
        .alert("Error", isPresented: Binding(
            get: { store.errorMessage != nil },
            set: { if !$0 { store.errorMessage = nil } }
        )) {
            Button("OK", role: .cancel) { store.errorMessage = nil }
        } message: {
            Text(store.errorMessage ?? "")
        }
        .overlay(alignment: .bottom) {
            if let status = store.statusMessage {
                statusToast(status)
                    .padding(.bottom, 16)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                    .task(id: status) {
                        try? await Task.sleep(for: .seconds(3))
                        if store.statusMessage == status {
                            withAnimation { store.statusMessage = nil }
                        }
                    }
            }
        }
    }

    private var iPadLayout: some View {
        NavigationSplitView {
            List(SidebarDestination.allCases, selection: Binding(
                get: { store.selectedDestination as SidebarDestination? },
                set: { if let v = $0 { store.selectedDestination = v } }
            )) { destination in
                Label(destination.rawValue, systemImage: destination.systemImage)
                    .tag(destination)
            }
            .navigationTitle("Tempo")
        } detail: {
            NavigationStack {
                destinationView(store.selectedDestination)
            }
        }
    }

    private var iPhoneLayout: some View {
        TabView(selection: $store.selectedDestination) {
            NavigationStack {
                DecksView()
            }
            .tabItem {
                Label("Decks", systemImage: SidebarDestination.decks.systemImage)
            }
            .tag(SidebarDestination.decks)

            NavigationStack {
                BrowseView()
            }
            .tabItem {
                Label("Browse", systemImage: SidebarDestination.browse.systemImage)
            }
            .tag(SidebarDestination.browse)

            NavigationStack {
                StatsView()
            }
            .tabItem {
                Label("Stats", systemImage: SidebarDestination.stats.systemImage)
            }
            .tag(SidebarDestination.stats)

            NavigationStack {
                SyncView()
            }
            .tabItem {
                Label("Sync", systemImage: SidebarDestination.sync.systemImage)
            }
            .tag(SidebarDestination.sync)

            NavigationStack {
                PreferencesView()
            }
            .tabItem {
                Label("Settings", systemImage: SidebarDestination.preferences.systemImage)
            }
            .tag(SidebarDestination.preferences)
        }
    }

    @ViewBuilder
    private func destinationView(_ destination: SidebarDestination) -> some View {
        switch destination {
        case .decks:
            DecksView()
        case .browse:
            BrowseView()
        case .stats:
            StatsView()
        case .sync:
            SyncView()
        case .preferences:
            PreferencesView()
        }
    }

    private func statusToast(_ text: String) -> some View {
        Text(text)
            .font(.footnote.weight(.medium))
            .foregroundStyle(Color(rgbHex: store.palette.onAccent))
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
            .background(Color(rgbHex: store.palette.accent), in: Capsule())
            .shadow(radius: 4)
            .onTapGesture {
                withAnimation { store.statusMessage = nil }
            }
    }
}
