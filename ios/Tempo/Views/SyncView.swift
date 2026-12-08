import SwiftUI

struct SyncView: View {
    @EnvironmentObject private var store: TempoStore

    @State private var username = ""
    @State private var password = ""
    @State private var includeMedia = true
    @State private var customEndpoint = ""
    @State private var isSyncing = false
    @State private var confirmFullUpload = false
    @State private var confirmFullDownload = false

    private var endpointOrNil: String? {
        let trimmed = customEndpoint.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    var body: some View {
        Form {
            Section("AnkiWeb Account") {
                HStack {
                    Text("Status")
                    Spacer()
                    Text(store.isSignedIn ? "Signed In" : "Signed Out")
                        .foregroundStyle(store.isSignedIn ? .green : .secondary)
                }

                if !store.isSignedIn {
                    TextField("AnkiWeb Email / Username", text: $username)
                        .textContentType(.username)
                        .keyboardType(.emailAddress)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                    SecureField("Password", text: $password)
                        .textContentType(.password)
                }

                Toggle("Sync Media", isOn: $includeMedia)
                TextField("Custom Sync Server (optional)", text: $customEndpoint)
                    .autocorrectionDisabled()
                    .textInputAutocapitalization(.never)
            }

            Section("Actions") {
                Button {
                    Task { await performSync() }
                } label: {
                    HStack {
                        Label("Sync Now", systemImage: "arrow.triangle.2.circlepath")
                        Spacer()
                        if isSyncing { ProgressView() }
                    }
                }
                .disabled(isSyncing || (!store.isSignedIn && (username.isEmpty || password.isEmpty)))

                Button("Force Full Upload to AnkiWeb") {
                    confirmFullUpload = true
                }
                .disabled(isSyncing || (!store.isSignedIn && (username.isEmpty || password.isEmpty)))

                Button("Force Full Download from AnkiWeb", role: .destructive) {
                    confirmFullDownload = true
                }
                .disabled(isSyncing || (!store.isSignedIn && (username.isEmpty || password.isEmpty)))

                if store.isSignedIn {
                    Button("Sign Out", role: .destructive) {
                        Task {
                            try? await store.runVoid(.logoutSync)
                            await store.refreshSignInStatus()
                            store.statusMessage = "Signed out of AnkiWeb"
                        }
                    }
                }
            }
        }
        .navigationTitle("AnkiWeb Sync")
        .confirmationDialog("Upload entire local collection to AnkiWeb?", isPresented: $confirmFullUpload, titleVisibility: .visible) {
            Button("Full Upload", role: .destructive) {
                Task { await performFullUpload() }
            }
        }
        .confirmationDialog("Overwrite local collection with AnkiWeb?", isPresented: $confirmFullDownload, titleVisibility: .visible) {
            Button("Full Download", role: .destructive) {
                Task { await performFullDownload() }
            }
        }
    }

    private func performSync() async {
        isSyncing = true
        defer { isSyncing = false }
        do {
            let creds: SyncCredentialsDTO? = store.isSignedIn ? nil : SyncCredentialsDTO(username: username, password: password)
            let view: StudyViewDTO = try await store.run(
                .sync(credentials: creds, includeMedia: includeMedia)
            )
            password = ""
            await store.refreshSignInStatus()
            await store.applyStudyView(view, resetAnswer: true)
            if view.message == nil {
                store.statusMessage = "Sync complete"
            }
        } catch {
            store.errorMessage = error.localizedDescription
        }
    }

    private func performFullUpload() async {
        isSyncing = true
        defer { isSyncing = false }
        do {
            let view: StudyViewDTO = try await store.run(.fullUpload(includeMedia: includeMedia))
            await store.refreshSignInStatus()
            await store.applyStudyView(view, resetAnswer: true)
            if view.message == nil {
                store.statusMessage = "Full upload complete"
            }
        } catch {
            store.errorMessage = error.localizedDescription
        }
    }

    private func performFullDownload() async {
        isSyncing = true
        defer { isSyncing = false }
        do {
            let view: StudyViewDTO = try await store.run(.fullDownload(includeMedia: includeMedia))
            await store.refreshSignInStatus()
            await store.applyStudyView(view, resetAnswer: true)
            if view.message == nil {
                store.statusMessage = "Full download complete"
            }
        } catch {
            store.errorMessage = error.localizedDescription
        }
    }
}
