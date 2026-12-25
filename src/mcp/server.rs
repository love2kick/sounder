//! The MCP protocol side: the handler of `rmcp` and the two transports.
//!
//! [`SounderServer`] lists the tools, the resources and the prompts, and
//! sends each tool call to the controller thread (see [`super::Call`]). It
//! never touches the project itself.

use std::convert::Infallible;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use base64::Engine;
use bytes::Bytes;
use http_body_util::{BodyExt, Full, combinators::BoxBody};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, GetPromptRequestParams,
    GetPromptResponse, GetPromptResult, Implementation, ListPromptsResult, ListResourcesResult,
    ListToolsResult, PaginatedRequestParams, ProgressNotificationParam, Prompt, PromptMessage,
    ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, Resource,
    ResourceContents, Role, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use tokio::sync::oneshot;

use super::{Answer, Call, INSTRUCTIONS, tools};
use crate::project_io::ExportProgress;

/// The time after which the server closes a session without requests.
const SESSION_IDLE: Duration = Duration::from_secs(120);

/// The time between two progress messages of a long call.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

/// A function that wakes the controller thread after a new call, for
/// example a repaint of the window.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// The URI of the resource with the console commands.
const CONSOLE_HELP_URI: &str = "sounder://console-help";

/// The URI of the resource with the user guide.
const GUIDE_URI: &str = "sounder://user-guide";

/// The URI of the resource with the project as JSON.
const PROJECT_URI: &str = "sounder://project";

/// The URI of the resource with the tasks of the person (companion mode).
const TASKS_URI: &str = "sounder://tasks";

/// The user guide, for the guide resource.
const USER_GUIDE: &str = include_str!("../../docs/user-guide.md");

/// Give a guide without its pictures: an agent cannot open them. A picture is one
/// line, and the line after it is its caption in `*…*`.
fn without_pictures(guide: &str) -> String {
    let mut text = String::with_capacity(guide.len());
    let mut lines = guide.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        if !line.starts_with("![") {
            text.push_str(line);
            continue;
        }
        lines.next_if(|caption| caption.starts_with('*') && caption.trim_end().ends_with('*'));
        lines.next_if(|empty| empty.trim().is_empty());
    }
    text
}

/// The prompts: name, description and text.
const PROMPTS: [(&str, &str, &str); 3] = [
    (
        "make_drum_pattern",
        "Make a one-bar drum pattern on a new drum track.",
        "1. Call `project_info`.\n2. Call `track_add` with kind `midi` and instrument `drums`.\n\
         3. Call `clip_create` with `bar` 1 and `bars` 1.\n4. Call `notes_write` with a kick on \
         pitch 36 on beats 0, 1, 2 and 3, a snare on pitch 38 on beats 1 and 3, and closed hi-hats \
         on pitch 42 each half beat.\n5. Call `render` and check that the analysis shows 4 or more \
         transients and a tempo near the project tempo.",
    ),
    (
        "mix_check",
        "Render the song and tell what to change in the mix.",
        "1. Call `render`.\n2. Read the analysis: the peak must be below -1 dBFS, the loudness \
         about -14 LUFS for streaming, no clipped samples, no large DC offset.\n3. Compare the \
         frequency bands: much more than 40 % in the bass band or less than 5 % in the high bands \
         can sound dull.\n4. Tell the user what to change, and change it only if the user agrees.",
    ),
    (
        "explain_project",
        "Explain the project to the user.",
        "1. Call `project_info`.\n2. Tell the tempo, the time signature, the scale and the length.\n\
         3. For each track tell its instrument, its effects and its clips.\n4. Call `render` with \
         a short range and describe the level and the sound from the analysis.",
    ),
];

/// The MCP handler of Sounder.
#[derive(Clone)]
pub struct SounderServer {
    calls: Sender<Call>,
    waker: Waker,
}

impl SounderServer {
    /// Make a handler that sends the tool calls to `calls` and then calls `waker`.
    pub fn new(calls: Sender<Call>, waker: Waker) -> Self {
        Self { calls, waker }
    }

    /// Send a call to the controller thread and give the channel of the answer.
    fn send(
        &self,
        tool: &str,
        args: serde_json::Map<String, serde_json::Value>,
        client: Option<String>,
        progress: Arc<ExportProgress>,
    ) -> Result<oneshot::Receiver<Answer>, Answer> {
        let (reply, answer) = oneshot::channel();
        let call = Call {
            tool: tool.to_owned(),
            args,
            client,
            reply,
            progress,
        };
        if self.calls.send(call).is_err() {
            return Err(Answer::Error("Sounder stops.".into()));
        }
        (self.waker)();
        Ok(answer)
    }

