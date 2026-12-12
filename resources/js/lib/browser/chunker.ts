/**
 * Content-defined chunking (FastCDC with normalized chunking) for delta uploads
 * (docs/ke-hoach-delta-sync.md, P5). Boundaries depend on the bytes around them, so
 * inserting bytes near the start of a file changes only the chunks around the edit and
 * the rest keep their hashes: the server then asks only for those.
 *
 * The server checks only hashes and sizes (1 byte to 8 MiB per chunk); every client
 * should use the same parameters so equal content gets equal chunks.
 */

import { sha256Bytes } from './sha256';

export interface ChunkerParams {
    min: number;
    avg: number;
    max: number;
}

export interface ChunkInfo {
    offset: number;
    size: number;
    /** Lowercase hex SHA-256 of the chunk bytes. */
    hash: string;
}

export const DEFAULT_CHUNKER: ChunkerParams = { min: 1 << 20, avg: 4 << 20, max: 8 << 20 };

/** Bytes read from the file per step; at least two maximal chunks. */
const READ_BYTES = 16 << 20;

/** 256 pseudo-random 32-bit values (xorshift32, fixed seed) so every client cuts alike. */
const GEAR: Uint32Array = (() => {
    const table = new Uint32Array(256);
    let state = 0x9e3779b9;
    for (let i = 0; i < 256; i++) {
        state ^= state << 13;
        state ^= state >>> 17;
        state ^= state << 5;
        table[i] = state >>> 0;
    }
    return table;
})();

/** A mask of the `bits` highest bits: the gear hash shifts left, so they hold the latest bytes. */
function highMask(bits: number): number {
    const clamped = Math.max(1, Math.min(31, bits));
    return (0xffffffff << (32 - clamped)) >>> 0;
}

/**
 * End (exclusive, relative to `start`) of the chunk that begins at `start` in `data`.
 * `final` says no bytes follow `end`, so a short tail becomes the last chunk.
 */
export function cutPoint(data: Uint8Array, start: number, end: number, params: ChunkerParams, final: boolean): number {
    const remaining = end - start;
    if (remaining <= params.min) return final ? remaining : -1;
    const limit = Math.min(remaining, params.max);
    if (limit < params.max && !final) return -1;
    const bits = Math.round(Math.log2(params.avg));
    const strict = highMask(bits + 1);
    const loose = highMask(bits - 1);
    const normal = Math.min(limit, params.avg);
    let hash = 0;
    let i = params.min;
    for (; i < normal; i++) {
        hash = ((hash << 1) + GEAR[data[start + i]]) >>> 0;
        if ((hash & strict) === 0) return i + 1;
    }
    for (; i < limit; i++) {
        hash = ((hash << 1) + GEAR[data[start + i]]) >>> 0;
        if ((hash & loose) === 0) return i + 1;
    }
    return limit;
}

/** Chunk boundaries of `data` held fully in memory. */
export function chunkBytes(
    data: Uint8Array,
    params: ChunkerParams = DEFAULT_CHUNKER,
): { offset: number; size: number }[] {
    const chunks: { offset: number; size: number }[] = [];
    let start = 0;
    while (start < data.length) {
        const size = cutPoint(data, start, data.length, params, true);
        chunks.push({ offset: start, size });
        start += size;
    }
    return chunks;
}

function toHex(digest: Uint8Array): string {
    return Array.from(digest, (b) => b.toString(16).padStart(2, '0')).join('');
}

/** Native digest when the page has `crypto.subtle` (secure context), the JS one otherwise. */
export async function sha256Hex(bytes: Uint8Array): Promise<string> {
    if (typeof crypto !== 'undefined' && crypto.subtle !== undefined) {
        return toHex(new Uint8Array(await crypto.subtle.digest('SHA-256', bytes as Uint8Array<ArrayBuffer>)));
    }
    return toHex(sha256Bytes(bytes));
}

async function readRange(blob: Blob, start: number, end: number): Promise<Uint8Array> {
    return new Uint8Array(await blob.slice(start, end).arrayBuffer());
}

/**
 * Chunks and hashes a file without holding all of it in memory: it reads `READ_BYTES` at a
 * time and keeps the unfinished tail. Yields to the event loop between reads.
 */
export async function chunkFile(
    blob: Blob,
    params: ChunkerParams = DEFAULT_CHUNKER,
    signal?: AbortSignal,
): Promise<ChunkInfo[]> {
    const step = Math.max(READ_BYTES, params.max * 2);
    const chunks: ChunkInfo[] = [];
    let buffer = new Uint8Array(0);
    let bufferOffset = 0;
    let read = 0;
    while (read < blob.size || buffer.length > 0) {
        signal?.throwIfAborted();
        if (read < blob.size && buffer.length < params.max) {
            const next = await readRange(blob, read, Math.min(blob.size, read + step));
            const merged = new Uint8Array(buffer.length + next.length);
            merged.set(buffer);
            merged.set(next, buffer.length);
            buffer = merged;
            read += next.length;
        }
        const final = read >= blob.size;
        let start = 0;
        for (;;) {
            if (start >= buffer.length) break;
            const size = cutPoint(buffer, start, buffer.length, params, final);
            if (size < 0) break;
            const bytes = buffer.subarray(start, start + size);
            chunks.push({ offset: bufferOffset + start, size, hash: await sha256Hex(bytes) });
            start += size;
        }
        buffer = buffer.slice(start);
        bufferOffset += start;
        if (final && buffer.length === 0) break;
    }
    return chunks;
}
