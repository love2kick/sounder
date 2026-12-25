//! The pictures of `docs/mcp.md`: a real session of an MCP client with the server of
//! the window, over HTTP. The client is the function [`Client::request`]; no agent and
//! no AI model runs.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};

use base64::Engine as _;
use serde_json::{Value, json};

use super::*;
use crate::mcp::companion::{AskTarget, Level};
use crate::settings::DEFAULT_AGENT_PORT;

/// A token that shows by its text that it is false.
const TOKEN: &str = "FALSE-TOKEN-FOR-PICTURES";

/// The names of the pictures of the session.
pub(super) const NAMES: [&str; 8] = [
    "mcp-agent-panel",
    "mcp-settings",
    "mcp-proposal",
    "mcp-spectrogram",
    "mcp-loudness",
    "mcp-low-end",
    "mcp-stem-panel",
    "mcp-song-map",
];

/// Run the session and write its pictures into `folder`.
pub(super) fn session(folder: &Path) {
    let picture = Picture::new(
        "mcp-session",
        Song::Neon,
        (1500.0, 840.0),
        1.5,
        View::Arrangement,
        full_window,
    )
    .with(|settings| {
        features::wide(settings);
        settings.agent_server = true;
        settings.agent_token = TOKEN.to_owned();
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, DEFAULT_AGENT_PORT));
        settings.agent_port = port.map_or(0, |_| DEFAULT_AGENT_PORT);
        if settings.agent_port == 0 {
            // Another program has the port, for example the Sounder of the user.
            let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            settings.agent_port = free.local_addr().unwrap().port();
        }
    });
    let mut harness = open(&picture);
    let w = &mut harness;
    let mut client = Client::connect(w);

    // The agent listens: these pictures are the ones that it gets.
    client.call(w, "project_info", json!({}));
    let views = json!(["spectrogram", "loudness", "low_end", "stem_panel"]);
    let render = json!({ "range": "33-40", "views": views, "image_width": 1200 });
    let (_, pictures) = client.call(w, "render", render);
    let [_, _, _, _] = pictures.as_slice() else {
        panic!("4 pictures, not {}", pictures.len());
    };
    let names = [
        "mcp-spectrogram",
        "mcp-loudness",
        "mcp-low-end",
        "mcp-stem-panel",
    ];
    for (name, png) in names.into_iter().zip(&pictures) {
        write_answer(folder, name, png);
    }
    let (_, pictures) = client.call(w, "arrangement_map", json!({ "image_width": 1200 }));
    write_answer(folder, "mcp-song-map", &pictures[0]);

    // The agent changes the song, and the panel shows its calls.
    let bass = track(w, "Bass");
    let id = bass.0;
    let (audit, _) = client.call(w, "mix_audit", json!({ "range": "33-40", "track": id }));
    print_json("mix_audit", &audit);
    let request = json!({ "track": id, "key": "effect:eq", "position": 1 });
    let (added, _) = client.call(w, "device_add", request);
    print_json("device_add", &added);
    let volume = json!({ "track": id, "volume_db": -4.0 });
    let (set, _) = client.call(w, "track_set", volume);
    print_json("track_set", &set);
    select(w, "Bass");
    w.state_mut().agents.show_panel = true;
    live(w, 1.0);
    // The list has 6 calls. The room under them is empty.
    let panel = panel_area(w);
    let last = w.get_by_label("project_info").rect().bottom();
    let panel = panel.with_max_y(last + 14.0);
    take(w, panel).write(folder, "mcp-agent-panel");

    // The person asks for one thing, and the agent makes a proposal.
    let saw = track(w, "Saw layer");
    let app = w.state_mut();
    let task = app.agents.companion_mut_for_tests().ask(
        app.controller.as_ref().unwrap(),
        "Make the saw layer brighter in the drop.",
        Some("Brighter lead"),
        Level::Suggest,
        AskTarget::Track(saw),
    );
    client.call(w, "task_next", json!({ "wait_seconds": 1 }));
    let patch = json!({ "Filter 1 cutoff": "9 kHz" });
    let write = json!({ "track": saw.0, "patch": { "params": patch } });
    let (written, _) = client.call(w, "synth_patch_write", write);
    print_json("synth_patch_write", &written);
    let text = "Opened filter 1 from 4.5 kHz to 9 kHz.";
    client.call(w, "task_progress", json!({ "task": task, "text": text }));
    let report = "The filter opens more. Listen to A and B while the drop plays.";
    client.call(w, "task_done", json!({ "task": task, "report": report }));
    select(w, "Saw layer");
    // The load of the renders goes out of the CPU display.
    play_from(w, 25, 12.0);
    let all = full(w);
    take(w, all).write(folder, "mcp-proposal");

    controller_mut(w).stop();
    w.state_mut().agents.show_panel = false;
    w.state_mut().settings.open = true;
    w.state_mut().settings.tab = settings::Tab::Agents;
    live(w, 0.5);
    // The lower part is empty and names the settings file.
    let area = window_area(w, "Settings").split_top_bottom_at_y(330.0).0;
    take(w, area).write(folder, "mcp-settings");
}

