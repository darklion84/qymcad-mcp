//! Stage 3 brief decision 5: a text's font path is checked as every other path the server reads, in a server process
//! confined by QYMCAD_MCP_ROOT (an environment variable, so the server runs as its own process here).
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

const ARIAL: &str = "/System/Library/Fonts/Supplemental/Arial.ttf";

struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next: u64,
}

impl Client {
    fn start(root: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_qymcad-mcp"))
            .env("QYMCAD_MCP_LOG", "off")
            .env("QYMCAD_MCP_ROOT", root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut c = Self { child, input, output, next: 1 };
        let init =
            c.request("initialize", json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"font","version":"1"}}));
        assert!(init["result"].is_object(), "{init}");
        writeln!(c.input, "{}", json!({"jsonrpc":"2.0","method":"notifications/initialized"})).unwrap();
        c.input.flush().unwrap();
        c
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        writeln!(self.input, "{}", json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})).unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        assert_ne!(self.output.read_line(&mut line).unwrap(), 0, "server closed stdout");
        serde_json::from_str(&line).unwrap()
    }

    fn tool(&mut self, name: &str, args: Value) -> Result<Value, String> {
        let response = self.request("tools/call", json!({"name":name,"arguments":args}));
        let result = &response["result"];
        let text = result["content"][0]["text"].as_str().unwrap_or_default().to_owned();
        if result["isError"] == true || !response["error"].is_null() {
            return Err(format!("{text}{}", response["error"]));
        }
        Ok(serde_json::from_str(&text).unwrap())
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn text(path: &str) -> Value {
    json!({"sketch":"s","entities":[{"type":"text","text":"A","at":[0,0],"height":10,"font":{"path":path}}]})
}

#[test]
fn font_path_is_checked_like_every_server_path_and_the_default_is_exempt() {
    let root = crate::scratch::path("font-root");
    let outside = crate::scratch::path("font-outside");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(root.join("font.txt"), b"not a font").unwrap();
    std::fs::create_dir_all(root.join("folder.ttf")).unwrap();
    std::os::unix::fs::symlink(ARIAL, root.join("link.ttf")).unwrap();
    std::fs::copy(ARIAL, outside.join("copy.ttf")).unwrap();
    std::fs::copy(ARIAL, root.join("inside.ttf")).unwrap();

    let mut c = Client::start(&root);
    c.tool("doc_new", json!({})).unwrap();
    c.tool("sketch_create", json!({"plane":"XY","name":"s"})).unwrap();
    let before = c.tool("sketch_info", json!({"sketch":"s"})).unwrap();
    let path = |p: &Path| p.to_str().unwrap().to_owned();
    for (font, words) in [
        (path(&root.join("font.txt")), "only .ttf, .ttc, .otf, .otc files are allowed here"),
        (path(&root.join("link.ttf")), "is a symbolic link"),
        (path(&root.join("folder.ttf")), "is not a regular file"),
        (path(&outside.join("copy.ttf")), "is outside QYMCAD_MCP_ROOT"),
    ] {
        let error = c.tool("sketch_add", text(&font)).unwrap_err();
        assert!(error.contains(words), "{font}: {error}");
        assert_eq!(c.tool("sketch_info", json!({"sketch":"s"})).unwrap(), before, "{font} changed the sketch");
    }
    // A font inside the root, and the built-in default outside it, are read.
    let inside = c.tool("sketch_add", text(&path(&root.join("inside.ttf")))).unwrap();
    assert_eq!(inside["sketch"]["texts"].as_array().unwrap().len(), 1);
    let default = c.tool("sketch_add", text(ARIAL)).unwrap();
    assert_eq!(default["sketch"]["texts"].as_array().unwrap().len(), 2);
    assert_eq!(default["sketch"]["texts"][1]["font"]["path"], ARIAL);
}
