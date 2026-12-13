import * as vscode from 'vscode';
import * as path from 'path';
import * as cp from 'child_process';
import { LodeLSPClient, LspDiagnostic } from './lsp';

let diagnosticCollection: vscode.DiagnosticCollection;
let statusBarItem: vscode.StatusBarItem;
let decorationType: vscode.TextEditorDecorationType;
let lspClient: LodeLSPClient | undefined;
let outputChannel: vscode.OutputChannel;

interface ConventionViolation {
  path: string;
  expected_name: string;
}

interface DiagFinding {
  rule: string;
  severity: string;
  message: string;
  locations?: Array<{ path: string; line?: number; column?: number }>;
  suppressed?: boolean;
}

export function activate(context: vscode.ExtensionContext): void {
  outputChannel = vscode.window.createOutputChannel('LODE');
  context.subscriptions.push(outputChannel);

  diagnosticCollection = vscode.languages.createDiagnosticCollection('lode');
  context.subscriptions.push(diagnosticCollection);

  statusBarItem = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 100);
  statusBarItem.command = 'lode.status';
  context.subscriptions.push(statusBarItem);

  decorationType = vscode.window.createTextEditorDecorationType({
    backgroundColor: 'rgba(255, 100, 100, 0.12)',
    isWholeLine: true,
    overviewRulerColor: 'rgba(255, 100, 100, 0.6)',
    overviewRulerLane: vscode.OverviewRulerLane.Right,
  });
  context.subscriptions.push(decorationType);

  registerCommands(context);
  registerProviders(context);
  registerEventHandlers(context);

  void startLspIfEnabled(context);
  void updateStatus();
  void runDiagnostics();
}

function getBinaryPath(): string {
  return vscode.workspace.getConfiguration('lode').get<string>('binaryPath', 'lode');
}

function getWorkspaceRoot(): string | undefined {
  return vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
}

function getLodeConfigDir(): vscode.Uri | undefined {
  const folders = vscode.workspace.workspaceFolders;
  if (!folders || folders.length === 0) return undefined;
  return vscode.Uri.joinPath(folders[0].uri, '.lode');
}

async function startLspIfEnabled(context: vscode.ExtensionContext): Promise<void> {
  const enabled = vscode.workspace.getConfiguration('lode').get<boolean>('enableLsp', true);
  if (!enabled) return;

  lspClient = new LodeLSPClient({
    binaryPath: getBinaryPath(),
    onDiagnostics: (uriStr, diags) => {
      try {
        const uri = vscode.Uri.parse(uriStr);
        const mapped = diags.map((d) => toVscodeDiagnostic(d));
        diagnosticCollection.set(uri, mapped);
        const editor = vscode.window.activeTextEditor;
        if (editor && editor.document.uri.toString() === uri.toString()) {
          updateDecorations(editor);
        }
      } catch {
        // ignore invalid URIs
      }
    },
  });
  context.subscriptions.push(lspClient);

  try {
    const rootUri = vscode.workspace.workspaceFolders?.[0]?.uri.toString();
    await lspClient.initialize(rootUri);
    for (const doc of vscode.workspace.textDocuments) {
      if (doc.uri.scheme === 'file') {
        lspClient.didOpenTextDocument(doc.uri.toString(), doc.languageId, doc.getText());
      }
    }
  } catch (err: any) {
    outputChannel.appendLine(`[lode-lsp] failed to start: ${err.message}`);
  }
}

function toVscodeDiagnostic(d: LspDiagnostic): vscode.Diagnostic {
  const start = new vscode.Position(d.range.start.line, d.range.start.character);
  const end = new vscode.Position(d.range.end.line, Math.max(d.range.end.character, d.range.start.character + 1));
  const severity = d.severity === 1
    ? vscode.DiagnosticSeverity.Error
    : d.severity === 2
      ? vscode.DiagnosticSeverity.Warning
      : vscode.DiagnosticSeverity.Information;
  const diag = new vscode.Diagnostic(new vscode.Range(start, end), d.message, severity);
  diag.source = d.source ?? 'lode';
  return diag;
}

