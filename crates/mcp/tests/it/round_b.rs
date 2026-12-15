//! Round B: the upper bound of `topology`'s `limit`.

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

/// Before this round `limit` took any number, and a call with a huge one walked the whole body for it. A limit up to the
/// bound is answered as before, one past it is refused with the bound in the message, and the description says it.
#[test]
fn topology_limit_has_an_upper_bound_that_the_refusal_and_the_description_name() {
    let mut r = block();
    let at_bound = call(&mut r, "topology", json!({"limit": 10000, "adjacency": true}));
    assert_eq!((at_bound["faces"].as_array().unwrap().len(), at_bound["edges"].as_array().unwrap().len()), (6, 12));
    assert!(at_bound.get("faces_omitted").is_none());
    for limit in [10001, 1_000_000_000_000_u64] {
        let error = r.call("topology", json!({"limit": limit})).unwrap().unwrap_err();
        assert!(error.contains(&format!("`limit` is {limit}, at most 10000")), "{error}");
    }
    // A refusal changes nothing and costs nothing: the next call is answered.
    let small = call(&mut r, "topology", json!({"limit": 2}));
    assert_eq!((small["faces"].as_array().unwrap().len(), small["faces_omitted"].clone()), (2, json!(4)));

    let docs = Registry::new().markdown();
    let topology = docs.split_once("\n## topology\n").unwrap().1.split("\n## ").next().unwrap();
    assert!(topology.contains("default 60, at most 10000"), "{topology}");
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
