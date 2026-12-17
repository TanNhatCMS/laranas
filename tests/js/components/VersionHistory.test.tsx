// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vite-plus/test';
import VersionHistory from '@/components/VersionHistory';
import { makeFile } from './shellTestFixtures';

afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
});

const versions = [
    { id: 5, version_number: 2, size: 2048, created_by_name: 'Bob', created_at: '2024-02-02' },
    { id: 4, version_number: 1, size: 10, created_by_name: 'Amy', created_at: '2024-01-01' },
];

function mockApi() {
    const calls: { path: string; body: Record<string, unknown> }[] = [];
    vi.stubGlobal(
        'fetch',
        vi.fn(async (path: string, init: { body: string }) => {
            calls.push({ path, body: JSON.parse(init.body) as Record<string, unknown> });
            const data = path === '/api/v1/file/versions' ? { versions } : {};
            return { ok: true, json: async () => ({ success: true, data }) };
        }),
    );
    return calls;
}

describe('VersionHistory', () => {
    it('renders version, size, creator and time columns', async () => {
        mockApi();
        render(<VersionHistory file={makeFile(1, 'a.txt')} canEdit onClose={vi.fn()} />);
        await screen.findByText('v2');
        for (const h of ['Phiên bản', 'Kích thước', 'Người tạo', 'Thời gian']) {
            expect(screen.getByText(h)).toBeTruthy();
        }
        expect(screen.getByText('Bob')).toBeTruthy();
        expect(screen.getByText('Amy')).toBeTruthy();
        expect(screen.getByText('2024-02-02')).toBeTruthy();
        expect(screen.getAllByRole('row').length).toBe(3);
    });

    it('cancelling the confirmation does not restore', async () => {
        const calls = mockApi();
        render(<VersionHistory file={makeFile(1, 'a.txt')} canEdit onClose={vi.fn()} />);
        fireEvent.click((await screen.findAllByRole('button', { name: 'Khôi phục' }))[1]);
        expect(screen.getByRole('alertdialog').textContent).toContain('v1');
        fireEvent.click(screen.getByRole('button', { name: 'Hủy' }));
        expect(screen.queryByRole('alertdialog')).toBeNull();
        expect(calls.some((c) => c.path.endsWith('/restore'))).toBe(false);
    });

    it('restores the chosen version after confirmation and calls onRestored', async () => {
        const calls = mockApi();
        const onRestored = vi.fn();
        render(<VersionHistory file={makeFile(1, 'a.txt')} canEdit onClose={vi.fn()} onRestored={onRestored} />);
        fireEvent.click((await screen.findAllByRole('button', { name: 'Khôi phục' }))[1]);
        fireEvent.click(screen.getByRole('button', { name: 'Xác nhận' }));
        await waitFor(() => expect(onRestored).toHaveBeenCalled());
        expect(calls.find((c) => c.path.endsWith('/restore'))?.body).toEqual({ id: 1, version_number: 1 });
    });

    it('shows the empty state when there are no versions', async () => {
        vi.stubGlobal(
            'fetch',
            vi.fn(async () => ({ ok: true, json: async () => ({ success: true, data: { versions: [] } }) })),
        );
        render(<VersionHistory file={makeFile(1, 'a.txt')} canEdit onClose={vi.fn()} />);
        expect(await screen.findByText('Chưa có phiên bản nào.')).toBeTruthy();
    });
});