/// The steps of a picture of the full window.
fn full_window(harness: &mut Window) -> Rect {
    full(harness)
}

/// The agent panel at the right side.
fn panel_area(harness: &Window) -> Rect {
    let title = rects_of(harness, "Agent")[0];
    let view = view_area(harness);
    Rect::from_min_max(
        Pos2::new(title.left() - 8.0, title.top() - 8.0),
        Pos2::new(full(harness).right(), view.bottom()),
    )
}

/// Write a PNG file of an answer as the agent gets it: the same bytes.
fn write_answer(folder: &Path, name: &str, png: &[u8]) {
    std::fs::write(folder.join(format!("{name}.png")), png).unwrap();
    println!("{name}.png: {} KB", png.len().div_ceil(1024));
}

/// Print an answer for the code blocks of `docs/mcp.md`.
fn print_json(tool: &str, answer: &Value) {
    println!("{tool}: {}", serde_json::to_string_pretty(answer).unwrap());
}

/// A small MCP client over HTTP.
struct Client {
    port: u16,
    session: Option<String>,
    id: u32,
}

impl Client {
    /// Make the handshake with the server of the window.
    fn connect(harness: &mut Window) -> Self {
        let port = harness.state().settings.saved().agent_port;
        let mut client = Self {
            port,
            session: None,
            id: 0,
        };
        let hello = json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "example-agent", "version": "1" },
        });
        client.id += 1;
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": hello });
        client.send(harness, &body);
        let ready = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        client.send(harness, &ready);
        client
    }

    /// Call a tool. Give its answer envelope and its pictures.
    fn call(&mut self, harness: &mut Window, tool: &str, args: Value) -> (Value, Vec<Vec<u8>>) {
        self.id += 1;
        let params = json!({ "name": tool, "arguments": args });
        let body =
            json!({ "jsonrpc": "2.0", "id": self.id, "method": "tools/call", "params": params });
        let answer = self.send(harness, &body).expect("an answer");
        let result = &answer["result"];
        assert_ne!(result["isError"], true, "{tool}: {result}");
        let content = result["content"].as_array().expect("a content");
        let text = content.iter().find_map(|c| c["text"].as_str());
        let envelope = serde_json::from_str(text.expect("a text")).unwrap();
        let pictures = content.iter().filter_map(|c| c["data"].as_str());
        let decode = |data| base64::engine::general_purpose::STANDARD.decode(data);
        (envelope, pictures.map(|p| decode(p).unwrap()).collect())
    }

    /// Send a message on a thread, and run the window until the answer comes: the
    /// window runs the tool. Give the JSON answer, or `None` for a notification.
    fn send(&mut self, harness: &mut Window, body: &Value) -> Option<Value> {
        let (port, session, body) = (self.port, self.session.clone(), body.to_string());
        let work = std::thread::spawn(move || post(port, session.as_deref(), &body));
        while !work.is_finished() {
            live(harness, 0.05);
        }
        let (session, answer) = work.join().expect("the server answers");
        self.session = self.session.take().or(session);
        answer
    }
}

/// Send one HTTP request. Give the session ID and the JSON message of the answer.
fn post(port: u16, session: Option<&str>, body: &str) -> (Option<String>, Option<Value>) {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    let session = session.map_or_else(String::new, |id| format!("Mcp-Session-Id: {id}\r\n"));
    write!(
        stream,
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {TOKEN}\r\n\
         Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\n\
         {session}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    let end = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&answer[..end]).to_lowercase();
    let id = head
        .lines()
        .find_map(|l| l.strip_prefix("mcp-session-id: "));
    let chunked = head.contains("transfer-encoding: chunked");
    let body = &answer[end + 4..];
    let body = if chunked {
        join_chunks(body)
    } else {
        body.to_vec()
    };
    let text = String::from_utf8(body).unwrap();
    let mut message = text
        .lines()
        .filter_map(|l| serde_json::from_str(l.strip_prefix("data:")?).ok());
    let message = message.rfind(|m: &Value| m.get("result").is_some());
    (id.map(str::to_owned), message)
}

/// Give the data of an HTTP body in chunks.
fn join_chunks(mut body: &[u8]) -> Vec<u8> {
    let mut data = Vec::new();
    while let Some(end) = body.windows(2).position(|w| w == b"\r\n") {
        let size = std::str::from_utf8(&body[..end]).unwrap();
        let size = usize::from_str_radix(size, 16).unwrap();
        if size == 0 {
            break;
        }
        data.extend(&body[end + 2..][..size]);
        body = &body[end + 2 + size + 2..];
    }
    data
}

#[test]
fn an_http_body_in_chunks_is_one_text() {
    assert_eq!(
        join_chunks(b"3\r\nabc\r\nA\r\n0123456789\r\n0\r\n\r\n"),
        b"abc0123456789"
    );
}
