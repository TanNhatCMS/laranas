// @vitest-environment node
import { describe, expect, it, vi } from 'vite-plus/test';
import { sha256Hex } from '@/lib/browser/chunker';
import { createDeltaUploadTransport } from '@/lib/browser/deltaTransport';
import { UploadSessionExpiredError } from '@/lib/browser/uploadQueue';

const signal = new AbortController().signal;
const ONE_CHUNK = { min: 64, avg: 256, max: 1024 };

function json(status: number, body: unknown): Response {
    return new Response(JSON.stringify(body), { status });
}

describe('createDeltaUploadTransport', () => {
    it('sends only the chunks the server asks for, then commits', async () => {
        const file = new File(['hello delta'], 'a.txt');
        const hash = await sha256Hex(new TextEncoder().encode('hello delta'));
        const calls: { url: string; init?: RequestInit }[] = [];
        const fetch = vi.fn(async (url: string, init?: RequestInit) => {
            calls.push({ url, init });
            if (url === '/api/v1/chunk-negotiations')
                return json(200, { success: true, data: { negotiation_id: 7, missing: [hash] } });
            return json(200, { success: true, data: {} });
        });
        const transport = createDeltaUploadTransport({ fetch, token: () => 't', chunker: ONE_CHUNK });

        const started = await transport.init({ fileName: 'a.txt', size: file.size, folderId: 3, file }, signal);
        expect(started).toEqual({ sessionId: '7', partCount: 1 });
        expect(JSON.parse(calls[0].init?.body as string)).toEqual({
            folder_id: 3,
            name: 'a.txt',
            size: 11,
            chunks: [{ hash, size: 11 }],
        });

        await transport.putPart('7', 0, signal);
        expect(calls[1].url).toBe(`/api/v1/chunks?hash=${hash}`);
        expect(calls[1].init?.method).toBe('PUT');
        const sent = calls[1].init?.body as Blob;
        expect(await sent.text()).toBe('hello delta');

        await transport.complete('7', signal);
        expect(calls[2].url).toBe('/api/v1/file-commits');
        expect(JSON.parse(calls[2].init?.body as string)).toEqual({ negotiation_id: 7 });
    });

    it('has nothing to send when the server already holds every chunk', async () => {
        const file = new File(['known'], 'k.txt');
        const fetch = vi.fn(async () => json(200, { success: true, data: { negotiation_id: 1, missing: [] } }));
        const transport = createDeltaUploadTransport({ fetch, token: () => 't', chunker: ONE_CHUNK });
        expect(await transport.init({ fileName: 'k.txt', size: 5, folderId: 1, file }, signal)).toEqual({
            sessionId: '1',
            partCount: 0,
        });
    });

    it('reports an expired negotiation on 404', async () => {
        const fetch = vi.fn(async () => json(404, { success: false, message: 'gone' }));
        const transport = createDeltaUploadTransport({ fetch, token: () => 't' });
        await expect(transport.complete('9', signal)).rejects.toBeInstanceOf(UploadSessionExpiredError);
    });

    it('sends a folder upload with its relative path and an empty file without chunks', async () => {
        const bodies: unknown[] = [];
        const fetch = vi.fn(async (_url: string, init?: RequestInit) => {
            bodies.push(JSON.parse(init?.body as string));
            return json(200, { success: true, data: { negotiation_id: 2, missing: [] } });
        });
        const transport = createDeltaUploadTransport({ fetch, token: () => 't', chunker: ONE_CHUNK });
        const file = new File([], 'e.txt');

        await transport.init({ fileName: 'e.txt', size: 0, folderId: 4, file, relativePath: 'docs/e.txt' }, signal);

        expect(bodies[0]).toEqual({ folder_id: 4, size: 0, chunks: [], relative_path: 'docs/e.txt' });
    });
});
