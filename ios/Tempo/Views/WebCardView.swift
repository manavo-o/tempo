import SwiftUI
import UniformTypeIdentifiers
import WebKit

/// WKWebView fallback renderer for cards requiring JS, MathJax, typed answers, hints, or image occlusion.
struct WebCardView: UIViewRepresentable {
    let payload: CardPayloadDTO?
    let mediaDirectory: URL
    let dark: Bool
    let onRevealAnswer: (String?) -> Void
    let onPlaySound: (String) -> Void
    let onReadTypedAnswerReady: ((@escaping (@escaping (String) -> Void) -> Void) -> Void)?

    func makeCoordinator() -> Coordinator {
        Coordinator(
            mediaDirectory: mediaDirectory,
            onRevealAnswer: onRevealAnswer,
            onPlaySound: onPlaySound
        )
    }

    func makeUIView(context: Context) -> WKWebView {
        let config = WKWebViewConfiguration()
        config.setURLSchemeHandler(context.coordinator, forURLScheme: "tempo-card")
        config.userContentController.add(context.coordinator, name: "tempo")

        let bridgeScript = WKUserScript(
            source: """
            window.pycmd = function(cmd) {
                if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.tempo) {
                    window.webkit.messageHandlers.tempo.postMessage(String(cmd));
                }
            };
            window.tempoPlayAudio = function(file) { window.pycmd('play:' + file); };
            window.tempoPlayTts = function(text, lang, speed) { window.pycmd('tts:' + JSON.stringify({text:text,lang:lang,speed:speed})); };
            """,
            injectionTime: .atDocumentStart,
            forMainFrameOnly: true
        )
        config.userContentController.addUserScript(bridgeScript)

        let webView = WKWebView(frame: .zero, configuration: config)
        webView.isOpaque = false
        webView.backgroundColor = .clear
        webView.scrollView.backgroundColor = .clear
        webView.navigationDelegate = context.coordinator
        context.coordinator.webView = webView

        if let onReadTypedAnswerReady {
            let coordinator = context.coordinator
            onReadTypedAnswerReady { completion in
                coordinator.readTypedAnswer(completion: completion)
            }
        }

        if let shellURL = URL(string: "tempo-card://review/.tempo-shell") {
            webView.load(URLRequest(url: shellURL))
        }
        return webView
    }

    func updateUIView(_ webView: WKWebView, context: Context) {
        context.coordinator.mediaDirectory = mediaDirectory
        context.coordinator.onRevealAnswer = onRevealAnswer
        context.coordinator.onPlaySound = onPlaySound
        context.coordinator.update(payload: payload)
    }

    final class Coordinator: NSObject, WKURLSchemeHandler, WKScriptMessageHandler, WKNavigationDelegate {
        var mediaDirectory: URL
        var onRevealAnswer: (String?) -> Void
        var onPlaySound: (String) -> Void
        weak var webView: WKWebView?

        private var shellLoaded = false
        private var pendingPayload: CardPayloadDTO?
        private var lastRenderedPayload: CardPayloadDTO?

        init(
            mediaDirectory: URL,
            onRevealAnswer: @escaping (String?) -> Void,
            onPlaySound: @escaping (String) -> Void
        ) {
            self.mediaDirectory = mediaDirectory
            self.onRevealAnswer = onRevealAnswer
            self.onPlaySound = onPlaySound
        }

        func update(payload: CardPayloadDTO?) {
            pendingPayload = payload
            guard shellLoaded else { return }
            applyPayloadIfNeeded()
        }

        func readTypedAnswer(completion: @escaping (String) -> Void) {
            guard let webView else {
                completion("")
                return
            }
            webView.evaluateJavaScript("document.getElementById('typeans')?.value?.slice(0, 4096) ?? ''") { result, _ in
                completion(result as? String ?? "")
            }
        }

        private func applyPayloadIfNeeded() {
            guard let webView else { return }
            guard let payload = pendingPayload else {
                if lastRenderedPayload != nil {
                    lastRenderedPayload = nil
                    webView.evaluateJavaScript("if (window.__tempoClear) window.__tempoClear();", completionHandler: nil)
                }
                return
            }
            if payload == lastRenderedPayload { return }
            lastRenderedPayload = payload

            let jsonObj: [String: Any] = [
                "htmlClass": payload.dark ? "ios nightMode night_mode" : "ios",
                "bodyClass": "card card\(payload.templateNumber)" + (payload.dark ? " nightMode night_mode" : ""),
                "side": payload.side,
                "css": payload.css,
                "html": payload.html,
                "dark": payload.dark,
                "hasMath": payload.needsMathjax,
                "hasImageOcclusion": payload.needsImageOcclusion,
            ]
            guard let data = try? JSONSerialization.data(withJSONObject: jsonObj),
                  let jsonStr = String(data: data, encoding: .utf8)
            else { return }

            webView.evaluateJavaScript("if (window.__tempoUpdate) window.__tempoUpdate(\(jsonStr));", completionHandler: nil)
        }

