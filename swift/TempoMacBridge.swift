import AppKit
import Combine
import SwiftUI

private struct TempoNavDestination: Identifiable {
    let id: Int32
    let title: String
    let symbol: String
}

private let tempoDestinations: [TempoNavDestination] = [
    TempoNavDestination(id: 0, title: "Decks", symbol: "rectangle.stack"),
    TempoNavDestination(id: 1, title: "Add", symbol: "plus.circle"),
    TempoNavDestination(id: 2, title: "Browse", symbol: "magnifyingglass"),
    TempoNavDestination(id: 3, title: "Stats", symbol: "chart.bar"),
    TempoNavDestination(id: 4, title: "Sync", symbol: "arrow.triangle.2.circlepath"),
    TempoNavDestination(id: 5, title: "Preferences", symbol: "gearshape"),
]

private final class TempoNavModel: ObservableObject {
    @Published var activeScreen: Int32
    @Published var isDark: Bool
    var ctx: UnsafeMutableRawPointer?
    var navCallback: (@convention(c) (UnsafeMutableRawPointer?, Int32) -> Void)?
    var cleanupCallback: (@convention(c) (UnsafeMutableRawPointer?) -> Void)?

    init(
        activeScreen: Int32,
        isDark: Bool,
        ctx: UnsafeMutableRawPointer?,
        navCallback: (@convention(c) (UnsafeMutableRawPointer?, Int32) -> Void)?,
        cleanupCallback: (@convention(c) (UnsafeMutableRawPointer?) -> Void)?
    ) {
        self.activeScreen = activeScreen
        self.isDark = isDark
        self.ctx = ctx
        self.navCallback = navCallback
        self.cleanupCallback = cleanupCallback
    }

    func select(_ index: Int32) {
        NSHapticFeedbackManager.defaultPerformer.perform(.alignment, performanceTime: .now)
        navCallback?(ctx, index)
    }
}

private struct TempoPillButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed ? 0.97 : 1.0)
            .animation(.spring(response: 0.16, dampingFraction: 0.78), value: configuration.isPressed)
    }
}

private struct TempoNavBarView: View {
    @ObservedObject var model: TempoNavModel
    @Namespace private var navGlass
    @Namespace private var activeTabNS
    @State private var hoveredId: Int32?

    var body: some View {
        Group {
            if #available(macOS 26.0, *) {
                GlassEffectContainer(spacing: 8) {
                    pillRow
                }
                .frame(height: 36)
                .glassEffect(.regular.interactive(), in: .capsule)
            } else {
                pillRow
                    .frame(height: 36)
                    .background(.ultraThinMaterial, in: Capsule())
                    .overlay(
                        Capsule()
                            .strokeBorder(
                                Color.primary.opacity(model.isDark ? 0.16 : 0.10),
                                lineWidth: 0.75
                            )
                    )
            }
        }
        .padding(.vertical, 8)
        .frame(height: 52)
        .environment(\.colorScheme, model.isDark ? .dark : .light)
    }

    private var pillRow: some View {
        HStack(spacing: 2) {
            ForEach(tempoDestinations) { dest in
                let isSelected = model.activeScreen == dest.id
                let isHovered = hoveredId == dest.id
                Button {
                    model.select(dest.id)
                } label: {
                    pillLabel(for: dest, isSelected: isSelected, isHovered: isHovered)
                }
                .buttonStyle(TempoPillButtonStyle())
                .accessibilityLabel(dest.title)
                .onHover { isHovering in
                    if isHovering {
                        hoveredId = dest.id
                    } else if hoveredId == dest.id {
                        hoveredId = nil
                    }
                }
            }
        }
        .padding(.horizontal, 5)
        .padding(.vertical, 4)
        .animation(.spring(response: 0.28, dampingFraction: 0.82), value: model.activeScreen)
        .animation(.easeOut(duration: 0.14), value: hoveredId)
    }

    @ViewBuilder
    private func pillLabel(for dest: TempoNavDestination, isSelected: Bool, isHovered: Bool) -> some View {
        let base = HStack(spacing: 5) {
            Image(systemName: dest.symbol)
                .font(.system(size: 12, weight: .medium))
            Text(dest.title)
                .font(.system(size: 12.5, weight: isSelected ? .semibold : .medium))
                .lineLimit(1)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .foregroundStyle(isSelected ? Color.primary : (isHovered ? Color.primary.opacity(0.85) : Color.secondary))
        .background {
            if isSelected {
                Capsule()
                    .fill(Color.white.opacity(model.isDark ? 0.20 : 0.90))
                    .overlay(
                        Capsule()
                            .strokeBorder(
                                Color.primary.opacity(model.isDark ? 0.18 : 0.08),
                                lineWidth: 1
                            )
                    )
                    .shadow(
                        color: Color.black.opacity(model.isDark ? 0.25 : 0.10),
                        radius: 2,
                        x: 0,
                        y: 1
                    )
                    .matchedGeometryEffect(id: "activeTab", in: activeTabNS)
            } else if isHovered {
                Capsule()
                    .fill(Color.primary.opacity(0.08))
            }
        }
        .contentShape(Capsule())

        if #available(macOS 26.0, *) {
            base.glassEffectID(dest.id, in: navGlass)
        } else {
            base
        }
    }
}

