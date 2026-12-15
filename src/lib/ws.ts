export type SocketStatus = "connecting" | "open" | "closed";
type Listener = (msg: unknown) => void;

export class SyncSocket {
  private ws: WebSocket | null = null;
  private retryMs = 1000;
  private closed = false;
  private pingTimer: number | null = null;

  constructor(
    private url: string,
    private listener: Listener,
    private onStatus?: (s: SocketStatus) => void,
    private onOpenPayload?: () => unknown
  ) {}

  connect() {
    this.closed = false;
    this.onStatus?.("connecting");
    let ws: WebSocket;
    try {
      ws = new WebSocket(this.url);
    } catch {
      this.scheduleRetry();
      return;
    }
    this.ws = ws;

    ws.onopen = () => {
      this.retryMs = 1000;
      this.onStatus?.("open");
      const initial = this.onOpenPayload?.();
      if (initial && ws.readyState === WebSocket.OPEN) {
        ws.send(JSON.stringify(initial));
      }
      this.pingTimer = window.setInterval(() => {
        if (ws.readyState === WebSocket.OPEN) {
          ws.send(JSON.stringify({ type: "ping" }));
        }
      }, 5000);
    };

    ws.onmessage = (ev) => {
      try {
        this.listener(JSON.parse(ev.data));
      } catch {
        /* mensagem não-JSON: ignorada */
      }
    };

    ws.onerror = () => {
      /* onclose trata do retry */
    };

    ws.onclose = () => {
      if (this.pingTimer !== null) {
        clearInterval(this.pingTimer);
        this.pingTimer = null;
      }
      if (this.closed) return;
      this.onStatus?.("closed");
      this.scheduleRetry();
    };
  }

  send(data: unknown): boolean {
    if (this.ws && this.ws.readyState === WebSocket.OPEN) {
      this.ws.send(typeof data === "string" ? data : JSON.stringify(data));
      return true;
    }
    return false;
  }

  private scheduleRetry() {
    window.setTimeout(() => {
      if (!this.closed) this.connect();
    }, this.retryMs);
    this.retryMs = Math.min(this.retryMs * 2, 15000);
  }

  close() {
    this.closed = true;
    if (this.pingTimer !== null) clearInterval(this.pingTimer);
    this.pingTimer = null;
    this.ws?.close();
    this.ws = null;
  }
}

export function wsUrlDesktop(port: number): string {
  return `ws://127.0.0.1:${port}/api/ws`;
}

export function wsUrlBrowser(): string {
  const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
  return `${proto}//${window.location.host}/api/ws`;
}