        // MARK: - WKNavigationDelegate

        func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
            shellLoaded = true
            applyPayloadIfNeeded()
        }

        // MARK: - WKScriptMessageHandler

        func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
            guard let body = message.body as? String else { return }
            if body == "ans" {
                readTypedAnswer { [weak self] typed in
                    self?.onRevealAnswer(typed)
                }
            } else if body.hasPrefix("play:") {
                let filename = String(body.dropFirst(5))
                onPlaySound(filename)
            }
        }

        // MARK: - WKURLSchemeHandler

        func webView(_ webView: WKWebView, start urlSchemeTask: WKURLSchemeTask) {
            guard let url = urlSchemeTask.request.url else {
                urlSchemeTask.didFailWithError(URLError(.badURL))
                return
            }
            let path = url.path

            if path == "/.tempo-shell" {
                let html = buildShellHTML()
                respond(task: urlSchemeTask, url: url, data: Data(html.utf8), mimeType: "text/html; charset=utf-8")
                return
            }

            if let assetData = TempoClient.webAsset(path: path) {
                respond(task: urlSchemeTask, url: url, data: assetData, mimeType: "application/javascript; charset=utf-8")
                return
            }

            let relative = path.hasPrefix("/") ? String(path.dropFirst()) : path
            let decoded = relative.removingPercentEncoding ?? relative
            let base = mediaDirectory.standardizedFileURL
            let candidate = base.appendingPathComponent(decoded).standardizedFileURL

            guard candidate.path.hasPrefix(base.path),
                  let fileData = try? Data(contentsOf: candidate)
            else {
                let response = HTTPURLResponse(url: url, statusCode: 404, httpVersion: "HTTP/1.1", headerFields: nil)!
                urlSchemeTask.didReceive(response)
                urlSchemeTask.didFinish()
                return
            }

            let mime = UTType(filenameExtension: candidate.pathExtension)?.preferredMIMEType ?? "application/octet-stream"
            respond(task: urlSchemeTask, url: url, data: fileData, mimeType: mime)
        }

        func webView(_ webView: WKWebView, stop urlSchemeTask: WKURLSchemeTask) {}

        private func respond(task: WKURLSchemeTask, url: URL, data: Data, mimeType: String) {
            let headers = [
                "Content-Type": mimeType,
                "Content-Length": "\(data.count)",
                "Cache-Control": "no-store",
            ]
            let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: headers)!
            task.didReceive(response)
            task.didReceive(data)
            task.didFinish()
        }

        private func buildShellHTML() -> String {
            let baseCSS = TempoClient.baseWebCSS()
            let runtimeJS = TempoClient.cardRuntimeJS()
            return """
            <!doctype html>
            <html class="ios">
            <head>
            <meta charset="utf-8">
            <meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1">
            <style>\(baseCSS)</style>
            <style id="card-css"></style>
            <style>
            #image-occlusion-container { position:relative; display:inline-block; max-width:100%; }
            #image-occlusion-container img { display:block; height:auto; max-height:calc(100vh - 144px); }
            #image-occlusion-canvas { position:absolute; inset:0; width:100%; height:100%; pointer-events:none; }
            </style>
            </head>
            <body class="card" data-side="question">
            <div id="qa"></div>
            <script>\(runtimeJS)</script>
            <script>
            window.__tempoLoadScript = function(src) {
                if (document.querySelector('script[data-tempo-src="' + src + '"]')) return Promise.resolve();
                return new Promise(function(resolve, reject) {
                    var s = document.createElement('script');
                    s.src = src;
                    s.dataset.tempoSrc = src;
                    s.onload = resolve;
                    s.onerror = reject;
                    document.head.appendChild(s);
                });
            };
            window.__tempoUpdate = function(p) {
                document.documentElement.className = p.htmlClass || 'ios';
                document.body.className = p.bodyClass || 'card';
                document.body.dataset.side = p.side || 'question';
                var cssEl = document.getElementById('card-css');
                if (cssEl) cssEl.textContent = p.css || '';
                var qa = document.getElementById('qa');
                if (qa) qa.innerHTML = p.html || '';
                if (p.hasMath) {
                    window.__tempoLoadScript('/.tempo-mathjax.js').then(function() {
                        if (window.MathJax && window.MathJax.typesetPromise) {
                            window.MathJax.typesetPromise([qa]);
                        }
                    });
                }
                if (p.hasImageOcclusion) {
                    window.__tempoLoadScript('/.tempo-image-occlusion.js');
                }
            };
            window.__tempoClear = function() {
                var qa = document.getElementById('qa');
                if (qa) qa.innerHTML = '';
            };
            </script>
            </body>
            </html>
            """
        }
    }
}
