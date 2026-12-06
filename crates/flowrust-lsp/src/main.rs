mod server;

use std::io::{self, BufRead, BufReader, Write};

use serde_json::{Value, json};
use server::{
    LspState, compute_code_actions, compute_completions_at, compute_definition,
    compute_diagnostics_for_uri, compute_document_symbols, compute_formatting_edits,
    compute_hover_with_state, compute_inlay_hints, compute_project_overview, compute_references,
    compute_rename, compute_signature_help, uri_to_path,
};

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();
    let mut state = LspState::default();

    while let Ok(Some(msg)) = read_lsp_message(&mut reader) {
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let id = msg.get("id").cloned();

        match method {
            "initialize" => {
                if let Some(root_uri) = msg.pointer("/params/rootUri").and_then(Value::as_str) {
                    state.root_dir = uri_to_path(root_uri);
                }
                if let Some(req_id) = id {
                    let resp = json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "result": {
                            "capabilities": {
                                "textDocumentSync": 1,
                                "completionProvider": { "triggerCharacters": ["@", ".", "("] },
                                "signatureHelpProvider": { "triggerCharacters": ["(", ","] },
                                "inlayHintProvider": true,
                                "hoverProvider": true,
                                "definitionProvider": true,
                                "referencesProvider": true,
                                "documentSymbolProvider": true,
                                "codeActionProvider": true,
                                "renameProvider": true,
                                "documentFormattingProvider": true
                            },
                            "serverInfo": {
                                "name": "flowrust-lsp",
                                "version": "0.2.0"
                            }
                        }
                    });
                    let _ = write_lsp_message(&mut writer, &resp);
                }
            }
            "shutdown" => {
                if let Some(req_id) = id {
                    let _ = write_lsp_message(
                        &mut writer,
                        &json!({ "jsonrpc": "2.0", "id": req_id, "result": Value::Null }),
                    );
                }
            }
            "exit" => break,
            "textDocument/didOpen" => {
                if let Some(params) = msg.get("params")
                    && let Some(doc) = params.get("textDocument")
                    && let (Some(uri), Some(text)) = (
                        doc.get("uri").and_then(Value::as_str),
                        doc.get("text").and_then(Value::as_str),
                    )
                {
                    state.documents.insert(uri.to_string(), text.to_string());
                    publish_diags(&state, &mut writer, uri, text);
                }
            }
            "textDocument/didChange" => {
                if let Some(params) = msg.get("params")
                    && let Some(uri) = params
                        .get("textDocument")
                        .and_then(|d| d.get("uri"))
                        .and_then(Value::as_str)
                    && let Some(text) = params
                        .get("contentChanges")
                        .and_then(Value::as_array)
                        .and_then(|arr| arr.last())
                        .and_then(|c| c.get("text"))
                        .and_then(Value::as_str)
                {
                    state.documents.insert(uri.to_string(), text.to_string());
                    publish_diags(&state, &mut writer, uri, text);
                }
            }
            "textDocument/completion" => {
                if let Some(req_id) = id {
                    let uri = msg
                        .pointer("/params/textDocument/uri")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let line = msg
                        .pointer("/params/position/line")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    let ch = msg
                        .pointer("/params/position/character")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    let text = state.documents.get(uri).map(String::as_str).unwrap_or("");
                    let items = compute_completions_at(&state, uri, text, line, ch);
                    let _ = write_lsp_message(
                        &mut writer,
                        &json!({ "jsonrpc": "2.0", "id": req_id, "result": items }),
                    );
                }
            }
            "textDocument/hover" => {
                if let Some(req_id) = id {
                    let uri = msg
                        .pointer("/params/textDocument/uri")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let line = msg
                        .pointer("/params/position/line")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    let ch = msg
                        .pointer("/params/position/character")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    let text = state.documents.get(uri).map(String::as_str).unwrap_or("");
                    let result =
                        compute_hover_with_state(&state, uri, text, line, ch).unwrap_or(Value::Null);
                    let _ = write_lsp_message(
                        &mut writer,
                        &json!({ "jsonrpc": "2.0", "id": req_id, "result": result }),
                    );
                }
            }
            "textDocument/definition" => {
                if let Some(req_id) = id {
                    let uri = msg
                        .pointer("/params/textDocument/uri")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let line = msg
                        .pointer("/params/position/line")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    let ch = msg
                        .pointer("/params/position/character")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    let text = state.documents.get(uri).map(String::as_str).unwrap_or("");
                    let result =
                        compute_definition(&state, uri, text, line, ch).unwrap_or(Value::Null);
                    let _ = write_lsp_message(
                        &mut writer,
                        &json!({ "jsonrpc": "2.0", "id": req_id, "result": result }),
                    );
                }
            }
            "textDocument/rename" => {
                if let Some(req_id) = id {
                    let uri = msg
                        .pointer("/params/textDocument/uri")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let line = msg
                        .pointer("/params/position/line")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    let ch = msg
                        .pointer("/params/position/character")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    let new_name = msg
                        .pointer("/params/newName")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let text = state.documents.get(uri).map(String::as_str).unwrap_or("");
                    let result = compute_rename(&state, uri, text, line, ch, new_name)
                        .unwrap_or(Value::Null);
                    let _ = write_lsp_message(
                        &mut writer,
                        &json!({ "jsonrpc": "2.0", "id": req_id, "result": result }),
                    );
                }
            }
            "textDocument/formatting" => {
                if let Some(req_id) = id {
                    let uri = msg
                        .pointer("/params/textDocument/uri")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let text = state.documents.get(uri).map(String::as_str).unwrap_or("");
                    let edits = compute_formatting_edits(text);
                    let _ = write_lsp_message(
                        &mut writer,
                        &json!({ "jsonrpc": "2.0", "id": req_id, "result": edits }),
                    );
                }
            }
            "textDocument/documentSymbol" => {
                if let Some(req_id) = id {
                    let uri = msg
                        .pointer("/params/textDocument/uri")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let text = state.documents.get(uri).map(String::as_str).unwrap_or("");
                    let symbols = compute_document_symbols(text);
                    let _ = write_lsp_message(
                        &mut writer,
                        &json!({ "jsonrpc": "2.0", "id": req_id, "result": symbols }),
                    );
                }
            }
            "textDocument/references" => {
                if let Some(req_id) = id {
                    let uri = msg
                        .pointer("/params/textDocument/uri")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let line = msg
                        .pointer("/params/position/line")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    let ch = msg
                        .pointer("/params/position/character")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    let text = state.documents.get(uri).map(String::as_str).unwrap_or("");
                    let refs = compute_references(&state, uri, text, line, ch);
                    let _ = write_lsp_message(
                        &mut writer,
                        &json!({ "jsonrpc": "2.0", "id": req_id, "result": refs }),
                    );
                }
            }
            "textDocument/codeAction" => {
                if let Some(req_id) = id {
                    let uri = msg
                        .pointer("/params/textDocument/uri")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let line = msg
                        .pointer("/params/range/start/line")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    let text = state.documents.get(uri).map(String::as_str).unwrap_or("");
                    let actions = compute_code_actions(uri, text, line);
                    let _ = write_lsp_message(
                        &mut writer,
                        &json!({ "jsonrpc": "2.0", "id": req_id, "result": actions }),
                    );
                }
            }
            "textDocument/signatureHelp" => {
                if let Some(req_id) = id {
                    let uri = msg
                        .pointer("/params/textDocument/uri")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let line = msg
                        .pointer("/params/position/line")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    let ch = msg
                        .pointer("/params/position/character")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    let text = state.documents.get(uri).map(String::as_str).unwrap_or("");
                    let result =
                        compute_signature_help(&state, uri, text, line, ch).unwrap_or(Value::Null);
                    let _ = write_lsp_message(
                        &mut writer,
                        &json!({ "jsonrpc": "2.0", "id": req_id, "result": result }),
                    );
                }
            }
            "textDocument/inlayHint" => {
                if let Some(req_id) = id {
                    let uri = msg
                        .pointer("/params/textDocument/uri")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let text = state.documents.get(uri).map(String::as_str).unwrap_or("");
                    let hints = compute_inlay_hints(&state, uri, text);
                    let _ = write_lsp_message(
                        &mut writer,
                        &json!({ "jsonrpc": "2.0", "id": req_id, "result": hints }),
                    );
                }
            }
            "flowrust/projectOverview" => {
                if let Some(req_id) = id {
                    let uri = msg
                        .pointer("/params/uri")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let text = state.documents.get(uri).map(String::as_str).unwrap_or("");
                    let overview = compute_project_overview(&state, uri, text);
                    let _ = write_lsp_message(
                        &mut writer,
                        &json!({ "jsonrpc": "2.0", "id": req_id, "result": overview }),
                    );
                }
            }
            _ => {
                if let Some(req_id) = id {
                    let _ = write_lsp_message(
                        &mut writer,
                        &json!({ "jsonrpc": "2.0", "id": req_id, "result": Value::Null }),
                    );
                }
            }
        }
    }
}

fn publish_diags<W: Write>(state: &LspState, writer: &mut W, uri: &str, text: &str) {
    let diags = compute_diagnostics_for_uri(state, uri, text);
    let notif = json!({
        "jsonrpc": "2.0",
        "method": "textDocument/publishDiagnostics",
        "params": {
            "uri": uri,
            "diagnostics": diags
        }
    });
    let _ = write_lsp_message(writer, &notif);
}

fn read_lsp_message<R: BufRead>(reader: &mut R) -> io::Result<Option<Value>> {
    let mut content_length: Option<usize> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(len_str) = trimmed.strip_prefix("Content-Length:") {
            content_length = len_str.trim().parse::<usize>().ok();
        }
    }

    let len = content_length.unwrap_or(0);
    if len == 0 {
        return Ok(None);
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    let val = serde_json::from_slice(&buf).ok();
    Ok(val)
}

fn write_lsp_message<W: Write>(writer: &mut W, msg: &Value) -> io::Result<()> {
    let body = serde_json::to_string(msg)?;
    write!(writer, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    writer.flush()
}
