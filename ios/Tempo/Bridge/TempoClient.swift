import Foundation
import TempoFFI

enum TempoError: LocalizedError {
    case sessionUnavailable
    case encodingFailed(String)
    case decodingFailed(String)
    case ffi(String)

    var errorDescription: String? {
        switch self {
        case .sessionUnavailable:
            return "Rust FFI session handle is unavailable."
        case .encodingFailed(let detail):
            return "Failed to encode FFI request: \(detail)"
        case .decodingFailed(let detail):
            return "Failed to decode FFI response: \(detail)"
        case .ffi(let message):
            return message
        }
    }
}

/// Thread-safe Swift wrapper around the Rust `TempoSessionHandle` opaque C pointer.
final class TempoClient: @unchecked Sendable {
    private let handleLock = NSLock()
    private var handle: OpaquePointer?

    private let encoder: JSONEncoder = {
        let encoder = JSONEncoder()
        return encoder
    }()

    private let decoder: JSONDecoder = {
        let decoder = JSONDecoder()
        return decoder
    }()

    init() throws {
        guard let ptr = tempo_session_create() else {
            throw TempoError.sessionUnavailable
        }
        self.handle = ptr
    }

    deinit {
        handleLock.lock()
        let ptr = handle
        handle = nil
        handleLock.unlock()
        if let ptr {
            tempo_session_destroy(ptr)
        }
    }

    /// Calls `tempo_session_call` synchronously. Invoke off the main thread for UI responsiveness.
    func call<Response: Decodable>(_ request: FfiRequest, as type: Response.Type = Response.self) throws -> Response {
        let data: Data
        do {
            data = try encoder.encode(request)
        } catch {
            throw TempoError.encodingFailed(error.localizedDescription)
        }

        guard let jsonString = String(data: data, encoding: .utf8) else {
            throw TempoError.encodingFailed("Non-UTF8 request payload")
        }

        handleLock.lock()
        let ptr = handle
        handleLock.unlock()

        guard let ptr else {
            throw TempoError.sessionUnavailable
        }

        let rawResponse: UnsafeMutablePointer<CChar>? = jsonString.withCString { cStr in
            tempo_session_call(ptr, cStr)
        }

        guard let rawResponse else {
            throw TempoError.ffi("Null response returned from tempo_session_call")
        }
        defer { tempo_string_free(rawResponse) }

        let responseData = Data(String(cString: rawResponse).utf8)
        let envelope: FfiResponse<Response>
        do {
            envelope = try decoder.decode(FfiResponse<Response>.self, from: responseData)
        } catch {
            let preview = String(data: responseData.prefix(400), encoding: .utf8) ?? "<binary>"
            throw TempoError.decodingFailed("\(error.localizedDescription) — payload: \(preview)")
        }

        switch envelope {
        case .ok(let value):
            return value
        case .err(let message):
            throw TempoError.ffi(message)
        }
    }

    func callVoid(_ request: FfiRequest) throws {
        let _: EmptyResult = try call(request, as: EmptyResult.self)
    }

    // MARK: - Static Web Assets (owned by Rust static memory; never freed)

    static func webAsset(path: String) -> Data? {
        var length: Int = 0
        guard let ptr = path.withCString({ tempo_web_asset($0, &length) }), length > 0 else {
            return nil
        }
        return Data(bytes: ptr, count: length)
    }

    static func baseWebCSS() -> String {
        guard let ptr = tempo_base_web_css() else { return "" }
        return String(cString: ptr)
    }

    static func cardRuntimeJS() -> String {
        guard let ptr = tempo_card_runtime_js() else { return "" }
        return String(cString: ptr)
    }
}
