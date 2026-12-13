import * as cp from 'child_process';

export interface LspDiagnostic {
  range: {
    start: { line: number; character: number };
    end: { line: number; character: number };
  };
  severity?: number;
  source?: string;
  message: string;
}

interface LspMessage {
  jsonrpc: string;
  id?: number;
  result?: any;
  error?: { code: number; message: string; data?: any };
  method?: string;
  params?: any;
}

interface LspClientOptions {
  binaryPath: string;
  args?: string[];
  onDiagnostics?: (uri: string, diagnostics: LspDiagnostic[]) => void;
}

export class LodeLSPClient {
  private process: cp.ChildProcess | null = null;
  private pending = new Map<number, { resolve: (v: any) => void; reject: (e: Error) => void }>();
  private nextId = 1;
  private rawBuffer = Buffer.alloc(0);
  private initialized = false;

  constructor(private options: LspClientOptions) {}

  start(): void {
    if (this.process) return;
    const args = this.options.args ?? ['lsp', '--stdio'];
    this.process = cp.spawn(this.options.binaryPath, args, {
      stdio: ['pipe', 'pipe', 'pipe'],
    });
    this.process.on('exit', () => {
      this.process = null;
      this.initialized = false;
      for (const [, p] of this.pending) {
        p.reject(new Error('LODE LSP exited'));
      }
      this.pending.clear();
    });
    this.process.stdout?.on('data', (chunk: Buffer) => {
      this.handleData(chunk);
    });
    this.process.stderr?.on('data', (data: Buffer) => {
      console.error(`[lode-lsp stderr] ${data.toString().trim()}`);
    });
  }

  isReady(): boolean {
    return this.process !== null && this.initialized;
  }

  private handleData(chunk: Buffer): void {
    this.rawBuffer = Buffer.concat([this.rawBuffer, chunk]);
    while (this.rawBuffer.length > 0) {
      const sepIndex = this.rawBuffer.indexOf('\r\n\r\n');
      if (sepIndex === -1) break;
      const headerStr = this.rawBuffer.subarray(0, sepIndex).toString('ascii');
      const match = headerStr.match(/Content-Length:\s*(\d+)/i);
      if (!match) {
        this.rawBuffer = this.rawBuffer.subarray(sepIndex + 4);
        continue;
      }
      const msgLen = parseInt(match[1], 10);
      const bodyStart = sepIndex + 4;
      if (this.rawBuffer.length < bodyStart + msgLen) break;
      const body = this.rawBuffer.subarray(bodyStart, bodyStart + msgLen).toString('utf8');
      this.rawBuffer = this.rawBuffer.subarray(bodyStart + msgLen);
      try {
        const msg: LspMessage = JSON.parse(body);
        this.handleMessage(msg);
      } catch {
        // skip malformed JSON-RPC frames
      }
    }
  }

  private handleMessage(msg: LspMessage): void {
    if (msg.id != null && this.pending.has(msg.id)) {
      const pending = this.pending.get(msg.id)!;
      this.pending.delete(msg.id);
      if (msg.error) {
        pending.reject(new Error(msg.error.message));
      } else {
        pending.resolve(msg.result);
      }
      return;
    }
    if (msg.method === 'textDocument/publishDiagnostics' && msg.params) {
      const uri: string = msg.params.uri ?? '';
      const diags: LspDiagnostic[] = Array.isArray(msg.params.diagnostics)
        ? msg.params.diagnostics
        : [];
      this.options.onDiagnostics?.(uri, diags);
    }
  }

  private request(method: string, params?: any): Promise<any> {
    if (!this.process?.stdin) {
      return Promise.reject(new Error('LODE LSP is not running'));
    }
    return new Promise((resolve, reject) => {
      const id = this.nextId++;
      const msg = JSON.stringify({ jsonrpc: '2.0', id, method, params });
      const header = `Content-Length: ${Buffer.byteLength(msg, 'utf8')}\r\n\r\n`;
      this.pending.set(id, { resolve, reject });
      this.process?.stdin?.write(header + msg);
    });
  }

  private notify(method: string, params?: any): void {
    if (!this.process?.stdin) return;
    const msg = JSON.stringify({ jsonrpc: '2.0', method, params });
    const header = `Content-Length: ${Buffer.byteLength(msg, 'utf8')}\r\n\r\n`;
    this.process.stdin.write(header + msg);
  }

  async initialize(rootUri?: string): Promise<any> {
    this.start();
    const result = await this.request('initialize', {
      processId: process.pid,
      rootUri: rootUri ?? null,
      initializationOptions: { redactDiagnostics: true },
      capabilities: {
        textDocument: {
          synchronization: { didSave: true },
          diagnostic: { dynamicRegistration: false },
        },
        workspace: { configuration: true },
      },
    });
    this.notify('initialized', {});
    this.initialized = true;
    return result;
  }

  didOpenTextDocument(uri: string, languageId: string, text: string): void {
    this.notify('textDocument/didOpen', {
      textDocument: { uri, languageId, version: 1, text },
    });
  }

  didChangeTextDocument(uri: string, version: number, text: string): void {
    this.notify('textDocument/didChange', {
      textDocument: { uri, version },
      contentChanges: [{ text }],
    });
  }

  didSaveTextDocument(uri: string, text?: string): void {
    this.notify('textDocument/didSave', {
      textDocument: { uri },
      ...(text !== undefined ? { text } : {}),
    });
  }

  async codeActions(uri: string): Promise<any[]> {
    if (!this.isReady()) return [];
    const res = await this.request('textDocument/codeAction', {
      textDocument: { uri },
      range: { start: { line: 0, character: 0 }, end: { line: 0, character: 0 } },
      context: { diagnostics: [] },
    });
    return Array.isArray(res) ? res : [];
  }

  async documentSymbols(uri: string): Promise<any[]> {
    if (!this.isReady()) return [];
    const res = await this.request('textDocument/documentSymbol', {
      textDocument: { uri },
    });
    return Array.isArray(res) ? res : [];
  }

  async hover(uri: string, line: number, character: number): Promise<any> {
    if (!this.isReady()) return null;
    return this.request('textDocument/hover', {
      textDocument: { uri },
      position: { line, character },
    });
  }

  async shutdown(): Promise<void> {
    if (!this.process) return;
    try {
      await this.request('shutdown');
      this.notify('exit');
    } catch {
      // ignore
    }
    this.process?.kill();
    this.process = null;
    this.initialized = false;
  }

  dispose(): void {
    void this.shutdown();
  }
}