    /// Send a call to the controller thread and wait for the answer.
    async fn call(
        &self,
        tool: &str,
        args: serde_json::Map<String, serde_json::Value>,
        client: Option<String>,
    ) -> Answer {
        match self.send(tool, args, client, Arc::default()) {
            Ok(answer) => answer.await.unwrap_or_else(|_| no_answer()),
            Err(answer) => answer,
        }
    }
}

/// The answer when the controller thread drops a call.
fn no_answer() -> Answer {
    Answer::Error("Sounder gave no answer.".into())
}

/// Wait for the answer of a call. While it waits, send a progress message
/// each [`PROGRESS_INTERVAL`] when the agent gave a progress token and the
/// progress changed, and cancel the work when the agent cancels the call.
async fn wait(
    mut answer: oneshot::Receiver<Answer>,
    progress: &ExportProgress,
    context: &RequestContext<RoleServer>,
) -> Answer {
    let token = context.meta.get_progress_token();
    let mut ticks = tokio::time::interval(PROGRESS_INTERVAL);
    let mut sent = 0.0;
    loop {
        tokio::select! {
            result = &mut answer => return result.unwrap_or_else(|_| no_answer()),
            () = context.ct.cancelled(), if !progress.cancelled() => progress.cancel(),
            _ = ticks.tick(), if token.is_some() => {
                let done = f64::from(progress.fraction());
                if done > sent && let Some(token) = &token {
                    sent = done;
                    let message = ProgressNotificationParam::new(token.clone(), done)
                        .with_total(1.0)
                        .with_message(format!("{:.0} % done", done * 100.0));
                    // A lost progress message changes nothing for the call.
                    let _ = context.peer.notify_progress(message).await;
                }
            }
        }
    }
}

/// Give the MCP result of an answer.
/// Each answer has the envelope of all tools (see [`super::envelope`]): the
/// answers of the window and of `task_next` get it here.
fn tool_result(tool: &str, answer: Answer) -> CallToolResult {
    match answer.in_envelope(tool, &[]) {
        Answer::Json(value) => {
            CallToolResult::success(vec![ContentBlock::text(super::envelope_text(&value))])
        }
        Answer::Image(png) => CallToolResult::success(vec![ContentBlock::image(
            base64::engine::general_purpose::STANDARD.encode(png),
            "image/png",
        )]),
        Answer::Pictures(value, pictures) => {
            let mut content = vec![ContentBlock::text(super::envelope_text(&value))];
            content.extend(pictures.into_iter().map(|png| {
                ContentBlock::image(
                    base64::engine::general_purpose::STANDARD.encode(png),
                    "image/png",
                )
            }));
            CallToolResult::success(content)
        }
        Answer::Error(message) => CallToolResult::error(vec![ContentBlock::text(message)]),
    }
}

