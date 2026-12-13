//! MCP over stdio: newline-delimited JSON-RPC 2.0, one request at a time (ADR 0002).
//!
//! Implemented: `initialize`, `notifications/initialized` (and any other notification: ignored), `ping`,
//! `tools/list`, `tools/call`. Everything else answers `-32601 method not found`.

use crate::calllog::{redact_images, CallLog};
use crate::tools::Registry;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::time::Instant;

/// Protocol revisions this server speaks, newest first. The client's requested version is echoed back when we
/// support it; otherwise we answer with our newest and the client decides.
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// The longest message read from stdin, line ending excluded. A longer line is skipped without being held in memory
/// and answered with an invalid-request error; the server goes on with the next line.
pub const MAX_MESSAGE_BYTES: usize = 8 * 1024 * 1024;

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// Synchronous JSON-RPC server with optional local diagnostics.
pub struct Server {
    registry: Registry,
    instructions: String,
    log: Option<CallLog>,
    seq: u64,
}

impl Server {
    /// Construct a server without persistent diagnostics (also used by existing tests).
    pub fn new(registry: Registry, instructions: String) -> Server {
        Self::with_log(registry, instructions, None)
    }

    /// Construct a server sharing an optional process log with the startup panic hook.
    pub fn with_log(registry: Registry, instructions: String, log: Option<CallLog>) -> Server {
        Server { registry, instructions, log, seq: 0 }
    }

    /// Serve until stdin closes, recording EOF or any transport read/write/flush failure. A message longer than
    /// [`MAX_MESSAGE_BYTES`] or not in UTF-8 is answered with an error and the server goes on with the next line.
    pub fn run(&mut self, mut input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
        let result = (|| {
            let mut line = Vec::new();
            while let Some(fits) = read_message(&mut input, &mut line)? {
                let reply = if !fits {
                    let message =
                        format!("message exceeds the {} MiB limit ({MAX_MESSAGE_BYTES} bytes); it was skipped", MAX_MESSAGE_BYTES >> 20);
                    Some(self.rpc_error(Value::Null, INVALID_REQUEST, &message, None).to_string())
                } else {
                    match std::str::from_utf8(&line) {
                        Ok(text) if text.trim().is_empty() => continue,
                        Ok(text) => self.handle_line(text),
                        Err(e) => Some(self.rpc_error(Value::Null, PARSE_ERROR, &format!("parse error: not UTF-8: {e}"), None).to_string()),
                    }
                };
                if let Some(reply) = reply {
                    writeln!(output, "{reply}")?;
                    output.flush()?;
                }
            }
            Ok(())
        })();
        self.record(match &result {
            Ok(()) => json!({"kind":"stop", "reason":"eof"}),
            Err(error) => json!({"kind":"stop", "reason":"io_error", "error":format!("{error}")}),
        });
        result
    }

