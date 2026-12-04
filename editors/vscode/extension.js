const vscode = require('vscode');
const path = require('path');
const fs = require('fs');
const { spawn } = require('child_process');

class FlowRustLspClient {
  constructor(binPath, diagnostics) {
    this.binPath = binPath;
    this.diagnostics = diagnostics;
    this.nextId = 1;
    this.pending = new Map();
    this.buffer = Buffer.alloc(0);
    this.proc = null;
  }

  start() {
    this.proc = spawn(this.binPath, [], { stdio: ['pipe', 'pipe', 'pipe'] });
    this.proc.stdout.on('data', (chunk) => this._onData(chunk));
    this.proc.on('error', (err) => {
      vscode.window.showWarningMessage(`FlowRust LSP no pudo iniciar (${this.binPath}): ${err.message}`);
    });
    return this.request('initialize', { processId: process.pid, rootUri: null, capabilities: {} });
  }

  stop() {
    if (this.proc) {
      this.notify('exit', {});
      this.proc.kill();
      this.proc = null;
    }
  }

  _send(payload) {
    if (!this.proc || !this.proc.stdin.writable) return;
    const json = JSON.stringify(payload);
    const frame = `Content-Length: ${Buffer.byteLength(json, 'utf8')}\r\n\r\n${json}`;
    this.proc.stdin.write(frame);
  }

  notify(method, params) {
    this._send({ jsonrpc: '2.0', method, params });
  }

  request(method, params) {
    const id = this.nextId++;
    return new Promise((resolve) => {
      this.pending.set(id, resolve);
      this._send({ jsonrpc: '2.0', id, method, params });
    });
  }

  _onData(chunk) {
    this.buffer = Buffer.concat([this.buffer, chunk]);
    while (true) {
      const sep = this.buffer.indexOf('\r\n\r\n');
      if (sep === -1) break;
      const header = this.buffer.slice(0, sep).toString('utf8');
      const match = /Content-Length:\s*(\d+)/i.exec(header);
      if (!match) break;
      const len = parseInt(match[1], 10);
      const total = sep + 4 + len;
      if (this.buffer.length < total) break;
      const body = this.buffer.slice(sep + 4, total).toString('utf8');
      this.buffer = this.buffer.slice(total);

      try {
        const msg = JSON.parse(body);
        if (msg.id !== undefined && this.pending.has(msg.id)) {
          const resolve = this.pending.get(msg.id);
          this.pending.delete(msg.id);
          resolve(msg.result);
        } else if (msg.method === 'textDocument/publishDiagnostics' && msg.params) {
          const uri = vscode.Uri.parse(msg.params.uri);
          const list = (msg.params.diagnostics || []).map((d) => {
            const range = new vscode.Range(
              d.range.start.line,
              d.range.start.character,
              d.range.end.line,
              d.range.end.character
            );
            return new vscode.Diagnostic(range, d.message, vscode.DiagnosticSeverity.Error);
          });
          this.diagnostics.set(uri, list);
        }
      } catch {
        // Ignorar frames JSON malformados
      }
    }
  }
}

async function applyFormatting(client, doc) {
  const edits = await client.request('textDocument/formatting', {
    textDocument: { uri: doc.uri.toString() },
    options: { tabSize: 4, insertSpaces: true },
  });
  if (!Array.isArray(edits)) return [];
  return edits.map((e) =>
    vscode.TextEdit.replace(
      new vscode.Range(e.range.start.line, e.range.start.character, e.range.end.line, e.range.end.character),
      e.newText
    )
  );
}

function resolveLspBinary(context) {
  const configured = vscode.workspace.getConfiguration('flowrust').get('lsp.path', 'flowrust-lsp');
  if (configured && configured !== 'flowrust-lsp') {
    return configured;
  }
  const latestName = process.platform === 'win32' ? 'flowrust-lsp-latest.exe' : 'flowrust-lsp-latest';
  const exeName = process.platform === 'win32' ? 'flowrust-lsp.exe' : 'flowrust-lsp';
  const latestBundled = path.join(context.extensionPath, 'bin', latestName);
  const bundled = path.join(context.extensionPath, 'bin', exeName);

  const hasLatest = fs.existsSync(latestBundled);
  const hasBundled = fs.existsSync(bundled);
  if (hasLatest && hasBundled) {
    return fs.statSync(latestBundled).mtimeMs >= fs.statSync(bundled).mtimeMs ? latestBundled : bundled;
  }
  if (hasLatest) return latestBundled;
  if (hasBundled) return bundled;
  return configured;
}