impl ServerHandler for SounderServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .enable_prompts()
                .build(),
        )
        .with_server_info(Implementation::new("sounder", env!("CARGO_PKG_VERSION")))
        .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(tools::definitions()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let client = context.peer.peer_info().map(|info| {
            let client = &info.client_info;
            client.title.clone().unwrap_or_else(|| client.name.clone())
        });
        let progress = Arc::new(ExportProgress::default());
        let tool = request.name.to_string();
        let answer = match self.send(
            &request.name,
            request.arguments.unwrap_or_default(),
            client,
            Arc::clone(&progress),
        ) {
            Ok(answer) => wait(answer, &progress, &context).await,
            Err(answer) => answer,
        };
        Ok(tool_result(&tool, answer).into())
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        Ok(ListResourcesResult::with_all_items(vec![
            Resource::new(PROJECT_URI, "project")
                .with_description("The project as JSON, the same as the tool project_info.")
                .with_mime_type("application/json"),
            Resource::new(CONSOLE_HELP_URI, "console-help")
                .with_description("All console commands for the tool console.")
                .with_mime_type("text/plain"),
            Resource::new(GUIDE_URI, "user-guide")
                .with_description("The user guide of Sounder.")
                .with_mime_type("text/markdown"),
            Resource::new(TASKS_URI, "tasks")
                .with_description("The tasks that the person asked in the window (companion mode): text, level, scope, state, progress and report. Take the next one with the tool task_next.")
                .with_mime_type("application/json"),
        ]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let text = match request.uri.as_str() {
            CONSOLE_HELP_URI => crate::console::HELP.to_owned(),
            GUIDE_URI => without_pictures(USER_GUIDE),
            uri @ (PROJECT_URI | TASKS_URI) => match self
                .call(
                    if uri == TASKS_URI {
                        "task_list"
                    } else {
                        "project_info"
                    },
                    serde_json::Map::new(),
                    None,
                )
                .await
            {
                // The resource is the result of the tool, without the envelope.
                Answer::Json(value) => {
                    let value = match (super::is_envelope(&value), uri) {
                        (true, TASKS_URI) => value["result"]["tasks"].clone(),
                        (true, _) => value["result"].clone(),
                        (false, _) => value,
                    };
                    serde_json::to_string_pretty(&value).unwrap_or_default()
                }
                Answer::Error(message) => {
                    return Err(ErrorData::internal_error(message, None));
                }
                Answer::Image(_) | Answer::Pictures(..) => String::new(),
            },
            uri => {
                return Err(ErrorData::resource_not_found(
                    format!("No resource {uri}."),
                    None,
                ));
            }
        };
        Ok(ReadResourceResult::new(vec![ResourceContents::text(text, request.uri)]).into())
    }

    async fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, ErrorData> {
        Ok(ListPromptsResult::with_all_items(
            PROMPTS
                .iter()
                .map(|(name, description, _)| Prompt::new(*name, Some(*description), None))
                .collect(),
        ))
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, ErrorData> {
        let (_, description, text) = PROMPTS
            .iter()
            .find(|(name, ..)| *name == request.name)
            .ok_or_else(|| {
                ErrorData::invalid_params(format!("No prompt {}.", request.name), None)
            })?;
        Ok(
            GetPromptResult::new(vec![PromptMessage::new_text(Role::User, *text)])
                .with_description(*description)
                .into(),
        )
    }
}

/// Serve MCP on a reader and a writer (the standard input and output) until
/// the input ends. Blocks the calling thread.
///
/// # Errors
///
/// Gives a message if the runtime cannot start or the protocol start fails.
pub fn serve_stdio<R, W>(server: SounderServer, input: R, output: W) -> Result<(), String>
where
    R: tokio::io::AsyncRead + Send + Unpin + 'static,
    W: tokio::io::AsyncWrite + Send + Unpin + 'static,
{
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("Cannot start the MCP runtime: {e}"))?;
    runtime.block_on(async move {
        let running = server
            .serve((input, output))
            .await
            .map_err(|e| format!("The MCP start failed: {e}"))?;
        running
            .waiting()
            .await
            .map(|_| ())
            .map_err(|e| format!("The MCP server stopped: {e}"))
    })
}

/// The response type of the HTTP server.
type HttpResponse = Response<BoxBody<Bytes, Infallible>>;

/// A running Streamable HTTP server on `127.0.0.1`. Drop it to stop it.
pub struct HttpServer {
    port: u16,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl HttpServer {
    /// Start the server on `127.0.0.1:port` (`0` takes a free port). Each
    /// request must have the header `Authorization: Bearer <token>`.
    ///
    /// # Errors
    ///
    /// Gives a message if the port is in use or the token is empty.
    pub fn start(port: u16, token: &str, server: SounderServer) -> Result<Self, String> {
        if token.trim().len() < 16 {
            return Err("The token must have at least 16 characters.".into());
        }
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
            .map_err(|e| format!("Cannot use the port {port}: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("Cannot use the port {port}: {e}"))?;
        let expected = format!("Bearer {}", token.trim());
        let (stop, stopped) = oneshot::channel();
        let thread = thread::Builder::new()
            .name("sounder-mcp".into())
            .spawn(move || run_http(listener, expected, server, stopped))
            .map_err(|e| format!("Cannot start the MCP thread: {e}"))?;
        Ok(Self {
            port,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    /// The port of the server.
    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            // The thread is gone if the receiver is gone.
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            // A panic of the server thread is already in the log.
            let _ = thread.join();
        }
    }
}

/// Run the HTTP server until `stopped` fires.
fn run_http(
    listener: TcpListener,
    expected: String,
    server: SounderServer,
    mut stopped: oneshot::Receiver<()>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(%error, "Cannot start the MCP runtime");
            return;
        }
    };
    runtime.block_on(async move {
        let listener = match tokio::net::TcpListener::from_std(listener) {
            Ok(listener) => listener,
            Err(error) => {
                tracing::error!(%error, "Cannot use the MCP port");
                return;
            }
        };
        // The default config accepts only the loopback host names. Any
        // `Origin` header is refused: a web page cannot call the server.
        let config = StreamableHttpServerConfig::default().enforce_origin_validation();
        let cancel = config.cancellation_token.clone();
        // A client that does not end its session (no `DELETE`) leaves one
        // session for each `initialize`: the idle limit closes them.
        let mut sessions = LocalSessionManager::default();
        sessions.session_config.keep_alive = Some(SESSION_IDLE);
        let service =
            StreamableHttpService::new(move || Ok(server.clone()), Arc::new(sessions), config);
        let expected = Arc::new(expected);
        loop {
            let stream = tokio::select! {
                _ = &mut stopped => break,
                accepted = listener.accept() => match accepted {
                    Ok((stream, _)) => stream,
                    Err(error) => {
                        tracing::warn!(%error, "MCP connection failed");
                        continue;
                    }
                },
            };
            let service = service.clone();
            let expected = Arc::clone(&expected);
            tokio::spawn(async move {
                let handler = service_fn(move |request: Request<Incoming>| {
                    let mut service = service.clone();
                    let allowed = authorized(&request, &expected);
                    async move {
                        if !allowed {
                            return Ok::<_, Infallible>(unauthorized());
                        }
                        tower_service::Service::call(&mut service, request).await
                    }
                });
                let connection = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), handler);
                if let Err(error) = connection.await {
                    tracing::debug!(%error, "MCP connection ended");
                }
            });
        }
        cancel.cancel();
    });
}

/// Tell if a request has the correct bearer token. The compare takes the
/// same time for each wrong token of the same length.
fn authorized<B>(request: &Request<B>, expected: &str) -> bool {
    let Some(given) = request
        .headers()
        .get(hyper::header::AUTHORIZATION)
        .map(hyper::http::HeaderValue::as_bytes)
    else {
        return false;
    };
    given.len() == expected.len()
        && given
            .iter()
            .zip(expected.as_bytes())
            .fold(0u8, |diff, (a, b)| diff | (a ^ b))
            == 0
}

/// Give the response for a request without the correct token.
fn unauthorized() -> HttpResponse {
    let mut response = Response::new(
        Full::new(Bytes::from_static(
            b"Sounder: give the token of Settings > Agents as `Authorization: Bearer <token>`.\n",
        ))
        .boxed(),
    );
    *response.status_mut() = StatusCode::UNAUTHORIZED;
    response
}

/// Make a new random token: 32 hexadecimal characters from the system random source.
///
/// # Errors
///
/// Gives a message if the system has no random source.
pub fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Check the HTTP server on `port` like an agent does: send an MCP
/// `initialize` request with `token` and read the HTTP status.
///
/// Waits at most 2 s. Call it only while the server thread runs: the
/// `initialize` answer does not need the thread of the window.
///
/// # Errors
///
/// Gives a message for people if the server does not answer, refuses the
/// token or answers with another status.
pub fn test_connection(port: u16, token: &str) -> Result<String, String> {
    use std::io::{BufRead, BufReader, Write};
    use std::net::{Ipv4Addr, SocketAddr, TcpStream};
    let timeout = std::time::Duration::from_secs(2);
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&address, timeout)
        .map_err(|e| format!("No server on port {port}: {e}"))?;
    stream
        .set_read_timeout(Some(timeout))
        .and_then(|()| stream.set_write_timeout(Some(timeout)))
        .map_err(|e| format!("Cannot set the time limit: {e}"))?;
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"Sounder connection test","version":"1"}}}"#;
    let request = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\n\
         Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|e| format!("Cannot send the test request: {e}"))?;
    let mut status = String::new();
    BufReader::new(stream)
        .read_line(&mut status)
        .map_err(|e| format!("The server gave no answer: {e}"))?;
    match status.split_whitespace().nth(1) {
        Some("200") => Ok(format!(
            "The server on port {port} answers, and the token works."
        )),
        Some("401") => Err("The server refused the token.".into()),
        Some(code) => Err(format!("The server answered with HTTP status {code}.")),
        None => Err("The server gave no HTTP answer.".into()),
    }
}

