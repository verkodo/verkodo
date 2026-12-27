// SPDX-License-Identifier: AGPL-3.0-or-later
//! JSON-RPC 2.0 as the Language Server Protocol sends it (specification 3.17, "Base Protocol"): each message a header
//! of `Name: value` lines ending in `\r\n`, an empty line, and as many bytes of JSON as `Content-Length` says.
//!
//! A thread reads the messages into a queue without a limit, so the client never waits for the server to read; what the
//! server sends is written at once, by whoever sends it.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use serde_json::{Value, json};

/// The longest line of a header that is read; the known ones take less than 100 bytes.
const MAX_HEADER_LINE: u64 = 4096;

/// Error codes of JSON-RPC and of the protocol (`ErrorCodes`, `LSPErrorCodes`).
pub(crate) const PARSE_ERROR: i32 = -32700;
pub(crate) const INVALID_REQUEST: i32 = -32600;
pub(crate) const METHOD_NOT_FOUND: i32 = -32601;
pub(crate) const SERVER_NOT_INITIALIZED: i32 = -32002;
pub(crate) const REQUEST_FAILED: i32 = -32803;

/// What a request is answered by: an integer or a string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Id {
    Number(i64),
    Text(String),
}

impl Id {
    fn read(value: &Value) -> Option<Self> {
        match value {
            Value::Number(n) => n.as_i64().map(Id::Number),
            Value::String(s) => Some(Id::Text(s.clone())),
            _ => None,
        }
    }

    fn to_json(&self) -> Value {
        match self {
            Id::Number(n) => json!(n),
            Id::Text(s) => json!(s),
        }
    }
}

/// Why a request was not answered with a result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Failure {
    pub code: i32,
    pub message: String,
}

impl Failure {
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Failure { code, message: message.into() }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Message {
    Request {
        id: Id,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
    /// Without an id: to a message whose id could not be read.
    Response {
        id: Option<Id>,
        result: Result<Value, Failure>,
    },
}

impl Message {
    /// The message in `body`; if there is none, the answer JSON-RPC asks for.
    fn parse(body: &[u8]) -> Result<Self, Message> {
        let refuse = |id, code, why: String| Message::Response { id, result: Err(Failure { code, message: why }) };
        let mut value: Value =
            serde_json::from_slice(body).map_err(|e| refuse(None, PARSE_ERROR, format!("not JSON: {e}")))?;
        let id = value.get("id").map(Id::read);
        let params = value.get_mut("params").map(Value::take).unwrap_or_default();
        match (value.get("method").and_then(Value::as_str), id) {
            (Some(method), None) => Ok(Message::Notification { method: method.into(), params }),
            (Some(method), Some(Some(id))) => Ok(Message::Request { id, method: method.into(), params }),
            (Some(_), Some(None)) => {
                Err(refuse(None, INVALID_REQUEST, "the id is neither an integer nor a string".into()))
            }
            (None, Some(id)) if value.get("result").is_some() || value.get("error").is_some() => {
                let result = match value.get("error") {
                    Some(e) => Err(Failure {
                        code: e["code"].as_i64().and_then(|c| i32::try_from(c).ok()).unwrap_or_default(),
                        message: e["message"].as_str().unwrap_or_default().into(),
                    }),
                    None => Ok(value["result"].take()),
                };
                Ok(Message::Response { id, result })
            }
            (None, id) => Err(refuse(id.flatten(), INVALID_REQUEST, "neither a request nor a response".into())),
        }
    }

    fn to_json(&self) -> Value {
        // `params` must be an object or an array, or be left out.
        let call = |method: &str, params: &Value| match params {
            Value::Null => json!({ "jsonrpc": "2.0", "method": method }),
            params => json!({ "jsonrpc": "2.0", "method": method, "params": params }),
        };
        match self {
            Message::Request { id, method, params } => {
                let mut value = call(method, params);
                value["id"] = id.to_json();
                value
            }
            Message::Notification { method, params } => call(method, params),
            Message::Response { id, result } => {
                let id = id.as_ref().map(Id::to_json);
                match result {
                    Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                    Err(e) => {
                        json!({ "jsonrpc": "2.0", "id": id, "error": { "code": e.code, "message": e.message } })
                    }
                }
            }
        }
    }
}

fn invalid(why: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why.into())
}

/// The bytes of the next message; none at the end of the input. After an error the next message cannot be found.
fn read_body(input: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut length: Option<u64> = None;
    let mut first = true;
    loop {
        let mut line = Vec::new();
        input.by_ref().take(MAX_HEADER_LINE).read_until(b'\n', &mut line)?;
        if line.is_empty() && first {
            return Ok(None);
        }
        first = false;
        let shown = String::from_utf8_lossy(&line[..line.len().min(80)]).into_owned();
        let Some(line) = line.strip_suffix(b"\r\n") else {
            return Err(if line.ends_with(b"\n") || line.len() as u64 == MAX_HEADER_LINE {
                invalid(format!("malformed header: {shown:?}"))
            } else {
                io::Error::new(io::ErrorKind::UnexpectedEof, "the input ends within a header")
            });
        };
        if line.is_empty() {
            break;
        }
        let (name, value) = std::str::from_utf8(line)
            .ok()
            .and_then(|line| line.split_once(':'))
            .ok_or_else(|| invalid(format!("malformed header: {shown:?}")))?;
        let value = value.trim();
        if name.eq_ignore_ascii_case("Content-Length") {
            let number = value.bytes().all(|b| b.is_ascii_digit()).then(|| value.parse().ok()).flatten();
            if length.is_some() || number.is_none() {
                return Err(invalid(format!("malformed header: {shown:?}")));
            }
            length = number;
        } else if name.eq_ignore_ascii_case("Content-Type") {
            // `utf8` for clients older than version 3 of the protocol.
            let charset = value.split(';').find_map(|part| part.trim().strip_prefix("charset="));
            let charset = charset.unwrap_or("utf-8").trim_matches('"');
            if !["utf-8", "utf8"].iter().any(|known| charset.eq_ignore_ascii_case(known)) {
                return Err(invalid(format!("the charset {charset} is not read, only utf-8")));
            }
        }
    }
    let length = length.ok_or_else(|| invalid("a header without Content-Length"))?;
    // Not reserved beforehand: the memory grows with what comes, not with what the header claims.
    let mut body = Vec::new();
    input.by_ref().take(length).read_to_end(&mut body)?;
    if (body.len() as u64) < length {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the input ends within a message"));
    }
    Ok(Some(body))
}

/// Where messages to the client go; clones write to the same place, one message after the other.
#[derive(Clone)]
pub(crate) struct Outgoing(Arc<Mutex<dyn Write + Send>>);

impl std::fmt::Debug for Outgoing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Outgoing")
    }
}

