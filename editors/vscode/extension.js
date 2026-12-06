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
        async provideCompletionItems(doc, pos) {
          const items = await client.request('textDocument/completion', {
            textDocument: { uri: doc.uri.toString() },
            position: { line: pos.line, character: pos.character },
          });
          if (!Array.isArray(items)) return [];
          return items.map((it) => {
            const ci = new vscode.CompletionItem(it.label, it.kind);
            ci.detail = it.detail;
            return ci;
          });
        },
      },
      '@',
      '.',
      '('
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
    vscode.languages.registerDocumentSymbolProvider('flowrust', {
      async provideDocumentSymbols(doc) {
        const res = await client.request('textDocument/documentSymbol', {
          textDocument: { uri: doc.uri.toString() },
        });
        if (!Array.isArray(res)) return [];
        const toSymbol = (s) => {
          const r = new vscode.Range(s.range.start.line, s.range.start.character, s.range.end.line, s.range.end.character);
          const sr = new vscode.Range(
            s.selectionRange.start.line,
            s.selectionRange.start.character,
            s.selectionRange.end.line,
            s.selectionRange.end.character
          );
          const sym = new vscode.DocumentSymbol(s.name, s.detail || '', s.kind || vscode.SymbolKind.Function, r, sr);
          if (Array.isArray(s.children)) {
            sym.children = s.children.map(toSymbol);
          }
          return sym;
        };
        return res.map(toSymbol);
      },
    }),
    vscode.languages.registerReferenceProvider('flowrust', {
      async provideReferences(doc, pos) {
        const res = await client.request('textDocument/references', {
          textDocument: { uri: doc.uri.toString() },
          position: { line: pos.line, character: pos.character },
        });
        if (!Array.isArray(res)) return [];
        return res.map(
          (loc) =>
            new vscode.Location(
              vscode.Uri.parse(loc.uri),
              new vscode.Range(loc.range.start.line, loc.range.start.character, loc.range.end.line, loc.range.end.character)
            )
        );
      },
    }),
    vscode.languages.registerCodeActionsProvider('flowrust', {
      async provideCodeActions(doc, range) {
        const res = await client.request('textDocument/codeAction', {
          textDocument: { uri: doc.uri.toString() },
          range: {
            start: { line: range.start.line, character: range.start.character },
            end: { line: range.end.line, character: range.end.character },
          },
        });
        if (!Array.isArray(res)) return [];
        return res.map((a) => {
          const action = new vscode.CodeAction(a.title, vscode.CodeActionKind.QuickFix);
          if (a.edit && a.edit.changes) {
            const wsEdit = new vscode.WorkspaceEdit();
            for (const [targetUri, edits] of Object.entries(a.edit.changes)) {
              wsEdit.set(
                vscode.Uri.parse(targetUri),
                (edits || []).map((e) =>
                  vscode.TextEdit.replace(
                    new vscode.Range(e.range.start.line, e.range.start.character, e.range.end.line, e.range.end.character),
                    e.newText
                  )
                )
              );
            }
            action.edit = wsEdit;
          }
          return action;
        });
      },
    }),
    vscode.languages.registerSignatureHelpProvider(
      'flowrust',
      {
        async provideSignatureHelp(doc, pos) {
          const res = await client.request('textDocument/signatureHelp', {
            textDocument: { uri: doc.uri.toString() },
            position: { line: pos.line, character: pos.character },
          });
          if (!res || !Array.isArray(res.signatures) || !res.signatures.length) return null;
          const sh = new vscode.SignatureHelp();
          sh.activeSignature = res.activeSignature || 0;
          sh.activeParameter = res.activeParameter || 0;
          sh.signatures = res.signatures.map((s) => {
            const info = new vscode.SignatureInformation(s.label);
            info.parameters = (s.parameters || []).map((p) => new vscode.ParameterInformation(p.label));
            return info;
          });
          return sh;
        },
      },
      '(',
      ','
    ),
    vscode.languages.registerInlayHintsProvider('flowrust', {
      async provideInlayHints(doc) {
        const res = await client.request('textDocument/inlayHint', {
          textDocument: { uri: doc.uri.toString() },
        });
        if (!Array.isArray(res)) return [];
        return res.map((h) => {
          const hint = new vscode.InlayHint(
            new vscode.Position(h.position.line, h.position.character),
            h.label,
            vscode.InlayHintKind.Type
          );
          hint.paddingLeft = Boolean(h.paddingLeft);
          hint.paddingRight = h.paddingRight !== false;
          return hint;
        });
      },
    }),
    vscode.commands.registerCommand('flowrust.restartLsp', async () => {
      client.stop();
      client.binPath = resolveLspBinary(context);
      await client.start();
      vscode.workspace.textDocuments.forEach(syncDoc);
      vscode.window.showInformationMessage('FlowRust LSP server reiniciado.');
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
    registerExplorerAndCli(context, client),
    { dispose: () => client.stop() }
  );
}

