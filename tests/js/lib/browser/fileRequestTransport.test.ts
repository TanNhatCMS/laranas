import { describe, expect, it, vi } from 'vite-plus/test';
import {
    createFileRequestTransport,
    EXPIRED_MESSAGE,
    FILE_REQUEST_UPLOAD_PATH,
    QUOTA_MESSAGE,
    rejectionMessage,
} from '@/lib/browser/fileRequestTransport';

const signal = new AbortController().signal;
const file = new File(['abc'], 'a.txt');
const init = { fileName: 'a.txt', size: 3, folderId: null, file };

function reply(status: number, body: unknown) {
    return vi.fn(async (_input: string, _init?: RequestInit) => new Response(JSON.stringify(body), { status }));
}

describe('fileRequestTransport (Requirements 14.4, 14.5, 14.7)', () => {
    it('maps statuses to messages', () => {
        expect(rejectionMessage(413)).toBe(QUOTA_MESSAGE);
        expect(rejectionMessage(410)).toBe(EXPIRED_MESSAGE);
        expect(rejectionMessage(500, 'boom')).toBe('boom');
        expect(rejectionMessage(500)).toBe('Upload failed (HTTP 500)');
    });

    it('uploads the file in one multipart request with the token', async () => {
        const fetch = reply(200, { success: true });
        const t = createFileRequestTransport('tok', { fetch, token: () => 'x' });
        const { sessionId, partCount } = await t.init(init, signal);
        expect(partCount).toBe(1);
        await t.putPart(sessionId, 0, signal);
        const [url, req] = fetch.mock.calls[0] as unknown as [string, RequestInit];
        expect(url).toBe(FILE_REQUEST_UPLOAD_PATH);
        expect(req.method).toBe('POST');
        const form = req.body as FormData;
        expect(form.get('token')).toBe('tok');
        expect((form.get('files[]') as File).name).toBe('a.txt');
        await t.complete(sessionId, signal);
        await expect(t.putPart(sessionId, 0, signal)).rejects.toThrow();
    });

    it.each([
        [413, QUOTA_MESSAGE],
        [410, EXPIRED_MESSAGE],
    ])('rejects HTTP %i with its fixed message and reports the status', async (status, message) => {
        const onRejected = vi.fn();
        const t = createFileRequestTransport('tok', {
            fetch: reply(status, { success: false, message: 'server' }),
            token: () => 'x',
            onRejected,
        });
        const { sessionId } = await t.init(init, signal);
        await expect(t.putPart(sessionId, 0, signal)).rejects.toThrow(message);
        expect(onRejected).toHaveBeenCalledWith(status);
    });

    it('refuses init without a file', async () => {
        const t = createFileRequestTransport('tok');
        await expect(t.init({ fileName: 'a', size: 1, folderId: null }, signal)).rejects.toThrow();
    });
});
