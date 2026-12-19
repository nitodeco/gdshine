use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::*;

const RESPONSE_TIMEOUT: Duration = Duration::from_secs(10);

#[test]
fn converts_offsets_to_utf16_positions() {
	let text = "// é𝄞\nint a;\n";
	let index = LineIndex::new(text, Encoding::Utf16);

	assert_eq!(index.position(text.find('a').unwrap()), Position::new(1, 4));
	assert_eq!(index.position("// é𝄞".len()), Position::new(0, 6));
	assert_eq!(index.offset(Position::new(0, 6)), "// é𝄞".len());
	assert_eq!(index.offset(Position::new(1, 4)), text.find('a').unwrap());
	assert_eq!(index.offset(Position::new(9, 0)), text.len());
}

#[test]
fn converts_offsets_to_utf8_positions() {
	let text = "// é\nx";
	let index = LineIndex::new(text, Encoding::Utf8);

	assert_eq!(index.position(text.len() - 1), Position::new(1, 0));
	assert_eq!(index.position("// é".len()), Position::new(0, 5));
	assert_eq!(index.offset(Position::new(0, 99)), "// é".len());
}

#[test]
fn decodes_file_uris() {
	assert_eq!(
		path_from_uri("file:///home/me/my%20shader.gdshader"),
		Some(PathBuf::from("/home/me/my shader.gdshader"))
	);
	assert_eq!(
		path_from_uri("file:///c%3A/game/water.gdshader"),
		Some(PathBuf::from("c:/game/water.gdshader"))
	);
	assert_eq!(path_from_uri("untitled:Untitled-1"), None);
}

struct Client {
	connection: Connection,
	next_id: i32,
}

impl Client {
	fn request(&mut self, method: &str, params: Value) -> Value {
		self.next_id += 1;
		let id = RequestId::from(self.next_id);
		self.connection
			.sender
			.send(Message::Request(Request::new(id.clone(), method.to_owned(), params)))
			.unwrap();
		loop {
			match self.connection.receiver.recv_timeout(RESPONSE_TIMEOUT).unwrap() {
				Message::Response(response) if response.id == id => return response.response_result.unwrap(),
				_ => {}
			}
		}
	}

	fn notify(&self, method: &str, params: Value) {
		self.connection
			.sender
			.send(Message::Notification(Notification::new(method.to_owned(), params)))
			.unwrap();
	}

	fn diagnostics(&self) -> Value {
		loop {
			if let Message::Notification(notification) =
				self.connection.receiver.recv_timeout(RESPONSE_TIMEOUT).unwrap()
				&& notification.method == PublishDiagnostics::METHOD
			{
				return notification.params;
			}
		}
	}
}

fn start() -> (Client, thread::JoinHandle<Result<bool, String>>) {
	let (server_connection, client_connection) = Connection::memory();
	let handle = thread::spawn(move || serve(&server_connection));
	let mut client = Client {
		connection: client_connection,
		next_id: 0,
	};
	let result = client.request(
		"initialize",
		json!({ "capabilities": { "general": { "positionEncodings": ["utf-16"] } } }),
	);
	assert_eq!(result["capabilities"]["positionEncoding"], "utf-16");
	client.notify("initialized", json!({}));
	(client, handle)
}

fn stop(mut client: Client, handle: thread::JoinHandle<Result<bool, String>>) {
	client.request("shutdown", Value::Null);
	client.notify("exit", Value::Null);
	assert_eq!(handle.join().unwrap(), Ok(true));
}

#[test]
fn checks_formats_and_fixes_open_documents() {
	let (mut client, handle) = start();
	let uri = "file:///nowhere/test.gdshader";
	let text = "shader_type spatial;\nvoid fragment() {\n\tint unused = 1;\n\tALBEDO = vec3(1.0)\n}\n";
	client.notify(
		"textDocument/didOpen",
		json!({ "textDocument": { "uri": uri, "languageId": "gdshader", "version": 1, "text": text } }),
	);
	let published = client.diagnostics();
	assert_eq!(published["uri"], uri);
	assert_eq!(published["diagnostics"][0]["severity"], 1);

	let fixed_text = "shader_type spatial;\nvoid fragment() {\n\tint unused = 1;\n\tALBEDO = vec3(1.0);\n}\n";
	client.notify(
		"textDocument/didChange",
		json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": fixed_text }] }),
	);
	let published = client.diagnostics();
	assert_eq!(published["version"], 2);
	assert_eq!(published["diagnostics"][0]["code"], "unused-variable");
	assert_eq!(
		published["diagnostics"][0]["range"],
		json!({ "start": { "line": 2, "character": 5 }, "end": { "line": 2, "character": 11 } })
	);

	let actions = client.request(
		"textDocument/codeAction",
		json!({
			"textDocument": { "uri": uri },
			"range": { "start": { "line": 2, "character": 6 }, "end": { "line": 2, "character": 6 } },
			"context": { "diagnostics": [] }
		}),
	);
	assert_eq!(actions[0]["title"], "Remove unused variable");
	assert_eq!(actions[0]["kind"], "quickfix");
	assert_eq!(actions[1]["kind"], FIX_ALL_KIND);
	assert_eq!(
		actions[1]["edit"]["changes"][uri][0]["newText"],
		"shader_type spatial;\nvoid fragment() {\n\tALBEDO = vec3(1.0);\n}\n"
	);

	let unformatted = "shader_type spatial;\nvoid fragment(){ALBEDO=vec3(1.0);}\n";
	client.notify(
		"textDocument/didChange",
		json!({ "textDocument": { "uri": uri, "version": 3 }, "contentChanges": [{ "text": unformatted }] }),
	);
	let edits = client.request(
		"textDocument/formatting",
		json!({ "textDocument": { "uri": uri }, "options": { "tabSize": 4, "insertSpaces": false } }),
	);
	assert_eq!(
		edits[0]["newText"],
		"shader_type spatial;\n\nvoid fragment() {\n\tALBEDO = vec3(1.0);\n}\n"
	);

	stop(client, handle);
}

#[test]
fn checks_untitled_include_files_as_includes() {
	let (client, handle) = start();
	client.notify(
		"textDocument/didOpen",
		json!({ "textDocument": {
			"uri": "untitled:noise.gdshaderinc",
			"languageId": "gdshader",
			"version": 1,
			"text": "float noise(float seed) {\n\tint unused = 1;\n\treturn fract(seed);\n}\n",
		} }),
	);

	let diagnostics = client.diagnostics();
	let codes: Vec<&str> = diagnostics["diagnostics"]
		.as_array()
		.unwrap()
		.iter()
		.filter_map(|diagnostic| diagnostic["code"].as_str())
		.collect();
	assert_eq!(codes, ["unused-variable"]);
	stop(client, handle);
}

#[test]
fn refuses_requests_after_shutdown() {
	let (mut client, handle) = start();
	client.request("shutdown", Value::Null);
	let id = RequestId::from(99);
	client
		.connection
		.sender
		.send(Message::Request(Request::new(
			id.clone(),
			"textDocument/formatting".to_owned(),
			json!({}),
		)))
		.unwrap();

	let response = loop {
		match client.connection.receiver.recv_timeout(RESPONSE_TIMEOUT).unwrap() {
			Message::Response(response) if response.id == id => break response,
			_ => {}
		}
	};
	assert!(response.response_result.is_err());
	client.notify("exit", Value::Null);
	assert_eq!(handle.join().unwrap(), Ok(true));
}

#[test]
fn reports_exit_without_shutdown() {
	let (client, handle) = start();
	client.notify("exit", Value::Null);

	assert_eq!(handle.join().unwrap(), Ok(false));
}
