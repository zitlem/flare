// Animations as MP4 video. The pictures are compressed by the system's own video encoder;
// the file around them is written here.

export type Sample = { data: Uint8Array; duration: number; key: boolean };

/** Times are in milliseconds. */
const SCALE = 1000;

const u32 = (...values: number[]) => {
  const out = new Uint8Array(values.length * 4);
  const view = new DataView(out.buffer);
  values.forEach((v, i) => view.setUint32(i * 4, v >>> 0));
  return out;
};
const u16 = (...values: number[]) => new Uint8Array(values.flatMap((v) => [(v >> 8) & 255, v & 255]));
const ascii = (text: string) => new TextEncoder().encode(text);
const zeros = (count: number) => new Uint8Array(count);

function join(parts: Uint8Array[]): Uint8Array {
  const out = new Uint8Array(parts.reduce((sum, p) => sum + p.length, 0));
  let at = 0;
  for (const part of parts) {
    out.set(part, at);
    at += part.length;
  }
  return out;
}

const box = (type: string, ...parts: Uint8Array[]) =>
  join([u32(8 + parts.reduce((sum, p) => sum + p.length, 0)), ascii(type), ...parts]);

const MATRIX = u32(0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x40000000);

/** One H.264 video track. `config` is the decoder's setup record (avcC). */
export function mux(width: number, height: number, config: Uint8Array, samples: Sample[]): Uint8Array {
  const duration = samples.reduce((sum, s) => sum + s.duration, 0);
  const times: [count: number, duration: number][] = [];
  for (const sample of samples) {
    const last = times[times.length - 1];
    if (last && last[1] === sample.duration) last[0] += 1;
    else times.push([1, sample.duration]);
  }
  const keys = samples.flatMap((s, i) => (s.key ? [i + 1] : []));
  const ftyp = box("ftyp", ascii("isom"), u32(0x200), ascii("isomiso2avc1mp41"));
  const mdat = box("mdat", ...samples.map((s) => s.data));
  const avc1 = box(
    "avc1", zeros(6), u16(1), zeros(16), u16(width, height), u32(0x480000, 0x480000, 0), u16(1), zeros(32), u16(24, 0xffff),
    box("avcC", config),
  );
  const stbl = box(
    "stbl",
    box("stsd", u32(0, 1), avc1),
    box("stts", u32(0, times.length, ...times.flat())),
    box("stss", u32(0, keys.length, ...keys)),
    box("stsc", u32(0, 1, 1, samples.length, 1)),
    box("stsz", u32(0, 0, samples.length, ...samples.map((s) => s.data.length))),
    // The pictures start after the file's first box and the data box's header.
    box("stco", u32(0, 1, ftyp.length + 8)),
  );
  const minf = box("minf", box("vmhd", u32(1), zeros(8)), box("dinf", box("dref", u32(0, 1), box("url ", u32(1)))), stbl);
  const mdia = box(
    "mdia",
    box("mdhd", u32(0, 0, 0, SCALE, duration), u16(0x55c4, 0)),
    box("hdlr", u32(0, 0), ascii("vide"), zeros(12), ascii("video\0")),
    minf,
  );
  const tkhd = box("tkhd", u32(3, 0, 0, 1, 0, duration, 0, 0), u16(0, 0, 0, 0), MATRIX, u32(width << 16, height << 16));
  const mvhd = box("mvhd", u32(0, 0, 0, SCALE, duration, 0x10000), u16(0x100), zeros(10), MATRIX, zeros(24), u32(2));
  return join([ftyp, mdat, box("moov", mvhd, box("trak", tkhd, mdia))]);
}

export type Picture = { image: ImageBitmap; ms: number };

/** Whether this system can make video at all. */
export const canMakeVideo = () => typeof VideoEncoder === "function";

/** Encodes the pictures, shown in turn `times` times over, on a plain background. */
export async function video(pictures: Picture[], background: string, times: number): Promise<Uint8Array> {
  // H.264 wants even sides.
  const width = pictures[0].image.width + (pictures[0].image.width % 2);
  const height = pictures[0].image.height + (pictures[0].image.height % 2);
  const samples: Sample[] = [];
  let config: Uint8Array | null = null;
  let failure: unknown = null;
  const durations: number[] = [];
  const encoder = new VideoEncoder({
    output: (chunk, about) => {
      const description = about?.decoderConfig?.description;
      if (description && !config) {
        const bytes = ArrayBuffer.isView(description)
          ? new Uint8Array(description.buffer, description.byteOffset, description.byteLength)
          : new Uint8Array(description);
        config = bytes.slice();
      }
      const data = new Uint8Array(chunk.byteLength);
      chunk.copyTo(data);
      samples.push({ data, duration: durations[samples.length], key: chunk.type === "key" });
    },
    error: (error) => (failure = error),
  });
  encoder.configure({
    // High profile; the level allows up to 4096 by 2304.
    codec: "avc1.640033",
    width,
    height,
    bitrate: Math.min(12_000_000, Math.max(1_000_000, width * height * 6)),
    avc: { format: "avc" },
    // No frames out of order, which the file would have to describe.
    latencyMode: "realtime",
  });
  const canvas = new OffscreenCanvas(width, height);
  const paint = canvas.getContext("2d")!;
  let at = 0;
  for (let turn = 0; turn < times; turn++) {
    for (const [i, { image, ms }] of pictures.entries()) {
      paint.fillStyle = background;
      paint.fillRect(0, 0, width, height);
      paint.drawImage(image, 0, 0);
      const frame = new VideoFrame(canvas, { timestamp: at * 1000, duration: ms * 1000 });
      durations.push(ms);
      encoder.encode(frame, { keyFrame: i === 0 });
      frame.close();
      at += ms;
    }
  }
  await encoder.flush();
  encoder.close();
  if (failure) throw failure;
  if (!config || samples.length !== durations.length) throw new Error("The video could not be encoded.");
  return mux(width, height, config, samples);
}