    /// Handle one message. Returns the response line, or `None` for notifications.
    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        let msg: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => return Some(self.rpc_error(Value::Null, PARSE_ERROR, &format!("parse error: {e}"), None).to_string()),
        };
        if msg.is_array() {
            return Some(self.rpc_error(Value::Null, INVALID_REQUEST, "batches are not supported", None).to_string());
        }
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(json!({}));
        let Some(id) = id else {
            return None; // a notification (initialized, cancelled, ...): nothing to answer
        };
        let reply = match method {
            "initialize" => ok(id, self.initialize(&params)),
            "ping" => ok(id, json!({})),
            "tools/list" => ok(id, json!({ "tools": self.registry.list() })),
            "tools/call" => match self.call(&params) {
                Ok(result) => ok(id, result),
                Err(msg) => self.rpc_error(id, INVALID_PARAMS, &msg, Some(method)),
            },
            "" => self.rpc_error(id, INVALID_REQUEST, "missing method", None),
            other => self.rpc_error(id, METHOD_NOT_FOUND, &format!("method not found: {other}"), Some(other)),
        };
        Some(reply.to_string())
    }

    fn record(&self, record: Value) {
        if let Some(log) = &self.log {
            log.record(record);
        }
    }

    fn rpc_error(&self, id: Value, code: i64, message: &str, method: Option<&str>) -> Value {
        let mut record = json!({"kind":"rpc_error", "id":id, "code":code, "message":message});
        if let Some(method) = method {
            record["method"] = json!(method);
        }
        self.record(record);
        error(id, code, message)
    }

    fn initialize(&self, params: &Value) -> Value {
        let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
        let version = PROTOCOL_VERSIONS.iter().find(|v| **v == asked).copied().unwrap_or(PROTOCOL_VERSIONS[0]);
        self.record(json!({
            "kind":"initialize", "clientInfo":params.get("clientInfo"),
            "protocolVersion":params.get("protocolVersion"), "answered_protocolVersion":version,
        }));
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": {
                "name": "qymcad-mcp",
                "version": format!("{} (QymCAD {})", env!("CARGO_PKG_VERSION"), qymcad_engine::QYMCAD_VERSION),
            },
            "instructions": self.instructions,
        })
    }

    /// `tools/call`. Protocol-level problems (unknown tool, missing name) are JSON-RPC errors; a tool that runs
    /// and fails returns a normal result with `isError: true`, so the model sees the message.
    fn call(&mut self, params: &Value) -> Result<Value, String> {
        let name = params.get("name").and_then(Value::as_str).ok_or("tools/call without a tool name")?;
        if !self.registry.contains(name) {
            return Err(format!("unknown tool: {name}"));
        }
        let args = params.get("arguments").cloned().unwrap_or(json!({}));
        self.seq += 1;
        let seq = self.seq;
        if self.log.is_some() {
            self.record(json!({"kind":"call", "seq":seq, "tool":name, "args":args}));
        }
        let began = Instant::now();
        let out = self.registry.call(name, args)?;
        let ms = began.elapsed().as_millis();
        let result = match out {
            Ok(content) => json!({ "content": content, "isError": false }),
            Err(message) => json!({ "content": [{ "type": "text", "text": message }], "isError": true }),
        };
        // Building the record copies the arguments and every image: skip it when nothing is logged.
        if self.log.is_some() {
            self.record(json!({
                "kind":"result", "seq":seq, "tool":name, "ms":ms,
                "is_error":result["isError"], "content":redact_images(&result["content"]),
            }));
        }
        Ok(result)
    }
}

