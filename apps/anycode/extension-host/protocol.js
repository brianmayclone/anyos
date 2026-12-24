// Messages between anyOS Studio and the extension host: JSON-RPC with the framing
// of the Language Server Protocol.
'use strict';

class Connection {
  constructor(input, write) {
    this.write = write;
    this.buffer = Buffer.alloc(0);
    this.next = 1;
    this.waiting = new Map();
    this.requests = new Map();
    this.notifications = new Map();
    this.cancels = new Map();
    input.on('data', (data) => this.feed(data));
  }

  feed(data) {
    this.buffer = Buffer.concat([this.buffer, data]);
    for (;;) {
      const end = this.buffer.indexOf('\r\n\r\n');
      if (end < 0) return;
      const length = /content-length:\s*(\d+)/i.exec(this.buffer.toString('latin1', 0, end));
      const start = end + 4;
      if (!length) {
        this.buffer = this.buffer.subarray(start);
        continue;
      }
      const stop = start + Number(length[1]);
      if (this.buffer.length < stop) return;
      const text = this.buffer.toString('utf8', start, stop);
      this.buffer = this.buffer.subarray(stop);
      let message;
      try {
        message = JSON.parse(text);
      } catch {
        continue;
      }
      this.receive(message);
    }
  }

  send(message) {
    const body = Buffer.from(JSON.stringify({ jsonrpc: '2.0', ...message }), 'utf8');
    this.write(Buffer.concat([Buffer.from(`Content-Length: ${body.length}\r\n\r\n`), body]));
  }

  notify(method, params) {
    this.send({ method, params });
  }

  request(method, params) {
    const id = this.next++;
    this.send({ id, method, params });
    return new Promise((resolve, reject) => this.waiting.set(id, { resolve, reject }));
  }

  receive(message) {
    const { id, method, params } = message;
    if (method === undefined) {
      const waiting = this.waiting.get(id);
      this.waiting.delete(id);
      if (!waiting) return;
      if (message.error) waiting.reject(new Error(message.error.message));
      else waiting.resolve(message.result);
    } else if (method === '$/cancelRequest') {
      this.cancels.get(params.id)?.();
    } else if (id === undefined || id === null) {
      const handler = this.notifications.get(method);
      if (handler) Promise.resolve().then(() => handler(params)).catch((e) => console.error(e));
    } else {
      this.answer(id, method, params);
    }
  }

  async answer(id, method, params) {
    const handler = this.requests.get(method);
    if (!handler) {
      this.send({ id, error: { code: -32601, message: `Unknown request ${method}` } });
      return;
    }
    try {
      const result = await handler(params, (cancel) => this.cancels.set(id, cancel));
      this.send({ id, result: result ?? null });
    } catch (error) {
      this.send({ id, error: { code: -32603, message: String(error?.message ?? error) } });
    } finally {
      this.cancels.delete(id);
    }
  }
}

module.exports = { Connection };
