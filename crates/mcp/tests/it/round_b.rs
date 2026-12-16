//! Round B: `topology`'s `limit`, and the rows `select` returns.

use qymcad_mcp::tools::Registry;
use serde_json::{json, Value};

fn call(r: &mut Registry, name: &str, args: Value) -> Value {
    let content = r.call(name, args).unwrap().unwrap();
    serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap()
}

fn block() -> Registry {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane":"XY", "name":"profile"}));
    call(&mut r, "sketch_add", json!({"sketch":"profile", "entities":[{"type":"rect", "w":10, "h":10}]}));
    call(&mut r, "extrude", json!({"sketch":"profile", "height":5, "name":"stock"}));
    r
}

/// `limit` takes any number, as in the release before: one past the body's rows returns every row and omits none, a
/// small one says how many it left out, and the description names the default alone.
#[test]
fn topology_limit_takes_any_number_as_before() {
    let mut r = block();
    for limit in [10000, 10001, 1_000_000_000_000_u64] {
        let all = call(&mut r, "topology", json!({"limit": limit, "adjacency": true}));
        assert_eq!((all["faces"].as_array().unwrap().len(), all["edges"].as_array().unwrap().len()), (6, 12), "{limit}");
        assert!(all.get("faces_omitted").is_none() && all.get("edges_omitted").is_none(), "{limit}");
    }
    let small = call(&mut r, "topology", json!({"limit": 2}));
    assert_eq!((small["faces"].as_array().unwrap().len(), small["faces_omitted"].clone()), (2, json!(4)));

    let docs = Registry::new().markdown();
    let topology = docs.split_once("\n## topology\n").unwrap().1.split("\n## ").next().unwrap();
    assert!(topology.contains("(default 60)"), "{topology}");
}

/// `select` returns the rows of the ids it found, each once and in the order of the ids, as `topology` lists them.
#[test]
fn select_returns_the_topology_rows_of_what_it_found() {
    let mut r = block();
    let topology = call(&mut r, "topology", json!({}));
    for el in ["faces", "edges"] {
        let ids: Vec<&str> = topology[el].as_array().unwrap().iter().map(|row| row["id"].as_str().unwrap()).collect();
        // Every id, last to first, the first one twice: the answer is the rows of `topology`, once each, in id order.
        let mut asked = ids.clone();
        asked.reverse();
        asked.push(ids[0]);
        let selected = call(&mut r, "select", json!({el: asked}));
        assert_eq!(selected["count"], json!(ids.len()));
        assert_eq!(selected[el], topology[el], "{el}");
    }
}
