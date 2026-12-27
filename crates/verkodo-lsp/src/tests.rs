// SPDX-License-Identifier: AGPL-3.0-or-later
//! The server against a client in memory: diagnostics, hover, definition, outline.

use super::*;
use std::time::Duration;

const SOURCE: &str = "module m\n\
concept c {\n  label en \"C\"\n  params lean \"(x : ℝ)\"\n  variant p { label en \"positive\" lean \"0 < x\" }\n}\n\
theorem t {\n  label en \"T\"\n  params lean \"(x : ℝ)\"\n  statement lean \"c x → Real.sqrt x = x\"\n}\n\
path w { step c step t step missing }\n";

struct Client {
    conn: Connection,
    next: i64,
}

impl Client {
    /// A client and the server it talks to, over two pipes.
    fn start() -> (Self, std::thread::JoinHandle<Result<(), Error>>) {
        let (server_in, client_out) = std::io::pipe().unwrap();
        let (client_in, server_out) = std::io::pipe().unwrap();
        let server = std::thread::spawn(move || run(Connection::new(server_in, server_out)));
        (Client { conn: Connection::new(client_in, client_out), next: 0 }, server)
    }

    /// The answer to a request.
    fn ask(&mut self, method: &str, params: Value) -> Result<Value, Failure> {
        self.next += 1;
        let id = Id::Number(self.next);
        self.conn.outgoing.send(&Message::Request { id: id.clone(), method: method.into(), params }).unwrap();
        loop {
            match self.conn.incoming.recv_timeout(Duration::from_secs(10)).unwrap() {
                Message::Response { id: answered, result } if answered.as_ref() == Some(&id) => return result,
                _ => {}
            }
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.ask(method, params).unwrap()
    }

    fn notify(&self, method: &str, params: Value) {
        self.conn.outgoing.send(&Message::Notification { method: method.into(), params }).unwrap();
    }

    /// The next diagnostics published for `uri`.
    fn diagnostics(&self, uri: &str) -> Vec<Value> {
        loop {
            if let Message::Notification { method, params } =
                self.conn.incoming.recv_timeout(Duration::from_secs(10)).unwrap()
                && method == "textDocument/publishDiagnostics"
                && params["uri"] == uri
            {
                return params["diagnostics"].as_array().unwrap().clone();
            }
        }
    }
}

/// The position of the `nth` occurrence of `word` in SOURCE, plus `shift` characters.
fn pos(word: &str, nth: usize, shift: usize) -> Value {
    let at = SOURCE.match_indices(word).nth(nth).unwrap().0;
    let line = SOURCE[..at].matches('\n').count();
    let col: usize = SOURCE[SOURCE[..at].rfind('\n').map_or(0, |i| i + 1)..at].chars().map(char::len_utf16).sum();
    json!({ "line": line, "character": col + shift })
}

#[test]
fn diagnostics_hover_definition_and_outline() {
    let (mut client, server) = Client::start();
    // No workspace folder: only the open file counts. No Lean.
    let init = client
        .request("initialize", json!({ "capabilities": {}, "initializationOptions": { "lang": "en", "lean": false } }));
    assert_eq!(init["capabilities"]["hoverProvider"], true);
    client.notify("initialized", json!({}));

    let dir = std::env::temp_dir().join(format!("verkodo lsp {}", std::process::id()));
    let uri = path_to_uri(&dir.join("m.vk"));
    assert!(uri.contains("verkodo%20lsp"), "{uri}");
    client.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "verkodo", "version": 1, "text": SOURCE } }),
    );
    let diags = client.diagnostics(&uri);
    let missing =
        diags.iter().find(|d| d["message"].as_str().unwrap().contains("missing")).expect("an error for `missing`");
    assert_eq!(missing["severity"], 1);
    assert_eq!(missing["range"]["start"], pos("missing", 0, 0));

    let at = |word: &str, nth: usize, shift: usize| json!({ "textDocument": { "uri": uri }, "position": pos(word, nth, shift) });
    // Hover on a concept used in a formula: the card as Markdown.
    let hover = client.request("textDocument/hover", at("c x →", 0, 0));
    let text = hover["contents"]["value"].as_str().unwrap();
    assert!(text.starts_with("**Concept: C**"), "{text}");
    assert!(text.contains("`0 < x`"), "{text}");
    assert_eq!(hover["range"]["start"], pos("c x →", 0, 0));
    // Hover on a parameter, behind a non-ASCII character (UTF-16 columns).
    let hover = client.request("textDocument/hover", at("x → Real", 0, 0));
    assert_eq!(hover["contents"]["value"], "```lean\nx : ℝ\n```");
    // A Lean name before Lean has checked.
    let hover = client.request("textDocument/hover", at("Real.sqrt", 0, 2));
    assert!(hover["contents"]["value"].as_str().unwrap().contains("once Lean has checked"), "{hover}");
    // Definition of a step: the declaration of `c`.
    let def = client.request("textDocument/definition", at("step c", 0, 5));
    assert_eq!(def["uri"], uri.as_str());
    assert_eq!(def["range"]["start"], pos("c {", 0, 0));
    // Nothing at a keyword.
    assert_eq!(client.request("textDocument/hover", at("module", 0, 1)), Value::Null);
    // Outline.
    let outline = client.request("textDocument/documentSymbol", json!({ "textDocument": { "uri": uri } }));
    let names: Vec<&str> = outline.as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["c – C", "p – positive", "t – T", "w"]);

    // A change that fixes the error clears the diagnostic.
    let fixed = SOURCE.replace(" step missing", "");
    client.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": fixed }] }),
    );
    let diags = client.diagnostics(&uri);
    assert!(diags.iter().all(|d| !d["message"].as_str().unwrap().contains("missing")), "{diags:?}");

    // Formatting: nothing to do without tabs; with a tab in the indentation, spaces instead.
    let format = json!({ "textDocument": { "uri": uri }, "options": { "tabSize": 2, "insertSpaces": true } });
    assert_eq!(client.request("textDocument/formatting", format.clone()), json!([]));
    let tabbed = fixed.replacen("\n  ", "\n\t", 1);
    client.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 3 }, "contentChanges": [{ "text": tabbed }] }),
    );
    let edits = client.request("textDocument/formatting", format);
    assert_eq!(edits[0]["newText"], fixed.as_str());

    client.request("shutdown", Value::Null);
    client.notify("exit", Value::Null);
    server.join().unwrap().unwrap();
}