function activate(context) {
  const diagnostics = vscode.languages.createDiagnosticCollection('flowrust');
  const binPath = resolveLspBinary(context);
  const client = new FlowRustLspClient(binPath, diagnostics);
  client.start();

  const syncDoc = (doc) => {
    if (doc.languageId !== 'flowrust') return;
    client.notify('textDocument/didOpen', {
      textDocument: { uri: doc.uri.toString(), languageId: 'flowrust', version: doc.version, text: doc.getText() },
    });
  };

  vscode.workspace.textDocuments.forEach(syncDoc);

  context.subscriptions.push(
    diagnostics,
    vscode.workspace.onDidOpenTextDocument(syncDoc),
    vscode.workspace.onDidChangeTextDocument((ev) => {
      if (ev.document.languageId !== 'flowrust') return;
      client.notify('textDocument/didChange', {
        textDocument: { uri: ev.document.uri.toString(), version: ev.document.version },
        contentChanges: [{ text: ev.document.getText() }],
      });
    }),
    vscode.languages.registerCompletionItemProvider(
      'flowrust',
      {
        async provideCompletionItems(doc) {
          const items = await client.request('textDocument/completion', {
            textDocument: { uri: doc.uri.toString() },
          });
          if (!Array.isArray(items)) return [];
          return items.map((it) => {
            const ci = new vscode.CompletionItem(it.label);
            ci.detail = it.detail;
            return ci;
          });
        },
      },
      '@',
      '.'
    ),
    vscode.languages.registerHoverProvider('flowrust', {
      async provideHover(doc, pos) {
        const res = await client.request('textDocument/hover', {
          textDocument: { uri: doc.uri.toString() },
          position: { line: pos.line, character: pos.character },
        });
        if (!res || !res.contents) return null;
        return new vscode.Hover(new vscode.MarkdownString(res.contents.value || ''));
      },
    }),
    vscode.languages.registerDefinitionProvider('flowrust', {
      async provideDefinition(doc, pos) {
        const res = await client.request('textDocument/definition', {
          textDocument: { uri: doc.uri.toString() },
          position: { line: pos.line, character: pos.character },
        });
        if (!res || !res.uri || !res.range) return null;
        return new vscode.Location(
          vscode.Uri.parse(res.uri),
          new vscode.Range(res.range.start.line, res.range.start.character, res.range.end.line, res.range.end.character)
        );
      },
    }),
    vscode.languages.registerRenameProvider('flowrust', {
      async provideRenameEdits(doc, pos, newName) {
        const res = await client.request('textDocument/rename', {
          textDocument: { uri: doc.uri.toString() },
          position: { line: pos.line, character: pos.character },
          newName,
        });
        if (!res || !res.changes) return null;
        const wsEdit = new vscode.WorkspaceEdit();
        for (const [targetUri, edits] of Object.entries(res.changes)) {
          const parsedUri = vscode.Uri.parse(targetUri);
          const vsEdits = (edits || []).map((e) =>
            vscode.TextEdit.replace(
              new vscode.Range(e.range.start.line, e.range.start.character, e.range.end.line, e.range.end.character),
              e.newText
            )
          );
          wsEdit.set(parsedUri, vsEdits);
        }
        return wsEdit;
      },
    }),
    vscode.languages.registerDocumentFormattingEditProvider('flowrust', {
      provideDocumentFormattingEdits(doc) {
        return applyFormatting(client, doc);
      },
    }),
    vscode.commands.registerCommand('flowrust.formatAndOrganize', async () => {
      const editor = vscode.window.activeTextEditor;
      if (!editor || editor.document.languageId !== 'flowrust') return;
      const edits = await applyFormatting(client, editor.document);
      if (!edits.length) return;
      const wsEdit = new vscode.WorkspaceEdit();
      wsEdit.set(editor.document.uri, edits);
      await vscode.workspace.applyEdit(wsEdit);
    }),
    { dispose: () => client.stop() }
  );
}

function deactivate() {}

module.exports = { activate, deactivate };