/// Read the next newline-terminated message into `line` (without its line ending), keeping at most
/// [`MAX_MESSAGE_BYTES`], its capacity too: the rest of a longer line is read and dropped, never held. `None` at the
/// end of input, `Some(false)` when the message was longer than the limit. The limit excludes the line ending, LF or
/// CRLF: a CR that comes as the byte past the limit is held as a flag, not in `line`, until the next byte says whether
/// it ends the line (LF) or is content (anything else, or the end of input).
fn read_message(input: &mut impl BufRead, line: &mut Vec<u8>) -> std::io::Result<Option<bool>> {
    line.clear();
    let (mut fits, mut any, mut cr_past) = (true, false, false);
    loop {
        let chunk = match input.fill_buf() {
            Ok(chunk) => chunk,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if chunk.is_empty() {
            break; // end of input: a last line without a newline still counts, as with `lines()`
        }
        any = true;
        let (end, done) = match chunk.iter().position(|&b| b == b'\n') {
            Some(at) => (at, true),
            None => (chunk.len(), false),
        };
        let piece = &chunk[..end];
        if fits {
            let room = MAX_MESSAGE_BYTES - line.len();
            let keep = if cr_past && !piece.is_empty() {
                None // the CR past the limit was content
            } else if piece.len() <= room {
                Some(piece)
            } else if piece.len() == room + 1 && piece.last() == Some(&b'\r') {
                cr_past = true;
                Some(&piece[..room])
            } else {
                None
            };
            match keep {
                Some(keep) => {
                    let needed = line.len() + keep.len();
                    if needed > line.capacity() {
                        line.reserve_exact(needed.max(2 * line.capacity()).min(MAX_MESSAGE_BYTES) - line.len());
                    }
                    line.extend_from_slice(keep);
                }
                None => {
                    fits = false;
                    *line = Vec::new();
                }
            }
        }
        input.consume(if done { end + 1 } else { end });
        if done {
            if fits && !cr_past && line.last() == Some(&b'\r') {
                line.pop(); // the CR of a CRLF
            }
            return Ok(Some(fits));
        }
    }
    if !any {
        return Ok(None);
    }
    if cr_past {
        fits = false; // a CR past the limit and no LF after it: content, one byte too many
        *line = Vec::new();
    } else if line.last() == Some(&b'\r') {
        line.pop();
    }
    Ok(Some(fits))
}

fn ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn replies(input: impl BufRead) -> Vec<Value> {
        let mut out = Vec::new();
        Server::new(Registry::new(), String::new()).run(input, &mut out).unwrap();
        String::from_utf8(out).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }

    /// U1 F1: a line past the limit is answered with an error naming the limit, and the next message is served.
    #[test]
    fn an_oversized_message_is_refused_and_the_server_goes_on() {
        let huge = std::io::repeat(b'x').take(MAX_MESSAGE_BYTES as u64 + 1);
        let input = std::io::BufReader::new(huge.chain(&b"\n{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"ping\"}\n"[..]));
        let replies = replies(input);
        assert_eq!(replies.len(), 2, "{replies:?}");
        assert_eq!(replies[0]["id"], Value::Null);
        assert_eq!(replies[0]["error"]["code"], INVALID_REQUEST);
        assert!(replies[0]["error"]["message"].as_str().unwrap().contains("8 MiB limit"), "{}", replies[0]);
        assert_eq!(replies[1]["id"], 7);
        assert_eq!(replies[1]["result"], json!({}));
        // A message of exactly the limit is still read (and here answered as the JSON it is not).
        let exact = std::io::repeat(b' ').take(MAX_MESSAGE_BYTES as u64 - 2).chain(&b"[]\n"[..]);
        let replies = super::tests::replies(std::io::BufReader::new(exact));
        assert_eq!(replies[0]["error"]["message"], "batches are not supported");
    }

    /// R11-4: the limit is on the message, its line ending excluded: a message of exactly the limit ends in LF or in
    /// CRLF, also when the CR and the LF come in different reads; one byte more is refused either way.
    #[test]
    fn the_limit_excludes_the_line_ending_lf_or_crlf() {
        let exact = || std::io::repeat(b' ').take(MAX_MESSAGE_BYTES as u64 - 2);
        let batches = |replies: Vec<Value>| replies[0]["error"]["message"] == "batches are not supported";
        assert!(batches(replies(std::io::BufReader::new(exact().chain(&b"[]\n"[..])))));
        assert!(batches(replies(std::io::BufReader::new(exact().chain(&b"[]\r\n"[..])))));
        // `Chain` hands the reader one part per read: the CR ends one buffer, the LF starts the next.
        let mut split = std::io::BufReader::new(exact().chain(&b"[]\r"[..]).chain(&b"\n"[..]));
        let mut line = Vec::new();
        assert_eq!(read_message(&mut split, &mut line).unwrap(), Some(true));
        assert_eq!(line.len(), MAX_MESSAGE_BYTES);
        assert!(line.ends_with(b"[]"));
        assert_eq!(read_message(&mut split, &mut line).unwrap(), None);
        // S3-3: what is held never passes the limit, its capacity neither, also when the CR of a CRLF is the byte past
        // it; a CR past the limit with no LF after it is content, and so too much.
        let mut crlf = std::io::BufReader::new(exact().chain(&b"[]\r\n"[..]));
        assert_eq!(read_message(&mut crlf, &mut line).unwrap(), Some(true));
        assert!(line.capacity() <= MAX_MESSAGE_BYTES, "capacity {}", line.capacity());
        let mut lone = std::io::BufReader::new(exact().chain(&b"[]\r"[..]));
        assert_eq!(read_message(&mut lone, &mut line).unwrap(), Some(false));
        for ending in [&b"[] \n"[..], &b"[] \r\n"[..]] {
            let mut over = std::io::BufReader::new(exact().chain(ending));
            assert_eq!(read_message(&mut over, &mut line).unwrap(), Some(false), "{ending:?}");
        }
    }

    /// The rest of an oversized line is dropped as it is read: what is kept never grows past the limit.
    #[test]
    fn an_oversized_line_is_not_held_in_memory() {
        let mut input = std::io::BufReader::new(std::io::repeat(b'x').take(8 * MAX_MESSAGE_BYTES as u64).chain(&b"\nnext\n"[..]));
        let mut line = Vec::new();
        assert_eq!(read_message(&mut input, &mut line).unwrap(), Some(false));
        assert!(line.capacity() <= MAX_MESSAGE_BYTES, "kept {} bytes", line.capacity());
        assert_eq!(read_message(&mut input, &mut line).unwrap(), Some(true));
        assert_eq!(line, b"next");
        assert_eq!(read_message(&mut input, &mut line).unwrap(), None);
    }

    /// U1 F2: a line not in UTF-8 is a parse error, not the end of the server.
    #[test]
    fn a_line_not_in_utf8_is_a_parse_error_and_the_server_goes_on() {
        let replies = replies(&b"\xff\r\n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}"[..]);
        assert_eq!(replies.len(), 2, "{replies:?}");
        assert_eq!(replies[0]["id"], Value::Null);
        assert_eq!(replies[0]["error"]["code"], PARSE_ERROR);
        assert_eq!(replies[1]["id"], 1, "a last line without a newline is still served");
    }
}
