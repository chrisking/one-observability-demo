// The part of CBOR (RFC 8949) that the Smithy RPC v2 protocol needs. AWS's Rust SDK calls
// CodePipeline this way, where boto3 uses AWS JSON 1.1.

// Members the CodePipeline API models as timestamps, among those the fake returns: CBOR sends
// them as tag 1 (epoch seconds); JSON sends the bare number.
const TIMESTAMPS = new Set(["created", "updated", "startTime", "lastUpdateTime", "lastStatusChange"]);

export function decode(buf: Buffer): unknown {
  let at = 0;
  const BREAK = Symbol("break");
  const length = (info: number): number => {
    if (info < 24) return info;
    if (info > 27) throw new Error(`cbor: bad length ${info}`);
    const size = 1 << (info - 24);
    const n = size === 8 ? Number(buf.readBigUInt64BE(at)) : buf.readUIntBE(at, size);
    at += size;
    return n;
  };
  const chunks = (info: number): Buffer => {
    if (info !== 31) { const n = length(info); at += n; return buf.subarray(at - n, at); }
    const parts: Buffer[] = [];
    while (buf[at] !== 0xff) parts.push(chunks(buf[at++] & 31));
    at++;
    return Buffer.concat(parts);
  };
  const item = (): unknown => {
    if (at >= buf.length) throw new Error("cbor: truncated");
    const head = buf[at++], major = head >> 5, info = head & 31;
    switch (major) {
      case 0: return length(info);
      case 1: return -1 - length(info);
      case 2: return chunks(info);
      case 3: return chunks(info).toString("utf8");
      case 4: {
        const out: unknown[] = [];
        for (let left = info === 31 ? Infinity : length(info); left > 0; left--) {
          const v = item();
          if (v === BREAK) break;
          out.push(v);
        }
        return out;
      }
      case 5: {
        const out: Record<string, unknown> = {};
        for (let left = info === 31 ? Infinity : length(info); left > 0; left--) {
          const k = item();
          if (k === BREAK) break;
          out[String(k)] = item();
        }
        return out;
      }
      case 6: length(info); return item();
    }
    if (info === 20 || info === 21) return info === 21;
    if (info === 22 || info === 23) return null;
    if (info === 26) { at += 4; return buf.readFloatBE(at - 4); }
    if (info === 27) { at += 8; return buf.readDoubleBE(at - 8); }
    if (info === 31) return BREAK;
    throw new Error(`cbor: unsupported simple value ${info}`);
  };
  return item();
}

export function encode(value: unknown): Buffer {
  const head = (major: number, n: number): Buffer => {
    if (n < 24) return Buffer.from([(major << 5) | n]);
    const b = Buffer.alloc(9);
    b[0] = (major << 5) | 27;
    b.writeBigUInt64BE(BigInt(n), 1);
    return b;
  };
  const double = (n: number): Buffer => {
    const b = Buffer.alloc(9);
    b[0] = 0xfb;
    b.writeDoubleBE(n, 1);
    return b;
  };
  if (value === null || value === undefined) return Buffer.from([0xf6]);
  if (typeof value === "boolean") return Buffer.from([value ? 0xf5 : 0xf4]);
  if (typeof value === "number") {
    if (!Number.isSafeInteger(value)) return double(value);
    return value >= 0 ? head(0, value) : head(1, -1 - value);
  }
  if (typeof value === "string") {
    const b = Buffer.from(value, "utf8");
    return Buffer.concat([head(3, b.length), b]);
  }
  if (Array.isArray(value)) return Buffer.concat([head(4, value.length), ...value.map(encode)]);
  const entries = Object.entries(value as object).filter(([, v]) => v !== undefined);
  return Buffer.concat([head(5, entries.length), ...entries.flatMap(([k, v]) => [
    encode(k), typeof v === "number" && TIMESTAMPS.has(k) ? Buffer.concat([head(6, 1), double(v)]) : encode(v),
  ])]);
}
