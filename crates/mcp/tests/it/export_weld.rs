//! F-093 through the `export` tool of a real stdio server: the app writes every corner once per face; the server joins
//! each body's copies of a point, so OBJ, 3MF and GLB are closed by their indices (every edge one triangle each way).
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next: u64,
}
impl Client {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_qymcad-mcp"))
            .env("QYMCAD_MCP_LOG", "off")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut c = Self { child, input, output, next: 1 };
        let init =
            c.request("initialize", json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"weld","version":"1"}}));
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
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], id);
        response
    }
    fn ok(&mut self, name: &str, args: Value) -> Value {
        let response = self.request("tools/call", json!({"name":name,"arguments":args}));
        let result = &response["result"];
        assert!(response["error"].is_null() && result["isError"] != true, "{name}: {response}");
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The points and triangles of the one mesh of `path`, by the indices as written.
fn mesh(path: &Path) -> (usize, Vec<[usize; 3]>) {
    let ext = path.extension().unwrap().to_str().unwrap();
    if ext == "obj" {
        let text = std::fs::read_to_string(path).unwrap();
        let points = text.lines().filter(|l| l.starts_with("v ")).count();
        let tris = text
            .lines()
            .filter(|l| l.starts_with("f "))
            .map(|l| {
                let k: Vec<usize> = l[2..].split_whitespace().map(|w| w.parse::<usize>().unwrap() - 1).collect();
                [k[0], k[1], k[2]]
            })
            .collect();
        return (points, tris);
    }
    let mut archive = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut model = String::new();
    archive.by_name("3D/3dmodel.model").unwrap().read_to_string(&mut model).unwrap();
    let attr = |line: &str, name: &str| {
        let at = line.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
        line[at..at + line[at..].find('"').unwrap()].parse::<usize>().unwrap()
    };
    let points = model.matches("<vertex ").count();
    let tris = model.lines().filter(|l| l.contains("<triangle ")).map(|l| [attr(l, "v1"), attr(l, "v2"), attr(l, "v3")]).collect();
    (points, tris)
}

/// Edges without exactly one triangle each way.
fn open_edges(tris: &[[usize; 3]]) -> usize {
    let mut directed: HashMap<(usize, usize), usize> = HashMap::new();
    for &[a, b, c] in tris {
        for e in [(a, b), (b, c), (c, a)] {
            *directed.entry(e).or_default() += 1;
        }
    }
    directed.iter().filter(|(&(a, b), &k)| k != 1 || directed.get(&(b, a)) != Some(&1)).count()
}

#[test]
fn export_tool_writes_a_box_and_a_cylinder_closed_by_their_indices() {
    let dir = crate::scratch::path("mcp-export-weld");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut c = Client::start();
    c.ok("doc_new", json!({}));
    c.ok("primitive", json!({"kind":"box","dx":10,"dy":10,"dz":10}));
    for format in ["obj", "3mf"] {
        let path = dir.join(format!("box.{format}"));
        let report = c.ok("export", json!({"format":format,"path":path}));
        assert_eq!(report["triangles"], 12, "{report}");
        let (points, tris) = mesh(&path);
        assert_eq!((points, tris.len(), open_edges(&tris)), (8, 12, 0), "{format}");
    }
    c.ok("doc_new", json!({}));
    c.ok("primitive", json!({"kind":"cylinder","r":6,"h":7}));
    for format in ["obj", "3mf"] {
        let path = dir.join(format!("rod.{format}"));
        let report = c.ok("export", json!({"format":format,"path":path}));
        let (_, tris) = mesh(&path);
        assert_eq!(report["triangles"].as_u64().unwrap() as usize, tris.len(), "{format}");
        assert_eq!(open_edges(&tris), 0, "{format}: closed across the seam");
        let volume = report["bodies"][0]["mesh_volume_mm3"].as_f64().unwrap();
        assert!((volume - std::f64::consts::PI * 36. * 7.).abs() < 0.01 * volume, "{volume}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
