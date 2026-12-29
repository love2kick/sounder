//! The MCP server from the side of an agent: an `rmcp` client starts
//! `sounder --mcp --no-audio`, makes a song, renders it and reads the analysis.
//! The safety limits are tested through the same client.

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use base64::Engine;
use rmcp::ClientHandler;
use rmcp::model::{
    CallToolRequest, CallToolRequestParams, CallToolResult, ClientRequest,
    ProgressNotificationParam, ReadResourceRequestParams,
};
use rmcp::service::{NotificationContext, PeerRequestOptions, RunningService};
use rmcp::transport::{ConfigureCommandExt, TokioChildProcess};
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};
use sounder_test_dir::TestDir;

mod effects;
mod frame_tables;
mod limits;
mod packed;
mod song;
mod support;
mod tracks;
mod versions;

use support::*;