function registerCommands(context: vscode.ExtensionContext): void {
  context.subscriptions.push(
    vscode.commands.registerCommand('lode.check', () => runLodeCheck()),
    vscode.commands.registerCommand('lode.fix', () => runLodeFix()),
    vscode.commands.registerCommand('lode.scan', () => runLodeScan()),
    vscode.commands.registerCommand('lode.audit', () => runLodeAudit()),
    vscode.commands.registerCommand('lode.undo', () => runLodeUndo()),
    vscode.commands.registerCommand('lode.journal', () => runLodeJournal()),
    vscode.commands.registerCommand('lode.packDryRun', () => runPackDryRun()),
    vscode.commands.registerCommand('lode.packApply', () => runPackApply()),
    vscode.commands.registerCommand('lode.configOrigin', () => runConfigOrigin()),
    vscode.commands.registerCommand('lode.init', () => runLodeInit()),
    vscode.commands.registerCommand('lode.sync', () => runLodeSync()),
    vscode.commands.registerCommand('lode.status', () => showStatus()),
  );
}

function registerProviders(context: vscode.ExtensionContext): void {
  const selector: vscode.DocumentSelector = { scheme: 'file' };

  context.subscriptions.push(
    vscode.languages.registerCodeActionsProvider(selector, {
      async provideCodeActions(document) {
        if (!lspClient?.isReady()) return [];
        const rawActions = await lspClient.codeActions(document.uri.toString());
        const actions: vscode.CodeAction[] = [];
        for (const item of rawActions) {
          const action = new vscode.CodeAction(
            item.title ?? 'LODE Quick Fix',
            vscode.CodeActionKind.QuickFix,
          );
          if (item.edit?.changes) {
            const wsEdit = new vscode.WorkspaceEdit();
            for (const [uriStr, edits] of Object.entries<any[]>(item.edit.changes)) {
              const targetUri = vscode.Uri.parse(uriStr);
              for (const e of edits) {
                const range = new vscode.Range(
                  e.range.start.line,
                  e.range.start.character,
                  e.range.end.line,
                  e.range.end.character,
                );
                wsEdit.replace(targetUri, range, e.newText ?? '');
              }
            }
            action.edit = wsEdit;
          } else if (Array.isArray(item.edit?.documentChanges)) {
            const wsEdit = new vscode.WorkspaceEdit();
            for (const change of item.edit.documentChanges) {
              if (change.kind === 'rename' && change.oldUri && change.newUri) {
                wsEdit.renameFile(vscode.Uri.parse(change.oldUri), vscode.Uri.parse(change.newUri));
              }
            }
            action.edit = wsEdit;
          }
          actions.push(action);
        }
        return actions;
      },
    }),

    vscode.languages.registerHoverProvider(selector, {
      async provideHover(document, position) {
        if (!lspClient?.isReady()) return undefined;
        const res = await lspClient.hover(document.uri.toString(), position.line, position.character);
        if (!res?.contents?.value) return undefined;
        return new vscode.Hover(new vscode.MarkdownString(res.contents.value));
      },
    }),

    vscode.languages.registerDocumentSymbolProvider(selector, {
      async provideDocumentSymbols(document) {
        if (!lspClient?.isReady()) return [];
        const symbols = await lspClient.documentSymbols(document.uri.toString());
        return symbols.map((sym: any) => {
          const r = sym.location?.range;
          const range = r
            ? new vscode.Range(r.start.line, r.start.character, r.end.line, r.end.character)
            : new vscode.Range(0, 0, 0, 0);
          return new vscode.SymbolInformation(
            sym.name ?? '',
            vscode.SymbolKind.Function,
            '',
            new vscode.Location(document.uri, range),
          );
        });
      },
    }),
  );
}

function registerEventHandlers(context: vscode.ExtensionContext): void {
  context.subscriptions.push(
    vscode.workspace.onDidOpenTextDocument((doc) => {
      if (doc.uri.scheme === 'file' && lspClient?.isReady()) {
        lspClient.didOpenTextDocument(doc.uri.toString(), doc.languageId, doc.getText());
      }
    }),
    vscode.workspace.onDidChangeTextDocument((e) => {
      if (e.document.uri.scheme === 'file' && lspClient?.isReady()) {
        lspClient.didChangeTextDocument(e.document.uri.toString(), e.document.version, e.document.getText());
      }
      if (e.document === vscode.window.activeTextEditor?.document) {
        updateDecorations(e.document);
      }
    }),
    vscode.workspace.onDidSaveTextDocument((doc) => {
      if (doc.uri.scheme === 'file' && lspClient?.isReady()) {
        lspClient.didSaveTextDocument(doc.uri.toString(), doc.getText());
      }
      if (doc.uri.fsPath.includes('.lode')) {
        void runDiagnostics();
      }
    }),
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration('lode')) {
        void updateStatus();
        void runDiagnostics();
      }
    }),
    vscode.window.onDidChangeActiveTextEditor((editor) => {
      if (editor) updateDecorations(editor);
    }),
  );
}

