use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
use std::thread::{self, JoinHandle, Thread};
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use tempo_review::mcp::{DEFAULT_MCP_PORT, handle_json_rpc};
use tempo_review::study::StudySession;

use crate::worker::WorkerHandle;

const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(15);
const HEALTH_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McpServerStatus {
    Stopped,
    Running(u16),
    Error(String),
}

pub fn resolve_mcp_port(pref_port: Option<u16>) -> u16 {
    if let Some(raw) = std::env::var_os("TEMPO_MCP_PORT")
        && let Ok(parsed) = raw.to_string_lossy().trim().parse::<u16>()
        && parsed > 0
    {
        return parsed;
    }
    pref_port.filter(|&p| p > 0).unwrap_or(DEFAULT_MCP_PORT)
}

pub fn mcp_endpoint_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}/mcp")
}

pub fn mcp_config_json(port: u16) -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "mcpServers": {
            "tempo": {
                "url": mcp_endpoint_url(port),
            }
        }
    }))
    .unwrap_or_else(|_| {
        format!(
            "{{\"mcpServers\":{{\"tempo\":{{\"url\":\"{}\"}}}}}}",
            mcp_endpoint_url(port)
        )
    })
}

pub struct McpServer {
    port: u16,
    status: McpServerStatus,
    shutdown: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl McpServer {
    pub fn start(port: u16, worker: WorkerHandle) -> Self {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let listener = match TcpListener::bind(addr) {
            Ok(listener) => listener,
            Err(error) => {
                return Self {
                    port,
                    status: McpServerStatus::Error(format!("Port {port} unavailable: {error}")),
                    shutdown: Arc::new(AtomicBool::new(true)),
                    thread: None,
                };
            }
        };
        let actual_port = listener.local_addr().map(|a| a.port()).unwrap_or(port);

        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_shutdown = shutdown.clone();
        let thread = thread::Builder::new()
            .name("tempo-mcp-http".into())
            .spawn(move || serve_loop(listener, actual_port, worker, thread_shutdown))
            .ok();

        let status = if thread.is_some() {
            McpServerStatus::Running(actual_port)
        } else {
            McpServerStatus::Error("Failed to spawn MCP server thread.".into())
        };

        Self {
            port: actual_port,
            status,
            shutdown,
            thread,
        }
    }

    pub fn status(&self) -> &McpServerStatus {
        &self.status
    }

    pub fn stop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(handle) = self.thread.take() {
            let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
            let _ = TcpStream::connect_timeout(&addr, Duration::from_millis(200));
            let _ = handle.join();
        }
        self.status = McpServerStatus::Stopped;
    }
}

impl Drop for McpServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn serve_loop(
    listener: TcpListener,
    port: u16,
    worker: WorkerHandle,
    shutdown: Arc<AtomicBool>,
) {
    for stream in listener.incoming() {
        if shutdown.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = stream else {
            continue;
        };
        if shutdown.load(Ordering::SeqCst) {
            let _ = stream.shutdown(Shutdown::Both);
            break;
        }
        let worker = worker.clone();
        let _ = thread::Builder::new()
            .name("tempo-mcp-conn".into())
            .spawn(move || {
                let _ = handle_connection(stream, port, &worker);
            });
    }
}

struct HttpRequest {
    method: String,
    path: String,
    session_id: Option<String>,
    body: Vec<u8>,
}

fn handle_connection(mut stream: TcpStream, port: u16, worker: &WorkerHandle) -> Result<()> {
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;

    let req = match read_http_request(&mut stream) {
        Ok(Some(req)) => req,
        Ok(None) => return Ok(()),
        Err(err) => {
            write_http_response(
                &mut stream,
                400,
                "Bad Request",
                "application/json",
                None,
                serde_json::json!({ "error": format!("{err:#}") })
                    .to_string()
                    .as_bytes(),
            )?;
            return Ok(());
        }
    };

    let path = req.path.split('?').next().unwrap_or(&req.path);
    match (req.method.as_str(), path) {
        ("OPTIONS", "/mcp" | "/health") => {
            write_http_response(&mut stream, 204, "No Content", "text/plain", None, b"")?;
        }
        ("GET", "/health") => {
            let payload = serde_json::json!({
                "status": "ok",
                "server": "tempo-anki",
                "mcp_url": mcp_endpoint_url(port),
            })
            .to_string();
            write_http_response(
                &mut stream,
                200,
                "OK",
                "application/json",
                None,
                payload.as_bytes(),
            )?;
        }
        ("POST", "/mcp") => {
            let body_str = match std::str::from_utf8(&req.body) {
                Ok(s) => s.to_owned(),
                Err(_) => {
                    let err_json = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": null,
                        "error": { "code": -32700, "message": "Request body must be valid UTF-8." }
                    })
                    .to_string();
                    write_http_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        "application/json",
                        req.session_id.as_deref(),
                        err_json.as_bytes(),
                    )?;
                    return Ok(());
                }
            };

            let rx = worker.mcp_request(body_str);
            let session_id = req.session_id.as_deref().or(Some("tempo-desktop"));
            match block_on_future(rx) {
                Ok(outcome) => {
                    if let Some(response_json) = outcome.response_json {
                        write_http_response(
                            &mut stream,
                            200,
                            "OK",
                            "application/json",
                            session_id,
                            response_json.as_bytes(),
                        )?;
                    } else {
                        write_http_response(
                            &mut stream,
                            202,
                            "Accepted",
                            "application/json",
                            session_id,
                            b"",
                        )?;
                    }
                }
                Err(_) => {
                    let err_json = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": null,
                        "error": { "code": -32603, "message": "Collection worker stopped." }
                    })
                    .to_string();
                    write_http_response(
                        &mut stream,
                        500,
                        "Internal Server Error",
                        "application/json",
                        session_id,
                        err_json.as_bytes(),
                    )?;
                }
            }
        }
        (_, "/mcp" | "/health") => {
            write_http_response(
                &mut stream,
                405,
                "Method Not Allowed",
                "application/json",
                None,
                br#"{"error":"Method not allowed"}"#,
            )?;
        }
        _ => {
            write_http_response(
                &mut stream,
                404,
                "Not Found",
                "application/json",
                None,
                br#"{"error":"Not found"}"#,
            )?;
        }
    }

    Ok(())
}