impl Outgoing {
    pub fn send(&self, message: &Message) -> io::Result<()> {
        let body = message.to_json().to_string();
        let mut output = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        output.write_all(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes())?;
        output.flush()
    }
}

/// The two directions of a connection with a client.
#[derive(Debug)]
pub struct Connection {
    pub(crate) incoming: Receiver<Message>,
    pub(crate) outgoing: Outgoing,
    reader: JoinHandle<io::Result<()>>,
}

impl Connection {
    /// Reads messages from `input` until it ends or the client says `exit`, and writes to `output`.
    pub fn new(input: impl Read + Send + 'static, output: impl Write + Send + 'static) -> Self {
        let outgoing = Outgoing(Arc::new(Mutex::new(output)));
        let (sender, incoming) = mpsc::channel();
        let answers = outgoing.clone();
        let reader = std::thread::spawn(move || {
            let mut input = BufReader::new(input);
            while let Some(body) = read_body(&mut input)? {
                match Message::parse(&body) {
                    Ok(message) => {
                        let exit = matches!(&message, Message::Notification { method, .. } if method == "exit");
                        // Nobody listens any more, or nothing comes after it.
                        if sender.send(message).is_err() || exit {
                            break;
                        }
                    }
                    // Its end is known, so the next message is read all the same.
                    Err(answer) => answers.send(&answer)?,
                }
            }
            Ok(())
        });
        Connection { incoming, outgoing, reader }
    }

    /// The connection of a server that an editor started: standard input and output.
    pub fn stdio() -> Self {
        Self::new(io::stdin(), io::stdout())
    }