function execLode(args: string[]): Promise<string> {
  return new Promise((resolve, reject) => {
    const binary = getBinaryPath();
    const options: cp.ExecFileOptionsWithStringEncoding = {
      cwd: getWorkspaceRoot(),
      maxBuffer: 10 * 1024 * 1024,
      encoding: 'utf8',
    };
    cp.execFile(binary, args, options, (error, stdout, stderr) => {
      if (error && !stdout) {
        reject(new Error(stderr || error.message));
      } else {
        resolve(stdout || stderr);
      }
    });
  });
}

async function runLodeCheck(): Promise<void> {
  await vscode.window.withProgress(
    { location: vscode.ProgressLocation.Notification, title: 'LODE: Checking conventions...' },
    async () => {
      try {
        const output = await execLode(['check', '--output', 'json']);
        parseAndShowConventionCheck(output);
      } catch (err: any) {
        vscode.window.showErrorMessage(`LODE check failed: ${err.message}`);
      }
    },
  );
}

async function runLodeFix(): Promise<void> {
  await vscode.window.withProgress(
    { location: vscode.ProgressLocation.Notification, title: 'LODE: Fixing conventions (journaled)...' },
    async () => {
      try {
        const output = await execLode(['check', '--fix', '--output', 'json']);
        parseAndShowConventionCheck(output);
        const choice = await vscode.window.showInformationMessage('LODE convention fixes applied.', 'Undo');
        if (choice === 'Undo') {
          await runLodeUndo();
        }
      } catch (err: any) {
        vscode.window.showErrorMessage(`LODE fix failed: ${err.message}`);
      }
    },
  );
}

async function runLodeScan(): Promise<void> {
  await vscode.window.withProgress(
    { location: vscode.ProgressLocation.Notification, title: 'LODE: Scanning secrets...' },
    async () => {
      try {
        const output = await execLode(['scan', 'secrets', '--output', 'json']);
        outputChannel.clear();
        outputChannel.appendLine('LODE Secret Scan Results');
        outputChannel.appendLine('='.repeat(40));
        const parsed = JSON.parse(output);
        const findings: DiagFinding[] = parsed.findings ?? [];
        const active = findings.filter((f) => !f.suppressed);
        if (active.length === 0) {
          outputChannel.appendLine(`Clean (${parsed.stats?.files_checked ?? 0} files, ${parsed.stats?.cached_hits ?? 0} cached).`);
        } else {
          for (const f of active) {
            const loc = f.locations?.[0];
            outputChannel.appendLine(`[${f.rule}] ${loc?.path ?? '<unknown>'}:${loc?.line ?? 0} — ${f.message}`);
          }
        }
        outputChannel.show();
      } catch (err: any) {
        vscode.window.showErrorMessage(`LODE scan failed: ${err.message}`);
      }
    },
  );
}

async function runLodeAudit(): Promise<void> {
  try {
    const output = await execLode(['audit', '--json']);
    outputChannel.clear();
    outputChannel.appendLine(output);
    outputChannel.show();
  } catch (err: any) {
    vscode.window.showErrorMessage(`LODE audit failed: ${err.message}`);
  }
}

async function runLodeUndo(): Promise<void> {
  try {
    const output = await execLode(['undo', '--format', 'json']);
    const data = JSON.parse(output);
    vscode.window.showInformationMessage(`LODE undone ${data.txn_id}: reverted ${data.reverted} op(s).`);
    void runDiagnostics();
  } catch (err: any) {
    vscode.window.showErrorMessage(`LODE undo failed: ${err.message}`);
  }
}

async function runLodeJournal(): Promise<void> {
  try {
    const output = await execLode(['journal', 'list', '--format', 'json']);
    const txns: Array<{ id: string; status: string; cmd: string; ops: any[] }> = JSON.parse(output);
    if (txns.length === 0) {
      vscode.window.showInformationMessage('No journal transactions found.');
      return;
    }
    const picked = await vscode.window.showQuickPick(
      txns.map((t) => ({
        label: t.id,
        description: `${t.status} (${t.ops.length} ops)`,
        detail: t.cmd,
      })),
      { placeHolder: 'Select a journal transaction to undo (Esc to cancel)' },
    );
    if (picked) {
      const undoOut = await execLode(['undo', picked.label, '--format', 'json']);
      const data = JSON.parse(undoOut);
      vscode.window.showInformationMessage(`Undone ${data.txn_id}: reverted ${data.reverted} op(s).`);
    }
  } catch (err: any) {
    vscode.window.showErrorMessage(`LODE journal failed: ${err.message}`);
  }
}