function registerExplorerAndCli(context, client) {
  const explorer = new FlowRustExplorerProvider(client);
  const treeView = vscode.window.createTreeView('flowrust.projectExplorer', { treeDataProvider: explorer });

  const devStatus = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 50);
  devStatus.text = '$(flame) FlowRust Dev';
  devStatus.tooltip = 'Iniciar servidor FlowRust con recarga en vivo';
  devStatus.command = 'flowrust.runDev';
  devStatus.show();

  const scalarStatus = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 49);
  scalarStatus.text = '$(globe) Scalar /docs';
  scalarStatus.tooltip = 'Abrir documentación interactiva Scalar UI';
  scalarStatus.command = 'flowrust.openScalar';
  scalarStatus.show();

  const runCliInTerminal = (subcmd) => {
    const folder = vscode.workspace.workspaceFolders && vscode.workspace.workspaceFolders[0];
    const cwd = folder ? folder.uri.fsPath : undefined;
    const term = vscode.window.terminals.find((t) => t.name === 'FlowRust') || vscode.window.createTerminal({ name: 'FlowRust', cwd });
    term.show();
    term.sendText(subcmd);
  };

  return vscode.Disposable.from(
    treeView,
    devStatus,
    scalarStatus,
    vscode.workspace.onDidSaveTextDocument((doc) => {
      if (doc.languageId === 'flowrust') explorer.refresh();
    }),
    vscode.commands.registerCommand('flowrust.refreshExplorer', () => explorer.refresh()),
    vscode.commands.registerCommand('flowrust.openLocation', async (uriStr, line) => {
      const doc = await vscode.workspace.openTextDocument(vscode.Uri.parse(uriStr));
      const ed = await vscode.window.showTextDocument(doc);
      const pos = new vscode.Position(line || 0, 0);
      ed.selection = new vscode.Selection(pos, pos);
      ed.revealRange(new vscode.Range(pos, pos), vscode.TextEditorRevealType.InCenter);
    }),
    vscode.commands.registerCommand('flowrust.runDev', () => runCliInTerminal('flowrust dev src/main.fr')),
    vscode.commands.registerCommand('flowrust.runTests', () => runCliInTerminal('flowrust test src/main.fr')),
    vscode.commands.registerCommand('flowrust.checkProject', () => runCliInTerminal('flowrust check src/main.fr')),
    vscode.commands.registerCommand('flowrust.openScalar', () => vscode.env.openExternal(vscode.Uri.parse('http://127.0.0.1:3000/docs'))),
    vscode.commands.registerCommand('flowrust.newVerticalSlice', async () => {
      const feature = await vscode.window.showInputBox({ prompt: 'Nombre del recurso / slice (ej. products, orders)' });
      if (!feature) return;
      const folder = vscode.workspace.workspaceFolders && vscode.workspace.workspaceFolders[0];
      if (!folder) return;
      const slug = feature.trim().toLowerCase().replace(/[^a-z0-9_]/g, '_');
      const pascal = slug.split('_').filter(Boolean).map((p) => p[0].toUpperCase() + p.slice(1)).join('');
      const base = path.join(folder.uri.fsPath, 'src', 'features', slug);
      fs.mkdirSync(path.join(base, 'requests'), { recursive: true });
      fs.mkdirSync(path.join(base, 'responses'), { recursive: true });

      const reqPath = path.join(base, 'requests', `create_${slug}_request.fr`);
      const resPath = path.join(base, 'responses', `${slug}_response.fr`);
      const routePath = path.join(base, `create_${slug}.fr`);

      fs.writeFileSync(reqPath, `struct Create${pascal}Dto {\n    @not_empty\n    name: string\n}\n\nvalidator Create${pascal}Validator for Create${pascal}Dto {\n    rule_for(name).not_empty().min_len(3)\n}\n`);
      fs.writeFileSync(resPath, `struct ${pascal}ResponseDto {\n    id: long\n    name: string\n}\n`);
      fs.writeFileSync(routePath, `@group("/api/v1/${slug}")\nmod create_${slug}_route {\n    @post("/")\n    async fn create_${slug}(state: AppState, dto: Validated[Create${pascal}Dto]): ApiCreated[${pascal}ResponseDto] {\n        return created(${pascal}ResponseDto { id: 1, name: dto.name })\n    }\n}\n`);

      const doc = await vscode.workspace.openTextDocument(routePath);
      await vscode.window.showTextDocument(doc);
      explorer.refresh();
      vscode.window.showInformationMessage(`Vertical Slice '${slug}' creado. Recuerda importarlo en src/main.fr.`);
    })
  );
}

