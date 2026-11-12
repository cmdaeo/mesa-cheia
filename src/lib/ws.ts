type Listener = (msg: unknown) => void;

export class SyncSocket {
  private ws: WebSocket | null = null;
  private url: string;
  private listener: Listener;
  private retryMs = 1000;
  private closed = false;

  constructor(url: string, listener: Listener) {
    this.url = url;
    this.listener = listener;
  }

  connect() {
    this.closed = false;
    this.ws = new WebSocket(this.url);

    this.ws.onmessage = (ev) => {
      try {
        this.listener(JSON.parse(ev.data));
      } catch {
        /* ignore */
      }
    };

    this.ws.onclose = () => {
      if (this.closed) return;
      setTimeout(() => this.connect(), this.retryMs);
      this.retryMs = Math.min(this.retryMs * 2, 15000);
    };

    this.ws.onopen = () => {
      this.retryMs = 1000;
    };
  }

  close() {
    this.closed = true;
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