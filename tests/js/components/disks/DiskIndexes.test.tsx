// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import DiskIndexes, { INDEX_POLL_MS } from '@/components/disks/DiskIndexes';
import type { StorageDisk } from '@/types/models';
import { stubAntdBrowserApis } from '../../antdEnv';

beforeEach(stubAntdBrowserApis);

afterEach(() => {
    cleanup();
    vi.useRealTimers();
    vi.unstubAllGlobals();
});

const disk = { id: 7, name: 'NAS', read_only: false } as StorageDisk;

function run(status: string) {
    return {
        id: 1,
        disk_id: 7,
        path: 'photos',
        folder: { id: 3, name: 'photos' },
        user: { id: 5, name: 'An', username: 'an' },
        reassign: false,
        status,
        total_files: 4,
        indexed_files: 3,
        known_files: 1,
        reassigned_files: 0,
        failed_files: 0,
        error: null,
        started_at: null,
        finished_at: null,
        created_at: null,
    };
}

function mockApi(statuses: string[]) {
    const calls: { url: string; body: Record<string, unknown> }[] = [];
    let listed = 0;
    vi.stubGlobal(
        'fetch',
        vi.fn(async (url: string, init?: RequestInit) => {
            const body = JSON.parse((init?.body as string | undefined) ?? '{}') as Record<string, unknown>;
            calls.push({ url, body });
            let data: unknown = {};
            if (url.endsWith('/disks/browse')) {
                data =
                    body.path === 'photos'
                        ? { path: 'photos', directories: [], files: 4 }
                        : { path: '', directories: ['photos'], files: 0 };
            } else if (url.endsWith('/list-user')) {
                data = { users: [{ id: 5, name: 'An', username: 'an' }] };
            } else if (url.endsWith('/disks/indexes')) {
                const status = statuses[Math.min(listed++, statuses.length - 1)];
                data = { indexes: status ? [run(status)] : [] };
            }
            return { ok: true, json: async () => ({ success: true, data }) };
        }),
    );
    return calls;
}

describe('DiskIndexes', () => {
    it('indexes the opened directory for the chosen user', async () => {
        const calls = mockApi(['', 'completed']);
        render(<DiskIndexes disk={disk} />);
        fireEvent.click(await screen.findByRole('button', { name: /photos/ }));
        await screen.findByText('4 tệp nằm trực tiếp trong thư mục này');
        const start = screen.getByRole<HTMLButtonElement>('button', { name: 'Bắt đầu index' });
        expect(start.disabled).toBe(true);
        fireEvent.mouseDown(screen.getByLabelText('Người dùng nhận dữ liệu'));
        fireEvent.click(await screen.findByText('An (an)'));
        fireEvent.mouseDown(screen.getByLabelText('Vai trò trên thư mục'));
        fireEvent.click(await screen.findByText('Chỉ xem'));
        fireEvent.click(start);
        await screen.findByText('Hoàn tất');
        expect(calls.find((c) => c.url.endsWith('/indexes/create'))?.body).toEqual({
            disk_id: 7,
            path: 'photos',
            user_id: 5,
            role: 'viewer',
            name: '',
            reassign: false,
        });
        expect(screen.getByText('4 tệp · Mới 3 · Đã có 1 · Đổi chủ 0 · Lỗi 0')).toBeTruthy();
    });

    it('polls while a run is active and blocks a second one', async () => {
        vi.useFakeTimers();
        const calls = mockApi(['running', 'completed']);
        const listed = () => calls.filter((c) => c.url.endsWith('/disks/indexes')).length;
        render(<DiskIndexes disk={disk} />);
        await act(async () => vi.advanceTimersByTimeAsync(0));
        expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Bắt đầu index' }).disabled).toBe(true);
        await act(async () => vi.advanceTimersByTimeAsync(INDEX_POLL_MS));
        expect(listed()).toBe(2);
        await act(async () => vi.advanceTimersByTimeAsync(INDEX_POLL_MS * 3));
        expect(listed()).toBe(2);
    });

    it('says what deleting does unless the disk is read-only', async () => {
        mockApi(['']);
        const { rerender } = render(<DiskIndexes disk={disk} />);
        expect(screen.getByText(/sẽ xóa hoặc đổi tệp gốc trên ổ/)).toBeTruthy();
        rerender(<DiskIndexes disk={{ ...disk, read_only: true }} />);
        await waitFor(() => expect(screen.getByText(/tệp gốc không bị sửa hay xóa/)).toBeTruthy());
    });
});