/// Fill `bytes` from the random source of the system.
#[cfg(unix)]
fn getrandom(bytes: &mut [u8]) -> Result<(), String> {
    use std::io::Read;
    std::fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(bytes))
        .map_err(|e| format!("Cannot read /dev/urandom: {e}"))
}

/// Fill `bytes` from the random source of the system.
#[cfg(not(unix))]
fn getrandom(bytes: &mut [u8]) -> Result<(), String> {
    getrandom::fill(bytes).map_err(|e| format!("Cannot read the random source of the system: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guide_of_agents_has_no_pictures() {
        let guide = "Text.\n\n![A view](images/a.png)\n*The view.*\n\n- List\n*x* text\n";
        assert_eq!(without_pictures(guide), "Text.\n\n- List\n*x* text\n");
        let text = without_pictures(USER_GUIDE);
        assert!(USER_GUIDE.contains("](images/") && !text.contains("](images/"));
        let captions = |text: &str| {
            text.lines()
                .filter(|l| l.starts_with('*') && l.ends_with(".*"))
                .count()
        };
        assert_eq!(captions(&text), 0);
        assert_eq!(
            text.matches("\n#").count(),
            USER_GUIDE.matches("\n#").count()
        );
    }

    #[test]
    fn token_check() {
        let request = |value: Option<&str>| {
            let mut builder = Request::builder();
            if let Some(value) = value {
                builder = builder.header("Authorization", value);
            }
            builder.body(()).unwrap()
        };
        let expected = "Bearer 0123456789abcdef0123456789abcdef";
        assert!(authorized(&request(Some(expected)), expected));
        assert!(!authorized(
            &request(Some("Bearer 0123456789abcdef0123456789abcdee")),
            expected
        ));
        assert!(!authorized(&request(Some("Bearer short")), expected));
        assert!(!authorized(&request(None), expected));
    }

    #[test]
    fn tokens_are_random_hex() {
        let (a, b) = (new_token().unwrap(), new_token().unwrap());
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn connection_test_checks_the_token() {
        let (calls, _calls) = std::sync::mpsc::channel();
        let server = SounderServer::new(calls, Arc::new(|| {}));
        let token = new_token().unwrap();
        let http = HttpServer::start(0, &token, server).unwrap();
        let port = http.port();
        assert!(test_connection(port, &token).is_ok());
        assert_eq!(
            test_connection(port, "0123456789abcdef0123456789abcdef"),
            Err("The server refused the token.".into())
        );
        drop(http);
        assert!(test_connection(port, &token).is_err());
    }

    /// Send an MCP `initialize` request with the token, the `Host` value
    /// `host`, the extra header lines `extra` and `padding` spaces in the
    /// body. Give the HTTP status code.
    fn status(port: u16, token: &str, host: &str, extra: &str, padding: usize) -> String {
        use std::io::{BufRead, BufReader, Write};
        let mut stream = std::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let body = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2025-06-18","capabilities":{{}},"clientInfo":{{"name":"test","version":"1"}}}}}}{}"#,
            " ".repeat(padding)
        );
        let request = format!(
            "POST /mcp HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\n{extra}\
             Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(request.as_bytes()).unwrap();
        // The server can answer before it reads the whole body.
        let _ = stream.write_all(body.as_bytes());
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        line.split_whitespace()
            .nth(1)
            .unwrap_or_default()
            .to_owned()
    }

    #[test]
    fn web_pages_other_hosts_and_big_bodies_are_refused() {
        // A regression test for the defaults of `rmcp` that the server uses.
        let (calls, _calls) = std::sync::mpsc::channel();
        let server = SounderServer::new(calls, Arc::new(|| {}));
        let token = new_token().unwrap();
        let http = HttpServer::start(0, &token, server).unwrap();
        let port = http.port();
        let local = format!("127.0.0.1:{port}");
        assert_eq!(status(port, &token, &local, "", 0), "200");
        let origin = "Origin: https://example.com\r\n";
        assert_ne!(status(port, &token, &local, origin, 0), "200");
        let other = format!("example.com:{port}");
        assert_ne!(status(port, &token, &other, "", 0), "200");
        assert_ne!(status(port, &token, &local, "", 5 * 1024 * 1024), "200");
    }

    #[test]
    fn short_token_is_refused() {
        let (calls, _) = std::sync::mpsc::channel();
        let server = SounderServer::new(calls, Arc::new(|| {}));
        assert!(HttpServer::start(0, "short", server).is_err());
    }
}