@MainActor
private final class WindowBridgeState {
    weak var window: NSWindow?
    let model: TempoNavModel
    let backdropView: NSView
    let hostingView: NSHostingView<TempoNavBarView>
    var closeObserver: NSObjectProtocol?

    init(
        window: NSWindow,
        model: TempoNavModel,
        backdropView: NSView,
        hostingView: NSHostingView<TempoNavBarView>,
        closeObserver: NSObjectProtocol?
    ) {
        self.window = window
        self.model = model
        self.backdropView = backdropView
        self.hostingView = hostingView
        self.closeObserver = closeObserver
    }
}

@MainActor
private var attachedWindows: [ObjectIdentifier: WindowBridgeState] = [:]

@MainActor
private func makeBackdropView(frame: NSRect) -> NSView {
    let visual = NSVisualEffectView(frame: frame)
    visual.material = .windowBackground
    visual.blendingMode = .behindWindow
    visual.state = .followsWindowActiveState
    visual.autoresizingMask = [.width, .height]
    return visual
}

@MainActor
private func configureWindow(_ nsWindow: NSWindow, isDark: Bool) {
    nsWindow.titleVisibility = .hidden
    nsWindow.titlebarAppearsTransparent = true
    nsWindow.isMovableByWindowBackground = false
    nsWindow.appearance = NSAppearance(named: isDark ? .darkAqua : .aqua)
}

@MainActor
private func attachOnMain(
    nsViewPtr: UnsafeMutableRawPointer,
    isDark: Bool,
    activeScreen: Int32,
    ctx: UnsafeMutableRawPointer?,
    navCallback: (@convention(c) (UnsafeMutableRawPointer?, Int32) -> Void)?,
    cleanupCallback: (@convention(c) (UnsafeMutableRawPointer?) -> Void)?
) {
    let nsView = Unmanaged<NSView>.fromOpaque(nsViewPtr).takeUnretainedValue()
    guard let nsWindow = nsView.window, let contentView = nsWindow.contentView else {
        cleanupCallback?(ctx)
        return
    }

    let key = ObjectIdentifier(nsWindow)
    if let existing = attachedWindows[key] {
        configureWindow(nsWindow, isDark: isDark)
        existing.model.isDark = isDark
        existing.model.activeScreen = activeScreen
        if let oldCtx = existing.model.ctx, oldCtx != ctx {
            existing.model.cleanupCallback?(oldCtx)
        }
        existing.model.ctx = ctx
        existing.model.navCallback = navCallback
        existing.model.cleanupCallback = cleanupCallback
        return
    }

    configureWindow(nsWindow, isDark: isDark)

    let backdrop = makeBackdropView(frame: contentView.bounds)
    contentView.addSubview(backdrop, positioned: .below, relativeTo: nsView)

    let model = TempoNavModel(
        activeScreen: activeScreen,
        isDark: isDark,
        ctx: ctx,
        navCallback: navCallback,
        cleanupCallback: cleanupCallback
    )
    let hostingView = NSHostingView(rootView: TempoNavBarView(model: model))
    hostingView.translatesAutoresizingMaskIntoConstraints = false
    hostingView.clipsToBounds = false
    hostingView.wantsLayer = true
    hostingView.layer?.masksToBounds = false
    hostingView.layer?.backgroundColor = NSColor.clear.cgColor

    contentView.addSubview(hostingView, positioned: .above, relativeTo: nsView)

    let centerConstraint = hostingView.centerXAnchor.constraint(equalTo: contentView.centerXAnchor)
    centerConstraint.priority = .defaultHigh

    NSLayoutConstraint.activate([
        hostingView.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 0),
        hostingView.heightAnchor.constraint(equalToConstant: 52),
        centerConstraint,
        hostingView.leadingAnchor.constraint(greaterThanOrEqualTo: contentView.leadingAnchor, constant: 78),
        hostingView.trailingAnchor.constraint(lessThanOrEqualTo: contentView.trailingAnchor, constant: -16),
    ])

    let observer = NotificationCenter.default.addObserver(
        forName: NSWindow.willCloseNotification,
        object: nsWindow,
        queue: .main
    ) { _ in
        MainActor.assumeIsolated {
            if let state = attachedWindows.removeValue(forKey: key) {
                if let obs = state.closeObserver {
                    NotificationCenter.default.removeObserver(obs)
                    state.closeObserver = nil
                }
                state.backdropView.removeFromSuperview()
                state.hostingView.removeFromSuperview()
                if let ptr = state.model.ctx {
                    state.model.cleanupCallback?(ptr)
                    state.model.ctx = nil
                }
            }
        }
    }

    attachedWindows[key] = WindowBridgeState(
        window: nsWindow,
        model: model,
        backdropView: backdrop,
        hostingView: hostingView,
        closeObserver: observer
    )
}