    /// Why the messages ended; to be called when they have.
    pub(crate) fn end(self) -> io::Result<()> {
        self.reader.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bodies(mut input: &[u8]) -> (Vec<String>, io::Result<()>) {
        let mut out = Vec::new();
        loop {
            match read_body(&mut input) {
                Ok(Some(body)) => out.push(String::from_utf8(body).unwrap()),
                Ok(None) => return (out, Ok(())),
                Err(e) => return (out, Err(e)),
            }
        }
    }

    #[test]
    fn reads_the_header_as_the_specification_has_it() {
        // The example of the specification, 3.17.
        let example = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"textDocument/completion\",\"params\":{}}";
        let one = format!("Content-Length: {}\r\n\r\n{example}", example.len());
        let (read, end) = bodies(format!("{one}{one}").as_bytes());
        assert_eq!(read, [example, example]);
        end.unwrap();
        // The other field, other letters, no space; the length counts bytes, not characters.
        let (read, end) = bodies(
            "content-length:4\r\nContent-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n\"ü\"\
             Content-Type: application/vscode-jsonrpc; charset=utf8\r\nContent-Length: 0\r\nX-Other: a: b\r\n\r\n"
                .as_bytes(),
        );
        assert_eq!(read, ["\"ü\"", ""]);
        end.unwrap();
        assert!(bodies(b"").1.is_ok());
    }

    #[test]
    fn refuses_broken_headers() {
        use io::ErrorKind::{InvalidData, UnexpectedEof};
        let long = format!("X: {}\r\n", "a".repeat(5000));
        for (input, kind) in [
            ("\r\n{}", InvalidData),
            ("Content-Type: text/plain\r\n\r\n{}", InvalidData),
            ("Content-Length: 2\n\n{}", InvalidData),
            ("Content-Length 2\r\n\r\n{}", InvalidData),
            ("Content-Length: two\r\n\r\n{}", InvalidData),
            ("Content-Length: \r\n\r\n{}", InvalidData),
            ("Content-Length: -2\r\n\r\n{}", InvalidData),
            ("Content-Length: +2\r\n\r\n{}", InvalidData),
            ("Content-Length: 99999999999999999999\r\n\r\n{}", InvalidData),
            ("Content-Length: 2\r\nContent-Length: 3\r\n\r\n{}", InvalidData),
            ("Content-Length: 2\r\nContent-Type: a; charset=utf-16\r\n\r\n{}", InvalidData),
            (long.as_str(), InvalidData),
            ("Content-Len", UnexpectedEof),
            ("Content-Length: 2\r\n", UnexpectedEof),
            ("Content-Length: 3\r\n\r\n{}", UnexpectedEof),
            ("Content-Length: 18446744073709551615\r\n\r\n{}", UnexpectedEof),
        ] {
            let (read, end) = bodies(input.as_bytes());
            assert!(read.is_empty(), "{input:?}");
            assert_eq!(end.unwrap_err().kind(), kind, "{input:?}");
        }
        let (read, end) = bodies(b"\xff\xfe: 1\r\n\r\n");
        assert!(read.is_empty() && end.is_err());
    }

    #[test]
    fn tells_requests_notifications_and_responses_apart() {
        let parse = |text: &str| Message::parse(text.as_bytes());
        for (text, id) in [("3", Id::Number(3)), ("\"3\"", Id::Text("3".into())), ("-1", Id::Number(-1))] {
            for params in ["", ",\"params\":null"] {
                let text = format!("{{\"jsonrpc\":\"2.0\",\"id\":{text},\"method\":\"shutdown\"{params}}}");
                let request = Message::Request { id: id.clone(), method: "shutdown".into(), params: Value::Null };
                assert_eq!(parse(&text), Ok(request));
            }
        }
        assert_eq!(
            parse(r#"{"jsonrpc":"2.0","method":"exit"}"#),
            Ok(Message::Notification { method: "exit".into(), params: Value::Null })
        );
        assert_eq!(
            parse(r#"{"jsonrpc":"2.0","id":1,"result":null}"#),
            Ok(Message::Response { id: Some(Id::Number(1)), result: Ok(Value::Null) })
        );
        assert_eq!(
            parse(r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"no"}}"#),
            Ok(Message::Response { id: None, result: Err(Failure::new(PARSE_ERROR, "no")) })
        );
        for (text, id, code) in [
            ("{", None, PARSE_ERROR),
            ("", None, PARSE_ERROR),
            ("[]", None, INVALID_REQUEST),
            ("{}", None, INVALID_REQUEST),
            (r#"{"id":7}"#, Some(Id::Number(7)), INVALID_REQUEST),
            (r#"{"id":7,"method":1}"#, Some(Id::Number(7)), INVALID_REQUEST),
            (r#"{"id":1.5,"method":"hover"}"#, None, INVALID_REQUEST),
        ] {
            let Err(Message::Response { id: answered, result: Err(e) }) = parse(text) else { panic!("{text}") };
            assert_eq!((answered, e.code), (id, code), "{text}");
        }
        assert!(Message::parse(b"{\"method\":\"\xff\"}").is_err());
    }

    #[test]
    fn writes_what_it_reads() {
        let messages = [
            Message::Request { id: Id::Text("ü".into()), method: "m".into(), params: json!({ "a": ["ε", 1] }) },
            Message::Notification { method: "n".into(), params: Value::Null },
            Message::Response { id: Some(Id::Number(1)), result: Ok(Value::Null) },
            Message::Response { id: None, result: Err(Failure::new(PARSE_ERROR, "why")) },
        ];
        let (input, output) = io::pipe().unwrap();
        let outgoing = Outgoing(Arc::new(Mutex::new(output)));
        for message in &messages {
            outgoing.send(message).unwrap();
        }
        drop(outgoing);
        let connection = Connection::new(input, io::sink());
        assert_eq!(connection.incoming.iter().collect::<Vec<_>>(), messages);
        connection.end().unwrap();

        let bytes = |message: &Message| message.to_json().to_string();
        assert_eq!(bytes(&messages[1]), r#"{"jsonrpc":"2.0","method":"n"}"#);
        assert_eq!(bytes(&messages[2]), r#"{"id":1,"jsonrpc":"2.0","result":null}"#);
    }
}
