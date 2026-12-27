//! The server process with its own home folder, and the calls of the client.

use super::*;

pub(super) type Client = RunningService<RoleClient, ()>;

/// The home folder of one test, so the test does not touch the user files. The drop ends
/// the servers that still run, for example after a panic, and then removes the folder.
pub(super) struct Home {
    /// The process IDs of the servers that this test started.
    servers: Mutex<Vec<u32>>,
    dir: TestDir,
}

/// Make an empty home folder.
pub(super) fn home(name: &str) -> Home {
    Home {
        servers: Mutex::default(),
        dir: TestDir::new(&format!("mcp-{name}")),
    }
}

impl Deref for Home {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.dir
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let servers = self.servers.get_mut();
        for pid in servers.unwrap_or_else(PoisonError::into_inner) {
            stop_server(*pid);
        }
    }
}

/// Kill the server `pid` and wait for its end, so that it writes no more files.
///
/// A panic drops the client, but the async runtime ends the server only after the drop of
/// the folder.
#[cfg(unix)]
pub(super) fn stop_server(pid: u32) {
    /// Ask for the end of the child `pid`. `WNOWAIT` leaves the exit status to the runtime.
    fn wait(pid: u32, options: libc::c_int) -> bool {
        // SAFETY: `siginfo_t` is plain data, and zero is a valid value of it.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let options = libc::WEXITED | libc::WNOWAIT | options;
        // SAFETY: `info` lives until the call returns.
        unsafe { libc::waitid(libc::P_PID, pid, &raw mut info, options) == 0 }
    }

    // A server that ended is no child any more: another process can have its number now.
    if wait(pid, libc::WNOHANG) {
        // SAFETY: `pid` is a child of this process, and nothing took its exit status.
        unsafe { libc::kill(pid.cast_signed(), libc::SIGKILL) };
        wait(pid, 0);
    }
}

/// The retries of [`TestDir`] wait for the server on this system.
#[cfg(not(unix))]
pub(super) fn stop_server(_pid: u32) {}

/// Give the data folder of Sounder in the home folder of a test.
pub(super) fn data_dir(home: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Sounder")
    } else if cfg!(windows) {
        home.join("data").join("Sounder")
    } else {
        home.join("data/sounder")
    }
}

pub(super) async fn start(home: &Home) -> Client {
    start_with(home, ()).await
}

pub(super) async fn start_with<H: ClientHandler>(
    home: &Home,
    handler: H,
) -> RunningService<RoleClient, H> {
    let command = tokio::process::Command::new(env!("CARGO_BIN_EXE_sounder")).configure(|cmd| {
        cmd.args(["--mcp", "--no-audio"])
            .env("HOME", &*home.dir)
            .env("XDG_DATA_HOME", home.join("data"))
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_STATE_HOME", home.join("state"))
            .env("APPDATA", home.join("config"))
            .env("LOCALAPPDATA", home.join("data"))
            // The audio cache of Sounder is in the temporary folder.
            .envs(["TMPDIR", "TMP", "TEMP"].map(|name| (name, &*home.dir)))
            .env("RUST_LOG", "warn")
            .env_remove("CLAP_PATH");
    });
    let (transport, _) = TokioChildProcess::builder(command)
        .stderr(Stdio::null())
        .spawn()
        .expect("start sounder --mcp");
    let server = transport.id().expect("the server runs");
    home.servers.lock().expect("the servers").push(server);
    handler
        .serve(transport)
        .await
        .expect("start the MCP session")
}

/// Call a tool and give the result.
pub(super) async fn call<H: ClientHandler>(
    client: &RunningService<RoleClient, H>,
    tool: &str,
    args: Value,
) -> CallToolResult {
    let Value::Object(args) = args else {
        panic!("the arguments must be an object");
    };
    client
        .call_tool(CallToolRequestParams::new(tool.to_owned()).with_arguments(args))
        .await
        .expect("call the tool")
}

/// Give the text of a result.
pub(super) fn text(result: &CallToolResult) -> String {
    result
        .content
        .iter()
        .filter_map(|c| c.as_text().map(|t| t.text.clone()))
        .collect()
}

/// Call a tool that must work and give its JSON result.
pub(super) async fn ok<H: ClientHandler>(
    client: &RunningService<RoleClient, H>,
    tool: &str,
    args: Value,
) -> Value {
    let result = call(client, tool, args).await;
    assert_ne!(result.is_error, Some(true), "{tool}: {}", text(&result));
    let text = text(&result);
    let value: Value = serde_json::from_str(&text).expect("each answer is JSON");
    assert_envelope(tool, &text, &value);
    // The tests read the value of the tool: the result, or the summary text
    // of a tool without a result.
    match &value["result"] {
        Value::Object(map) if map.is_empty() => value["summary"].clone(),
        Value::Object(map) if map.len() == 1 && map.contains_key("items") => map["items"].clone(),
        Value::Object(map) => {
            let mut map = map.clone();
            map.entry("summary").or_insert(value["summary"].clone());
            Value::Object(map)
        }
        result => result.clone(),
    }
}

/// Check the one answer shape of all tools: `summary`, `result` and
/// `messages` in this order, with a summary text.
pub(super) fn assert_envelope(tool: &str, text: &str, value: &Value) {
    let keys: Vec<&String> = value.as_object().expect("an object").keys().collect();
    assert_eq!(keys.len(), 3, "{tool}: {text}");
    assert!(
        value["summary"].as_str().is_some_and(|s| !s.is_empty()),
        "{tool}: {text}"
    );
    assert!(value["result"].is_object(), "{tool}: {text}");
    assert!(value["messages"].is_array(), "{tool}: {text}");
    let at = |key: &str| text.find(&format!("\"{key}\"")).unwrap_or(usize::MAX);
    assert!(
        at("summary") < at("result") && at("result") < at("messages"),
        "{tool}: the keys are in order: {text}"
    );
}

/// Call a tool that must fail and give the error text.
pub(super) async fn fails(client: &Client, tool: &str, args: Value) -> String {
    let result = call(client, tool, args).await;
    assert_eq!(
        result.is_error,
        Some(true),
        "{tool} did not fail: {}",
        text(&result)
    );
    text(&result)
}

pub(super) fn notes(list: &[(u8, f64, f64)]) -> Value {
    json!(
        list.iter()
            .map(
                |(pitch, start, length)| json!({ "pitch": pitch, "start": start, "length": length })
            )
            .collect::<Vec<_>>()
    )
}