@MainActor
private func updateOnMain(
    nsViewPtr: UnsafeMutableRawPointer,
    isDark: Bool,
    activeScreen: Int32
) {
    let nsView = Unmanaged<NSView>.fromOpaque(nsViewPtr).takeUnretainedValue()
    guard let nsWindow = nsView.window else {
        return
    }

    configureWindow(nsWindow, isDark: isDark)
    let key = ObjectIdentifier(nsWindow)
    if let existing = attachedWindows[key] {
        existing.model.isDark = isDark
        existing.model.activeScreen = activeScreen
    }
}

@_cdecl("tempo_mac_attach_window")
public func tempo_mac_attach_window(
    nsViewPtr: UnsafeMutableRawPointer,
    isDark: Bool,
    activeScreen: Int32,
    ctx: UnsafeMutableRawPointer?,
    navCallback: (@convention(c) (UnsafeMutableRawPointer?, Int32) -> Void)?,
    cleanupCallback: (@convention(c) (UnsafeMutableRawPointer?) -> Void)?
) {
    if Thread.isMainThread {
        MainActor.assumeIsolated {
            attachOnMain(
                nsViewPtr: nsViewPtr,
                isDark: isDark,
                activeScreen: activeScreen,
                ctx: ctx,
                navCallback: navCallback,
                cleanupCallback: cleanupCallback
            )
        }
    } else {
        let addr = UInt(bitPattern: nsViewPtr)
        let ctxAddr = ctx.map { UInt(bitPattern: $0) }
        DispatchQueue.main.async {
            guard let viewPtr = UnsafeMutableRawPointer(bitPattern: addr) else {
                let ctxPtr = ctxAddr.flatMap { UnsafeMutableRawPointer(bitPattern: $0) }
                cleanupCallback?(ctxPtr)
                return
            }
            let ctxPtr = ctxAddr.flatMap { UnsafeMutableRawPointer(bitPattern: $0) }
            MainActor.assumeIsolated {
                attachOnMain(
                    nsViewPtr: viewPtr,
                    isDark: isDark,
                    activeScreen: activeScreen,
                    ctx: ctxPtr,
                    navCallback: navCallback,
                    cleanupCallback: cleanupCallback
                )
            }
        }
    }
}

@_cdecl("tempo_mac_update_window")
public func tempo_mac_update_window(
    nsViewPtr: UnsafeMutableRawPointer,
    isDark: Bool,
    activeScreen: Int32
) {
    if Thread.isMainThread {
        MainActor.assumeIsolated {
            updateOnMain(nsViewPtr: nsViewPtr, isDark: isDark, activeScreen: activeScreen)
        }
    } else {
        let addr = UInt(bitPattern: nsViewPtr)
        DispatchQueue.main.async {
            guard let viewPtr = UnsafeMutableRawPointer(bitPattern: addr) else { return }
            MainActor.assumeIsolated {
                updateOnMain(nsViewPtr: viewPtr, isDark: isDark, activeScreen: activeScreen)
            }
        }
    }
}

@_cdecl("tempo_mac_haptic_alignment")
public func tempo_mac_haptic_alignment() {
    if Thread.isMainThread {
        NSHapticFeedbackManager.defaultPerformer.perform(.alignment, performanceTime: .now)
    } else {
        DispatchQueue.main.async {
            NSHapticFeedbackManager.defaultPerformer.perform(.alignment, performanceTime: .now)
        }
    }
}