class FlowRustExplorerProvider {
  constructor(client) {
    this.client = client;
    this._onDidChangeTreeData = new vscode.EventEmitter();
    this.onDidChangeTreeData = this._onDidChangeTreeData.event;
  }

  refresh() {
    this._onDidChangeTreeData.fire();
  }

  getTreeItem(el) {
    return el;
  }

  async getChildren(element) {
    const active = vscode.window.activeTextEditor?.document;
    const targetDoc = active && active.languageId === 'flowrust'
      ? active
      : vscode.workspace.textDocuments.find((d) => d.languageId === 'flowrust');
    const uri = targetDoc ? targetDoc.uri.toString() : '';

    if (!element) {
      return [
        this._cat('Endpoints', 'endpoints', vscode.TreeItemCollapsibleState.Expanded),
        this._cat('Entidades', 'entities', vscode.TreeItemCollapsibleState.Collapsed),
        this._cat('Validators', 'validators', vscode.TreeItemCollapsibleState.Collapsed),
        this._cat('Tests', 'tests', vscode.TreeItemCollapsibleState.Collapsed),
      ];
    }

    const overview = (await this.client.request('flowrust/projectOverview', { uri })) || {};
    if (element.contextValue === 'endpoints') {
      const groups = new Map();
      for (const ep of overview.endpoints || []) {
        if (!groups.has(ep.group)) groups.set(ep.group, []);
        groups.get(ep.group).push(ep);
      }
      return Array.from(groups.entries()).map(([group, eps]) => {
        const item = new vscode.TreeItem(`${group} (${eps.length})`, vscode.TreeItemCollapsibleState.Expanded);
        item.contextValue = 'endpointGroup';
        item._children = eps.map((ep) => this._leaf(`${ep.method} ${ep.path}`, ep.name, ep.uri, ep.line, 'symbol-method'));
        return item;
      });
    }
    if (element.contextValue === 'endpointGroup') return element._children || [];
    if (element.contextValue === 'entities') {
      return (overview.entities || []).map((e) => this._leaf(e.name, `tabla: ${e.table}`, e.uri, e.line, 'symbol-class'));
    }
    if (element.contextValue === 'validators') {
      return (overview.validators || []).map((v) => this._leaf(v.name, `for ${v.target}`, v.uri, v.line, 'shield'));
    }
    if (element.contextValue === 'tests') {
      return (overview.tests || []).map((t) => this._leaf(t.name, 'test', t.uri, t.line, 'beaker'));
    }
    return [];
  }

  _cat(label, ctx, state) {
    const item = new vscode.TreeItem(label, state);
    item.contextValue = ctx;
    return item;
  }

  _leaf(label, desc, uri, line, iconName) {
    const item = new vscode.TreeItem(label, vscode.TreeItemCollapsibleState.None);
    item.description = desc;
    item.iconPath = new vscode.ThemeIcon(iconName);
    item.command = { command: 'flowrust.openLocation', title: 'Ir al código', arguments: [uri, line] };
    return item;
  }
}

function deactivate() {}

module.exports = { activate, deactivate };