fn read_http_request(stream: &mut TcpStream) -> Result<Option<HttpRequest>> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    let n = reader.read_line(&mut request_line)?;
    if n == 0 {
        return Ok(None);
    }
    let request_line = request_line.trim_end_matches(['\r', '\n']);
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .context("Missing HTTP method")?
        .to_ascii_uppercase();
    let path = parts.next().context("Missing HTTP target")?.to_owned();

    let mut content_length: Option<usize> = None;
    let mut chunked = false;
    let mut session_id: Option<String> = None;

    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line)?;
        if read == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, value)) = trimmed.split_once(':') {
            let name_lower = name.trim().to_ascii_lowercase();
            let value = value.trim();
            match name_lower.as_str() {
                "content-length" => {
                    let len = value
                        .parse::<usize>()
                        .context("Invalid Content-Length header")?;
                    if len > MAX_BODY_BYTES {
                        bail!("Request body exceeds {MAX_BODY_BYTES} bytes");
                    }
                    content_length = Some(len);
                }
                "transfer-encoding" => {
                    if value.to_ascii_lowercase().contains("chunked") {
                        chunked = true;
                    }
                }
                "mcp-session-id" => {
                    if !value.is_empty() {
                        session_id = Some(value.to_owned());
                    }
                }
                _ => {}
            }
        }
    }

    let body = if chunked {
        read_chunked_body(&mut reader)?
    } else if let Some(len) = content_length {
        let mut buf = vec![0u8; len];
        reader.read_exact(&mut buf)?;
        buf
    } else {
        Vec::new()
    };

    Ok(Some(HttpRequest {
        method,
        path,
        session_id,
        body,
    }))
}

fn read_chunked_body<R: BufRead>(reader: &mut R) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let mut size_line = String::new();
        reader.read_line(&mut size_line)?;
        let hex = size_line
            .trim()
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size = usize::from_str_radix(hex, 16).context("Invalid chunk size")?;
        if size == 0 {
            let mut trailer = String::new();
            let _ = reader.read_line(&mut trailer);
            break;
        }
        if out.len().saturating_add(size) > MAX_BODY_BYTES {
            bail!("Chunked body exceeds {MAX_BODY_BYTES} bytes");
        }
        let mut chunk = vec![0u8; size];
        reader.read_exact(&mut chunk)?;
        out.extend_from_slice(&chunk);
        let mut crlf = [0u8; 2];
        reader.read_exact(&mut crlf)?;
    }
    Ok(out)
}

fn write_http_response(
    stream: &mut TcpStream,
    status_code: u16,
    reason: &str,
    content_type: &str,
    session_id: Option<&str>,
    body: &[u8],
) -> Result<()> {
    let mut header = format!(
        "HTTP/1.1 {status_code} {reason}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n\
         Access-Control-Allow-Headers: Content-Type, Mcp-Session-Id, Accept\r\n\
         Connection: close\r\n",
        body.len()
    );
    if let Some(id) = session_id {
        header.push_str(&format!("Mcp-Session-Id: {id}\r\n"));
    }
    header.push_str("\r\n");
    stream.write_all(header.as_bytes())?;
    if !body.is_empty() {
        stream.write_all(body)?;
    }
    stream.flush()?;
    Ok(())
}

