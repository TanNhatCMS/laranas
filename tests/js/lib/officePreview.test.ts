import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import { OFFICE_PREVIEW_FAILED, columnLabel, fetchOfficePreview, fetchSharedPreview } from '@/lib/officePreview';

// Node không có `document`: stub tối thiểu đủ cho `document.cookie`.
beforeEach(() => {
    (globalThis as unknown as { document: { cookie: string } }).document = { cookie: '' };
});

function respond(status: number, body: unknown) {
    const fetch = vi.fn(
        async () => new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } }),
    );
    vi.stubGlobal('fetch', fetch);
    return fetch;
}

afterEach(() => {
    vi.unstubAllGlobals();
    delete (globalThis as unknown as { document?: unknown }).document;
});

describe('fetchOfficePreview', () => {
    it('posts the file id and returns the preview', async () => {
        const data = { kind: 'presentation', truncated: false, slides: [] };
        const fetch = respond(200, { success: true, data });
        await expect(fetchOfficePreview({ id: 7 })).resolves.toEqual(data);
        const [url, init] = fetch.mock.calls[0] as unknown as [string, RequestInit];
        expect(url).toBe('/api/v1/file/office-preview');
        expect(JSON.parse(init.body as string)).toEqual({ id: 7 });
    });

    it('rejects with the server message', async () => {
        respond(413, { success: false, message: 'Tập tin quá lớn để xem trước.' });
        await expect(fetchOfficePreview({ id: 7 })).rejects.toThrow('Tập tin quá lớn để xem trước.');
    });

    it('rejects with a generic message when the server gives none', async () => {
        respond(200, { success: false });
        await expect(fetchOfficePreview({ id: 7 })).rejects.toThrow(OFFICE_PREVIEW_FAILED);
    });
});

describe('fetchSharedPreview', () => {
    it('posts the token and the file id to the share endpoint', async () => {
        const data = { kind: 'text', truncated: false, text: 'x' };
        const fetch = respond(200, { success: true, data });
        await expect(fetchSharedPreview('tok', 3)).resolves.toEqual(data);
        const [url, init] = fetch.mock.calls[0] as unknown as [string, RequestInit];
        expect(url).toBe('/api/v1/share/preview');
        expect(JSON.parse(init.body as string)).toEqual({ token: 'tok', file_id: 3 });
    });
});

describe('columnLabel', () => {
    it('counts like spreadsheet columns', () => {
        expect([0, 1, 25, 26, 27, 51, 52, 701, 702].map(columnLabel)).toEqual([
            'A',
            'B',
            'Z',
            'AA',
            'AB',
            'AZ',
            'BA',
            'ZZ',
            'AAA',
        ]);
    });
});