async function runPackDryRun(): Promise<void> {
  const picked = await vscode.window.showOpenDialog({
    canSelectFolders: true,
    canSelectFiles: false,
    canSelectMany: false,
    openLabel: 'Select Pack Directory (lode-pack.toml)',
  });
  if (!picked?.[0]) return;
  try {
    const output = await execLode(['pack', 'dry-run', picked[0].fsPath]);
    outputChannel.clear();
    outputChannel.appendLine(output);
    outputChannel.show();
  } catch (err: any) {
    vscode.window.showErrorMessage(`LODE pack dry-run failed: ${err.message}`);
  }
}

async function runPackApply(): Promise<void> {
  const picked = await vscode.window.showOpenDialog({
    canSelectFolders: true,
    canSelectFiles: false,
    canSelectMany: false,
    openLabel: 'Select Pack Directory (lode-pack.toml)',
  });
  if (!picked?.[0]) return;
  const confirm = await vscode.window.showWarningMessage(
    `Apply pack from ${picked[0].fsPath} and approve its declared capabilities?`,
    'Approve & Apply',
    'Cancel',
  );
  if (confirm !== 'Approve & Apply') return;
  try {
    const output = await execLode(['pack', 'apply', picked[0].fsPath, '--approve', '--output', 'json']);
    const data = JSON.parse(output);
    vscode.window.showInformationMessage(
      `Applied pack ${data.pack_id} v${data.version} (${data.files_written?.length ?? 0} file(s)).`,
    );
  } catch (err: any) {
    vscode.window.showErrorMessage(`LODE pack apply failed: ${err.message}`);
  }
}

async function runConfigOrigin(): Promise<void> {
  try {
    const output = await execLode(['config', 'show', '--origin']);
    outputChannel.clear();
    outputChannel.appendLine(output);
    outputChannel.show();
  } catch (err: any) {
    vscode.window.showErrorMessage(`LODE config origin failed: ${err.message}`);
  }
}

async function runLodeInit(): Promise<void> {
  const folder = vscode.workspace.workspaceFolders?.[0];
  if (!folder) {
    vscode.window.showErrorMessage('No workspace folder open.');
    return;
  }
  const name = await vscode.window.showInputBox({
    prompt: 'Project name',
    value: path.basename(folder.uri.fsPath),
  });
  if (!name) return;
  const profile = await vscode.window.showQuickPick(['core/bare', 'core/rust', 'core/python', 'core/node'], {
    placeHolder: 'Select a LODE scaffold profile',
  });
  if (!profile) return;
  await vscode.window.withProgress(
    { location: vscode.ProgressLocation.Notification, title: 'LODE: Initializing project...' },
    async () => {
      try {
        await execLode(['init', name, '--profile', profile]);
        vscode.window.showInformationMessage(`LODE initialized (${profile}).`);
        void updateStatus();
        void runDiagnostics();
      } catch (err: any) {
        vscode.window.showErrorMessage(`LODE init failed: ${err.message}`);
      }
    },
  );
}

async function runLodeSync(): Promise<void> {
  await vscode.window.withProgress(
    { location: vscode.ProgressLocation.Notification, title: 'LODE: Syncing templates...' },
    async () => {
      try {
        await execLode(['sync']);
        vscode.window.showInformationMessage('LODE templates synced.');
      } catch (err: any) {
        vscode.window.showErrorMessage(`LODE sync failed: ${err.message}`);
      }
    },
  );
}

async function showStatus(): Promise<void> {
  try {
    const output = await execLode(['health', '--json']);
    const data = JSON.parse(output);
    const items: vscode.QuickPickItem[] = [
      { label: 'Health Score', description: String(data.score ?? '?') },
      { label: 'Convention Violations', description: String(data.convention_violations ?? 0) },
      { label: 'Secret Findings', description: String(data.secret_findings ?? 0) },
      { label: 'LICENSE', description: data.license_present ? 'present' : 'missing' },
      { label: 'README.md', description: data.readme_present ? 'present' : 'missing' },
    ];
    vscode.window.showQuickPick(items, { placeHolder: 'LODE Project Health' });
  } catch {
    const configDir = getLodeConfigDir();
    if (configDir) {
      vscode.window.showQuickPick(
        [{ label: 'LODE project', description: configDir.fsPath }],
        { placeHolder: 'LODE: No health report available' },
      );
    } else {
      vscode.window.showWarningMessage('No LODE project detected.');
    }
  }
}

