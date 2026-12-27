use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use serde_json::{Value, json};

use super::*;
use crate::controller::{NewTrack, offline_controller};
use crate::mcp::agent::Agent;
use crate::mcp::paths::Roots;
use crate::mcp::server::{HttpServer, SounderServer, new_token};

/// Remove the chunk lines of a chunked HTTP body.
fn dechunk(mut body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(end) = body.windows(2).position(|w| w == b"\r\n") {
        let size =
            usize::from_str_radix(std::str::from_utf8(&body[..end]).unwrap_or("0").trim(), 16)
                .unwrap_or(0);
        if size == 0 {
            break;
        }
        let start = end + 2;
        out.extend_from_slice(&body[start..(start + size).min(body.len())]);
        body = &body[(start + size + 2).min(body.len())..];
    }
    out
}

/// POST one JSON-RPC message to the MCP server. Give the session ID of
/// the answer and the JSON-RPC answer, if any.
fn post(
    port: u16,
    token: &str,
    session: Option<&str>,
    body: &Value,
) -> (Option<String>, Option<Value>) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(60)))
        .unwrap();
    let body = body.to_string();
    let session = session
        .map(|s| format!("Mcp-Session-Id: {s}\r\n"))
        .unwrap_or_default();
    let request = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\n{session}\
         Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&raw[..split]).to_lowercase();
    let mut payload = raw[split + 4..].to_vec();
    if head.contains("transfer-encoding: chunked") {
        payload = dechunk(&payload);
    }
    let session = head
        .lines()
        .find_map(|l| l.strip_prefix("mcp-session-id:"))
        .map(|s| {
            // The header value keeps its case in the raw answer.
            let raw = String::from_utf8_lossy(&raw[..split]).into_owned();
            raw.lines()
                .find_map(|l| {
                    l.split_once(':')
                        .filter(|(k, _)| k.eq_ignore_ascii_case("mcp-session-id"))
                        .map(|(_, v)| v.trim().to_owned())
                })
                .unwrap_or_else(|| s.trim().to_owned())
        });
    let text = String::from_utf8_lossy(&payload).into_owned();
    let answer = text
        .lines()
        .filter_map(|l| l.strip_prefix("data:"))
        .chain(std::iter::once(text.as_str()))
        .filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
        .find(|v| v.get("id").is_some());
    (session, answer)
}

/// Call a tool and give its text and the error flag.
fn tool(port: u16, token: &str, session: &str, id: u64, name: &str, args: Value) -> (String, bool) {
    let body = json!({
        "jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": { "name": name, "arguments": args }
    });
    let (_, answer) = post(port, token, Some(session), &body);
    let result = &answer.expect("an answer")["result"];
    let text = result["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    (text, result["isError"].as_bool().unwrap_or(false))
}

#[test]
fn an_external_agent_takes_a_task_over_http_and_the_person_keeps_the_proposal() {
    let (calls_in, calls) = mpsc::channel();
    let token = new_token().unwrap();
    let http = HttpServer::start(0, &token, SounderServer::new(calls_in, Arc::new(|| {}))).unwrap();
    let port = http.port();
    let agent_token = token.clone();
    // The external agent: a program that speaks MCP over HTTP.
    let client = std::thread::spawn(move || {
        let token = agent_token;
        let init = json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2025-06-18", "capabilities": {},
                        "clientInfo": { "name": "Test agent", "version": "1" } }
        });
        let (session, _) = post(port, &token, None, &init);
        let session = session.expect("a session");
        post(
            port,
            &token,
            Some(&session),
            &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        );
        let (task, failed) = tool(
            port,
            &token,
            &session,
            2,
            "task_next",
            json!({ "wait_seconds": 20 }),
        );
        assert!(!failed, "{task}");
        let task = crate::mcp::unwrap_envelope(serde_json::from_str(&task).unwrap());
        let id = task["task"].as_u64().unwrap();
        assert_eq!(task["level"], "suggest");
        let (_, failed) = tool(
            port,
            &token,
            &session,
            3,
            "track_set",
            json!({ "track": 1, "name": "Agent" }),
        );
        assert!(!failed);
        let (text, failed) = tool(
            port,
            &token,
            &session,
            4,
            "track_set",
            json!({ "track": 2, "name": "Agent" }),
        );
        assert!(failed && text.contains("outside the scope"), "{text}");
        let (text, failed) = tool(
            port,
            &token,
            &session,
            5,
            "render",
            json!({ "range": "1-1", "tail_seconds": 0 }),
        );
        assert!(!failed, "{text}");
        let (text, failed) = tool(
            port,
            &token,
            &session,
            6,
            "task_done",
            json!({ "task": id, "report": "Renamed track 1" }),
        );
        assert!(!failed, "{text}");
    });
    let mut c = offline_controller();
    for name in ["One", "Two"] {
        let id = c.add_track(NewTrack::Audio, None).unwrap();
        c.rename_track(id, name).unwrap();
    }
    // The person plays while the agent works.
    c.set_playing_for_tests(true);
    let depth = c.history_depth();
    let mut agent = Agent::new(Roots::default());
    let mut asked = false;
    let until = Instant::now() + Duration::from_secs(120);
    while !client.is_finished() && Instant::now() < until {
        if let Ok(call) = calls.recv_timeout(Duration::from_millis(10)) {
            agent.handle(&mut c, call);
        }
        if !asked && agent.companion().agent_waits() {
            agent.companion_mut().ask(
                &c,
                "Rename track one",
                None,
                Level::Suggest,
                Scope {
                    label: "Track 1".into(),
                    tracks: Some(vec![TrackId(1)]),
                    buses: false,
                },
            );
            asked = true;
        }
        agent.tick(&c);
    }
    client.join().expect("the agent steps pass");
    assert!(
        c.person_has_transport(),
        "the playback of the person goes on"
    );
    assert_eq!(c.project().track(TrackId(1)).unwrap().name, "Agent");
    assert_eq!(c.project().track(TrackId(2)).unwrap().name, "Two");
    assert!(agent.companion().proposal().is_some());
    agent.companion_mut().keep(&mut c).unwrap();
    assert_eq!(
        c.history_depth(),
        depth + 1,
        "the proposal is one undo step"
    );
    assert_eq!(c.undo_label(), Some("Agent proposal: Rename track one"));
    drop(http);
}
