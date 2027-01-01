// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vite-plus/test';
import ShareDialog, { shareUrl } from '@/components/ShareDialog';
import { expiryToIso, isoToInput } from '@/lib/expiry';
import { makeFile, makeFolder } from './shellTestFixtures';

afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
});

const link = { id: 1, role: 'viewer', expires_at: null, block_download: false };

function mockApi(routes: Record<string, (body: Record<string, unknown>) => unknown>) {
    const calls: { path: string; body: Record<string, unknown> }[] = [];
    vi.stubGlobal(
        'fetch',
        vi.fn(async (path: string, init: { body: string }) => {
            const body = JSON.parse(init.body) as Record<string, unknown>;
            calls.push({ path, body });
            return { ok: true, json: async () => ({ success: true, data: routes[path]?.(body) ?? {} }) };
        }),
    );
    return calls;
}

describe('ShareDialog', () => {
    it('sends role, expiry and block_download fields when creating', async () => {
        const calls = mockApi({
            '/api/v1/share-links/list': () => ({ share_links: [] }),
            '/api/v1/share-links/create': () => ({ ...link, token: 'tok' }),
        });
        render(<ShareDialog item={makeFolder(4, 'Docs')} onClose={vi.fn()} />);
        await screen.findByText('Chưa có liên kết nào.');
        fireEvent.change(screen.getByLabelText('Quyền'), { target: { value: 'editor' } });
        fireEvent.click(screen.getByLabelText('Chặn tải xuống'));
        fireEvent.click(screen.getByRole('button', { name: 'Tạo liên kết' }));
        await waitFor(() => expect(calls.some((c) => c.path.endsWith('/create'))).toBe(true));
        expect(calls.find((c) => c.path.endsWith('/create'))?.body).toEqual({
            shareable_type: 'folder',
            shareable_id: 4,
            role: 'editor',
            expires_at: null,
            block_download: true,
        });
    });

    it('copies the full URL only right after creation and loses the token after revoke', async () => {
        const writeText = vi.fn(async () => undefined);
        vi.stubGlobal('navigator', { clipboard: { writeText } });
        mockApi({
            '/api/v1/share-links/list': () => ({ share_links: [link] }),
            '/api/v1/share-links/create': () => ({ ...link, token: 'plain' }),
        });
        render(<ShareDialog item={makeFile(1, 'a.txt')} onClose={vi.fn()} />);
        const copy = screen.getByRole('button', { name: 'Sao chép liên kết' }) as HTMLButtonElement;
        await screen.findByText(/Thu hồi/);
        expect(copy.disabled).toBe(true);
        fireEvent.click(screen.getByRole('button', { name: 'Tạo liên kết' }));
        await waitFor(() => expect(copy.disabled).toBe(false));
        fireEvent.click(copy);
        await waitFor(() => expect(writeText).toHaveBeenCalledWith(shareUrl('plain')));
        fireEvent.click(screen.getByRole('button', { name: 'Thu hồi' }));
        await waitFor(() => expect(copy.disabled).toBe(true));
    });

    it('lists active links as the shared indicator and notifies onChanged', async () => {
        const onChanged = vi.fn();
        mockApi({
            '/api/v1/share-links/list': () => ({
                share_links: [{ ...link, role: 'editor', block_download: true, expires_at: '2030-01-01' }],
            }),
            '/api/v1/share-links/revoke': () => ({}),
        });
        render(<ShareDialog item={makeFile(1, 'a.txt')} onClose={vi.fn()} onChanged={onChanged} />);
        const item = await screen.findByRole('listitem');
        expect(item.textContent).toContain('Người sửa');
        expect(item.textContent).toContain('hết hạn 2030-01-01');
        expect(item.textContent).toContain('chặn tải');
        fireEvent.click(screen.getByRole('button', { name: 'Thu hồi' }));
        await waitFor(() => expect(onChanged).toHaveBeenCalledTimes(1));
    });

    it('expiryToIso maps empty and invalid values to null', () => {
        expect(expiryToIso('')).toBeNull();
        expect(expiryToIso('nope')).toBeNull();
        expect(isoToInput(null)).toBe('');
        expect(isoToInput(expiryToIso('2030-01-01T10:00'))).toBe('2030-01-01T10:00');
        expect(expiryToIso('2030-01-01T10:00')).toMatch(/^2030-01-01T|^2030-01-0\dT/);
    });
});
