import SwiftUI
import UniformTypeIdentifiers

struct PreferencesView: View {
    @EnvironmentObject private var store: TempoStore

    @State private var showImporter = false
    @State private var unusedMediaFiles: [String] = []
    @State private var showUnusedMediaAlert = false

    var body: some View {
        Form {
            Section("Appearance") {
                Picker("Theme", selection: Binding(
                    get: { store.theme },
                    set: { newTheme in Task { await store.applyTheme(newTheme) } }
                )) {
                    ForEach(ThemeDTO.allCases, id: \.self) { t in
                        Text(t.label).tag(t)
                    }
                }
            }

            Section("Study") {
                Toggle("Autoplay Card Audio", isOn: $store.autoplay)
            }

            Section("Collection & Packages") {
                Button("Import .apkg / .colpkg") {
                    showImporter = true
                }
                Button("Load Sample Decks") {
                    Task { await store.openCollection(demo: true) }
                }
                Button("Export Collection (.colpkg)") {
                    Task { await exportColpkg() }
                }
            }

            Section("Maintenance") {
                Button("Check Database") {
                    Task { await store.checkDatabase() }
                }
                Button("Create Backup") {
                    Task { await store.createBackup() }
                }
                Button("Check Unused Media") {
                    Task { await checkUnusedMedia() }
                }
            }
        }
        .navigationTitle("Preferences")
        .fileImporter(
            isPresented: $showImporter,
            allowedContentTypes: [UTType(filenameExtension: "apkg") ?? .data, UTType(filenameExtension: "colpkg") ?? .data],
            allowsMultipleSelection: false
        ) { result in
            if case .success(let urls) = result, let url = urls.first {
                Task { await store.importPackage(url: url) }
            }
        }
        .alert("Unused Media (\(unusedMediaFiles.count))", isPresented: $showUnusedMediaAlert) {
            if !unusedMediaFiles.isEmpty {
                Button("Move to Trash", role: .destructive) {
                    Task {
                        try? await store.runVoid(.trashMedia(files: unusedMediaFiles))
                        store.statusMessage = "Trashed \(unusedMediaFiles.count) unused files"
                    }
                }
            }
            Button("OK", role: .cancel) {}
        } message: {
            Text(unusedMediaFiles.isEmpty ? "No unused media files found." : unusedMediaFiles.prefix(10).joined(separator: "\n"))
        }
    }

    private func exportColpkg() async {
        let exportURL = store.collectionURL.deletingLastPathComponent().appendingPathComponent("tempo-export.colpkg")
        do {
            try await store.runVoid(.exportColpkg(path: exportURL.path, withMedia: true, legacy: false))
            store.statusMessage = "Exported to \(exportURL.lastPathComponent)"
        } catch {
            store.errorMessage = error.localizedDescription
        }
    }

    private func checkUnusedMedia() async {
        do {
            unusedMediaFiles = try await store.run(.unusedMedia, as: [String].self)
            showUnusedMediaAlert = true
        } catch {
            store.errorMessage = error.localizedDescription
        }
    }
}
