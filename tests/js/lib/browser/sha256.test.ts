// @vitest-environment node
import { webcrypto } from 'node:crypto';
import { describe, expect, it } from 'vite-plus/test';
import { sha256Bytes } from '@/lib/browser/sha256';

function hex(bytes: Uint8Array): string {
    return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

describe('sha256Bytes', () => {
    it('matches the published test vectors', () => {
        const encode = (text: string) => new TextEncoder().encode(text);
        expect(hex(sha256Bytes(encode('')))).toBe('e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855');
        expect(hex(sha256Bytes(encode('abc')))).toBe(
            'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
        );
        expect(hex(sha256Bytes(encode('abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq')))).toBe(
            '248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1',
        );
    });

    it('agrees with the native digest around every block boundary', async () => {
        const data = new Uint8Array(300).map((_, i) => (i * 37 + 11) & 0xff);
        for (const length of [1, 55, 56, 63, 64, 65, 119, 120, 128, 300]) {
            const slice = data.subarray(10, 10 + Math.min(length, 290));
            const native = new Uint8Array(await webcrypto.subtle.digest('SHA-256', slice));
            expect(hex(sha256Bytes(slice)), `length ${slice.length}`).toBe(hex(native));
        }
    });
});