#[test]
fn positions_and_uris() {
    let text = "aε\n𝔸b";
    assert_eq!(position(text, text.find('b').unwrap()), json!({ "line": 1, "character": 2 }));
    assert_eq!(offset(text, 1, 2), text.find('b').unwrap());
    assert_eq!(offset(text, 0, 99), text.find('\n').unwrap());
    let path = Path::new("/tmp/a b/ü.vk");
    assert_eq!(uri_to_path(&path_to_uri(path)).as_deref(), Some(path));
}

#[test]
fn formats_in_the_way_of_writing_asked_for() {
    let (mut client, server) = Client::start();
    let options = json!({ "lang": "en", "lean": false, "style": "indentation" });
    client.request("initialize", json!({ "capabilities": {}, "initializationOptions": options }));
    client.notify("initialized", json!({}));
    let uri = path_to_uri(&std::env::temp_dir().join(format!("verkodo-fmt-{}/m.vk", std::process::id())));
    let open = |text: &str, version: i32| json!({ "textDocument": { "uri": uri, "languageId": "verkodo", "version": version, "text": text } });
    client.notify("textDocument/didOpen", open("module m\nconcept c {\n  variant p { lean \"0 < 1\" }\n}\n", 1));
    let format = json!({ "textDocument": { "uri": uri }, "options": { "tabSize": 2, "insertSpaces": true } });
    let edits = client.request("textDocument/formatting", format.clone());
    assert_eq!(edits[0]["newText"], "module m\nconcept c\n  variant p\n    lean 0 < 1\n");
    // A file with errors is left alone, and the editor learns why.
    client.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": "module m\nconcept c {" }] }),
    );
    let refused = client.ask("textDocument/formatting", format).unwrap_err();
    assert_eq!(refused.code, rpc::REQUEST_FAILED);
    assert!(refused.message.contains("has errors"));
    client.request("shutdown", Value::Null);
    client.notify("exit", Value::Null);
    server.join().unwrap().unwrap();
}

#[test]
fn follows_the_life_cycle_of_the_protocol() {
    let (mut client, server) = Client::start();
    // Before `initialize`: requests are refused, notifications dropped.
    client.notify("textDocument/didOpen", json!({}));
    assert_eq!(client.ask("textDocument/hover", json!({})).unwrap_err().code, rpc::SERVER_NOT_INITIALIZED);
    client.request("initialize", json!({ "capabilities": {}, "initializationOptions": { "lean": false } }));
    client.notify("initialized", json!({}));
    assert_eq!(client.ask("initialize", json!({})).unwrap_err().code, rpc::INVALID_REQUEST);
    assert_eq!(client.ask("workspace/symbol", json!({})).unwrap_err().code, rpc::METHOD_NOT_FOUND);
    client.notify("$/setTrace", json!({ "value": "off" }));
    // After `shutdown` only `exit`.
    assert_eq!(client.request("shutdown", Value::Null), Value::Null);
    assert_eq!(client.ask("textDocument/hover", json!({})).unwrap_err().code, rpc::INVALID_REQUEST);
    client.notify("exit", Value::Null);
    server.join().unwrap().unwrap();
}

/// What the server says to `input`, and how it ends.
fn session(input: &str) -> (Vec<Message>, Result<(), String>) {
    let (client_in, server_out) = std::io::pipe().unwrap();
    let end = run(Connection::new(std::io::Cursor::new(input.to_owned()), server_out)).map_err(|e| e.to_string());
    let client = Connection::new(client_in, std::io::sink());
    (client.incoming.iter().collect(), end)
}

#[test]
fn ends_with_the_connection() {
    let framed = |body: &str| format!("Content-Length: {}\r\n\r\n{body}", body.len());
    let initialize =
        framed(r#"{"jsonrpc":"2.0","id":"a","method":"initialize","params":{"initializationOptions":{"lean":false}}}"#);
    let exit = framed(r#"{"jsonrpc":"2.0","method":"exit"}"#);
    let shutdown = framed(r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#);

    // The client goes away.
    let (said, end) = session(&initialize);
    assert!(matches!(&said[..], [Message::Response { id: Some(Id::Text(id)), result: Ok(_) }] if id == "a"));
    assert_eq!(end, Ok(()));
    assert_eq!(session(&format!("{initialize}{shutdown}")).1, Ok(()));
    assert_eq!(session(""), (vec![], Ok(())));
    // `exit` ends the server at once, and is an error without `shutdown`.
    assert_eq!(session(&format!("{initialize}{shutdown}{exit}no header")).1, Ok(()));
    assert!(session(&format!("{initialize}{exit}")).1.is_err());
    assert!(session(&exit).1.is_err());
    // A message that is not JSON is answered, and the next one read; a broken header ends the server.
    let (said, end) = session(&format!("{}{initialize}{shutdown}Content-Length: x\r\n\r\n", framed("{")));
    assert!(matches!(&said[0], Message::Response { id: None, result: Err(e) } if e.code == rpc::PARSE_ERROR));
    assert_eq!(said.len(), 3);
    assert!(end.unwrap_err().contains("malformed header"));
}
