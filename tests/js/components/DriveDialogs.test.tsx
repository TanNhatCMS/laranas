// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vite-plus/test';
import ShareDialog from '@/components/ShareDialog';
import VersionHistory from '@/components/VersionHistory';
import PermissionDialog from '@/components/PermissionDialog';
import { usagePercent } from '@/components/StorageMeter';
import { makeFile, makeFolder } from './shellTestFixtures';

afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
});

type Route = (body: Record<string, unknown>) => unknown;
function mockApi(routes: Record<string, Route>) {
    const calls: { path: string; body: Record<string, unknown> }[] = [];
    vi.stubGlobal(
        'fetch',
        vi.fn(async (path: string, init: { body: string }) => {
            const body = JSON.parse(init.body) as Record<string, unknown>;
            calls.push({ path, body });
            const data = routes[path]?.(body) ?? {};
            return { ok: true, json: async () => ({ success: true, data }) };
        }),
    );
    return calls;
}

describe('ShareDialog', () => {
    it('enables copy-link only after a creation response with the plain token', async () => {
        const link = { id: 1, role: 'viewer', expires_at: null, block_download: false };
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
    });
});

describe('VersionHistory', () => {
    const versions = [{ id: 5, version_number: 2, size: 10, created_by_name: 'Bob', created_at: 't' }];

    it('restores only after confirmation', async () => {
        const calls = mockApi({ '/api/v1/file/versions': () => ({ versions }) });
        render(<VersionHistory file={makeFile(1, 'a.txt')} canEdit onClose={vi.fn()} />);
        fireEvent.click(await screen.findByRole('button', { name: 'Khôi phục' }));
        expect(calls.some((c) => c.path.endsWith('/restore'))).toBe(false);
        fireEvent.click(screen.getByRole('button', { name: 'Xác nhận' }));
        await waitFor(() =>
            expect(calls.find((c) => c.path.endsWith('/restore'))?.body).toEqual({ id: 1, version_number: 2 }),
        );
    });

    it('hides restore without edit rights', async () => {
        mockApi({ '/api/v1/file/versions': () => ({ versions }) });
        render(<VersionHistory file={makeFile(1, 'a.txt')} canEdit={false} onClose={vi.fn()} />);
        await screen.findByText('v2');
        expect(screen.queryByRole('button', { name: 'Khôi phục' })).toBeNull();
    });
});

describe('PermissionDialog', () => {
    it('shows the access of the folder and goes back', async () => {
        const calls = mockApi({ '/api/v1/access/show': () => ({ members: [] }) });
        const onBack = vi.fn();
        render(<PermissionDialog folder={makeFolder(3, 'Docs')} onBack={onBack} />);
        await screen.findByText('Chưa chia sẻ cho ai.');
        expect(calls[0]).toEqual({
            path: '/api/v1/access/show',
            body: { shareable_type: 'folder', shareable_id: 3 },
        });
        fireEvent.click(screen.getByRole('button', { name: 'Quay lại' }));
        expect(onBack).toHaveBeenCalled();
    });
});

describe('StorageMeter', () => {
    it('computes a clamped percentage', () => {
        expect(usagePercent(50, 200)).toBe(25);
        expect(usagePercent(500, 200)).toBe(100);
        expect(usagePercent(5, 0)).toBe(0);
    });
});
