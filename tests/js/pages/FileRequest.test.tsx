// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vite-plus/test';
import { EXPIRED_MESSAGE, FILE_REQUEST_UPLOAD_PATH, QUOTA_MESSAGE } from '@/lib/browser/fileRequestTransport';
import FileRequest from '@/pages/FileRequest';

vi.mock('@inertiajs/react', () => ({ Head: () => null }));

afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
});

const base = { token: 'tok', valid: true, expired: false, folder_name: 'Reports' };

function stubFetch(status: number, body: unknown) {
    const fn = vi.fn(async () => new Response(JSON.stringify(body), { status }));
    vi.stubGlobal('fetch', fn);
    return fn;
}

function pick(name = 'a.txt') {
    fireEvent.change(screen.getByTestId('file-input'), {
        target: { files: [new File(['abc'], name, { type: 'text/plain' })] },
    });
}

describe('FileRequest page (Requirements 14.4, 14.5, 14.7, 14.10)', () => {
    it('shows the folder name and a drop zone, not a listing', () => {
        render(<FileRequest {...base} />);
        expect(screen.getByRole('heading').textContent).toContain('Reports');
        expect(screen.getByTestId('drop-zone')).toBeTruthy();
        expect(screen.queryByRole('table')).toBeNull();
    });

    it('shows an alert and no drop zone for an invalid link', () => {
        render(<FileRequest {...base} valid={false} />);
        expect(screen.getByRole('alert').textContent).toContain('not valid');
        expect(screen.queryByTestId('drop-zone')).toBeNull();
    });

    it('shows the expired message and no drop zone for an expired link', () => {
        render(<FileRequest {...base} expired />);
        expect(screen.getByRole('alert').textContent).toBe(EXPIRED_MESSAGE);
        expect(screen.queryByTestId('drop-zone')).toBeNull();
    });

    it('uploads a picked file to the file-request endpoint', async () => {
        const fetch = stubFetch(200, { success: true });
        render(<FileRequest {...base} />);
        pick();
        await waitFor(() => expect(fetch).toHaveBeenCalled());
        const [url, init] = fetch.mock.calls[0] as unknown as [string, RequestInit];
        expect(url).toBe(FILE_REQUEST_UPLOAD_PATH);
        expect((init.body as FormData).get('token')).toBe('tok');
    });

    it('shows the quota message on HTTP 413 and keeps the drop zone', async () => {
        stubFetch(413, { success: false });
        render(<FileRequest {...base} />);
        pick();
        await waitFor(() => expect(screen.getAllByText(QUOTA_MESSAGE).length).toBeGreaterThan(0));
        expect(screen.getByTestId('drop-zone')).toBeTruthy();
    });

    it('shows the expired message and hides the drop zone on HTTP 410', async () => {
        stubFetch(410, { success: false });
        render(<FileRequest {...base} />);
        pick();
        await waitFor(() => expect(screen.queryByTestId('drop-zone')).toBeNull());
        expect(screen.getAllByText(EXPIRED_MESSAGE).length).toBeGreaterThan(0);
    });
});
