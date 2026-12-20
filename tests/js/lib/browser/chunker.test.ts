// @vitest-environment node
import { describe, expect, it } from 'vite-plus/test';
import { chunkBytes, chunkFile, sha256Hex, type ChunkerParams } from '@/lib/browser/chunker';

const SMALL: ChunkerParams = { min: 64, avg: 256, max: 1024 };

/** Deterministic pseudo-random bytes (xorshift32). */
function noise(length: number, seed = 12345): Uint8Array<ArrayBuffer> {
    const out = new Uint8Array(length);
    let state = seed;
    for (let i = 0; i < length; i++) {
        state ^= state << 13;
        state ^= state >>> 17;
        state ^= state << 5;
        out[i] = state & 0xff;
    }
    return out;
}

function hashesOf(data: Uint8Array): string[] {
    return chunkBytes(data, SMALL).map(({ offset, size }) =>
        Array.from(data.subarray(offset, offset + size)).join(','),
    );
}

describe('chunkBytes', () => {
    it('covers the input with chunks inside the size limits', () => {
        const data = noise(50_000);
        const chunks = chunkBytes(data, SMALL);
        expect(chunks.reduce((sum, chunk) => sum + chunk.size, 0)).toBe(data.length);
        chunks.forEach((chunk, i) => {
            expect(chunk.size).toBeLessThanOrEqual(SMALL.max);
            if (i < chunks.length - 1) expect(chunk.size).toBeGreaterThan(SMALL.min);
            if (i > 0) expect(chunk.offset).toBe(chunks[i - 1].offset + chunks[i - 1].size);
        });
        expect(chunks.length).toBeGreaterThan(50_000 / SMALL.max);
    });

    it('keeps the later chunks when bytes are inserted near the start', () => {
        const original = noise(50_000);
        const edited = new Uint8Array(original.length + 7);
        edited.set(original.subarray(0, 100));
        edited.set([1, 2, 3, 4, 5, 6, 7], 100);
        edited.set(original.subarray(100), 107);

        const before = hashesOf(original);
        const after = new Set(hashesOf(edited));
        const changed = before.filter((chunk) => !after.has(chunk)).length;
        expect(changed).toBeGreaterThanOrEqual(1);
        expect(changed).toBeLessThanOrEqual(2);
    });
});

describe('chunkFile', () => {
    it('finds the same chunks as chunking in memory and hashes each one', async () => {
        const data = noise(20_000, 99);
        const chunks = await chunkFile(new Blob([data]), SMALL);
        expect(chunks.map(({ offset, size }) => ({ offset, size }))).toEqual(chunkBytes(data, SMALL));
        const first = chunks[0];
        expect(first.hash).toBe(await sha256Hex(data.slice(first.offset, first.offset + first.size)));
    });

    it('returns no chunks for an empty file', async () => {
        expect(await chunkFile(new Blob([]), SMALL)).toEqual([]);
    });

    it('hashes like the server (lowercase hex SHA-256)', async () => {
        expect(await sha256Hex(new TextEncoder().encode('abc'))).toBe(
            'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
        );
    });
});