async function updateStatus(): Promise<void> {
  statusBarItem.text = '$(check) LODE';
  try {
    const output = await execLode(['health', '--json']);
    const data = JSON.parse(output);
    const issues = (data.convention_violations ?? 0) + (data.secret_findings ?? 0);
    if (issues > 0) {
      statusBarItem.text = `$(error) LODE: ${issues} issue(s)`;
      statusBarItem.tooltip = `${data.convention_violations ?? 0} convention, ${data.secret_findings ?? 0} secret finding(s)`;
      statusBarItem.color = new vscode.ThemeColor('errorForeground');
    } else {
      statusBarItem.text = `$(check) LODE: ${data.score ?? 100}`;
      statusBarItem.tooltip = 'LODE checks passing';
      statusBarItem.color = new vscode.ThemeColor('foreground');
    }
  } catch {
    const configDir = getLodeConfigDir();
    if (configDir) {
      statusBarItem.text = '$(circuit-board) LODE';
      statusBarItem.tooltip = 'LODE project detected';
      statusBarItem.color = new vscode.ThemeColor('foreground');
    } else {
      statusBarItem.text = '$(circle-slash) LODE';
      statusBarItem.tooltip = 'No LODE project';
      statusBarItem.color = new vscode.ThemeColor('disabledForeground');
    }
  }
  statusBarItem.show();
}

async function runDiagnostics(): Promise<void> {
  const enabled = vscode.workspace.getConfiguration('lode').get<boolean>('enableDiagnostics', true);
  if (!enabled) return;
  const configDir = getLodeConfigDir();
  if (!configDir) return;

  try {
    const output = await execLode(['check', '--output', 'json']);
    applyConventionDiagnostics(output);
  } catch {
    // ignore background check failure
  }
}

function applyConventionDiagnostics(output: string): void {
  let parsed: any;
  try {
    parsed = JSON.parse(output);
  } catch {
    return;
  }
  const violations: ConventionViolation[] = parsed.violations ?? [];
  const root = getWorkspaceRoot();
  for (const v of violations) {
    const filePath = root && !path.isAbsolute(v.path) ? path.join(root, v.path) : v.path;
    const uri = vscode.Uri.file(filePath);
    const diag = new vscode.Diagnostic(
      new vscode.Range(0, 0, 0, 1),
      `Expected name '${v.expected_name}'`,
      vscode.DiagnosticSeverity.Error,
    );
    diag.source = 'lode';
    diag.code = 'convention/naming';
    const existing = diagnosticCollection.get(uri) ?? [];
    diagnosticCollection.set(uri, [...existing, diag]);
  }
}

function parseAndShowConventionCheck(output: string): void {
  outputChannel.clear();
  outputChannel.appendLine('LODE Convention Check Results');
  outputChannel.appendLine('='.repeat(40));
  try {
    const parsed = JSON.parse(output);
    const violations: ConventionViolation[] = parsed.violations ?? [];
    const renamed: Array<[string, string]> = parsed.renamed ?? [];
    outputChannel.appendLine(`Checked: ${parsed.checked ?? 0}`);
    for (const r of renamed) {
      outputChannel.appendLine(`  [RENAMED] ${r[0]} -> ${r[1]}`);
    }
    if (violations.length === 0) {
      outputChannel.appendLine('No violations found.');
    } else {
      for (const v of violations) {
        outputChannel.appendLine(`  [VIOLATION] ${v.path} -> ${v.expected_name}`);
      }
    }
  } catch {
    outputChannel.appendLine(output);
  }
  outputChannel.show();
  applyConventionDiagnostics(output);
}

function isTextEditor(value: vscode.TextDocument | vscode.TextEditor): value is vscode.TextEditor {
  return 'document' in value && 'setDecorations' in value;
}

function updateDecorations(documentOrEditor: vscode.TextDocument | vscode.TextEditor): void {
  const enabled = vscode.workspace.getConfiguration('lode').get<boolean>('enableDecorations', true);
  if (!enabled) return;

  const document = isTextEditor(documentOrEditor) ? documentOrEditor.document : documentOrEditor;
  if (!document || document.uri.scheme !== 'file') return;

  const editor = vscode.window.activeTextEditor;
  if (!editor || editor.document !== document) return;

  const diags = diagnosticCollection.get(document.uri);
  editor.setDecorations(
    decorationType,
    diags ? diags.map((d) => d.range) : [],
  );
}

export function deactivate(): void {
  lspClient?.dispose();
  diagnosticCollection?.dispose();
  statusBarItem?.dispose();
}