fn block_on_future<F: std::future::Future>(fut: F) -> F::Output {
    fn clone_waker(ptr: *const ()) -> RawWaker {
        let thread = unsafe { Arc::from_raw(ptr as *const Thread) };
        let cloned = thread.clone();
        std::mem::forget(thread);
        RawWaker::new(Arc::into_raw(cloned) as *const (), &VTABLE)
    }
    fn wake_waker(ptr: *const ()) {
        let thread = unsafe { Arc::from_raw(ptr as *const Thread) };
        thread.unpark();
    }
    fn wake_by_ref_waker(ptr: *const ()) {
        let thread = unsafe { &*(ptr as *const Thread) };
        thread.unpark();
    }
    fn drop_waker(ptr: *const ()) {
        unsafe { drop(Arc::from_raw(ptr as *const Thread)) };
    }
    static VTABLE: RawWakerVTable =
        RawWakerVTable::new(clone_waker, wake_waker, wake_by_ref_waker, drop_waker);

    let thread = Arc::new(thread::current());
    let raw = RawWaker::new(Arc::into_raw(thread) as *const (), &VTABLE);
    let waker = unsafe { Waker::from_raw(raw) };
    let mut cx = Context::from_waker(&waker);
    let mut fut = std::pin::pin!(fut);
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(val) => return val,
            Poll::Pending => thread::park(),
        }
    }
}

pub fn check_health(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, HEALTH_TIMEOUT) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(HEALTH_TIMEOUT));
    let _ = stream.set_write_timeout(Some(HEALTH_TIMEOUT));
    let req = format!(
        "GET /health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut resp = String::new();
    if stream.read_to_string(&mut resp).is_err() {
        return false;
    }
    resp.starts_with("HTTP/1.1 200") && resp.contains("tempo-anki")
}

pub fn proxy_mcp_request(port: u16, json_rpc: &str) -> Result<Option<String>> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
        .with_context(|| format!("Failed to connect to Tempo MCP server on port {port}"))?;
    stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;

    let req = format!(
        "POST /mcp HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n{}",
        json_rpc.len(),
        json_rpc
    );
    stream.write_all(req.as_bytes())?;
    stream.flush()?;

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line)?;
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .context("Invalid HTTP response from Tempo MCP server")?;

    let mut content_length: Option<usize> = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, val)) = trimmed.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            content_length = val.trim().parse::<usize>().ok();
        }
    }

    let body = if let Some(len) = content_length {
        let mut buf = vec![0u8; len];
        reader.read_exact(&mut buf)?;
        String::from_utf8(buf)?
    } else {
        let mut buf = String::new();
        reader.read_to_string(&mut buf)?;
        buf
    };

    match status_code {
        200 => Ok((!body.trim().is_empty()).then_some(body)),
        202 => Ok(None),
        _ => bail!("Tempo MCP server returned HTTP {status_code}: {body}"),
    }
}

pub fn run_stdio_mcp(port: u16, collection_path: PathBuf) -> Result<()> {
    let use_proxy = check_health(port);
    let mut session = if use_proxy {
        None
    } else {
        Some(StudySession::open(&collection_path, true, false)?)
    };

    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();

    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let response = if let Some(study) = session.as_mut() {
            handle_json_rpc(Some(study), trimmed).response_json
        } else {
            match proxy_mcp_request(port, trimmed) {
                Ok(resp) => resp,
                Err(err) => {
                    let id = serde_json::from_str::<serde_json::Value>(trimmed)
                        .ok()
                        .and_then(|v| v.get("id").cloned());
                    id.map(|id| {
                        serde_json::json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": {
                                "code": -32603,
                                "message": format!("{err:#}")
                            }
                        })
                        .to_string()
                    })
                }
            }
        };

        if let Some(resp) = response {
            writeln!(out, "{resp}")?;
            out.flush()?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::Worker;

    #[test]
    fn mcp_config_and_endpoint_format() {
        assert_eq!(mcp_endpoint_url(17325), "http://127.0.0.1:17325/mcp");
        let cfg: serde_json::Value = serde_json::from_str(&mcp_config_json(17325)).unwrap();
        assert_eq!(cfg["mcpServers"]["tempo"]["url"], "http://127.0.0.1:17325/mcp");
    }

    #[test]
    fn http_server_health_and_mcp_initialize() {
        let worker = Worker::start().unwrap();
        let mut server = McpServer::start(0, worker.handle());
        let port = match server.status() {
            McpServerStatus::Running(p) => *p,
            other => panic!("expected running server, got {other:?}"),
        };

        assert!(check_health(port));

        let init_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1.0" }
            }
        })
        .to_string();
        let resp = proxy_mcp_request(port, &init_req).unwrap().unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&resp).unwrap();
        assert_eq!(parsed["id"], 1);
        assert!(parsed["result"]["serverInfo"]["name"].is_string());

        let notif = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        })
        .to_string();
        assert_eq!(proxy_mcp_request(port, &notif).unwrap(), None);

        server.stop();
        assert_eq!(server.status(), &McpServerStatus::Stopped);
        assert!(!check_health(port));
    }
}
