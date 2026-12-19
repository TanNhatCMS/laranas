// @vitest-environment jsdom
import { act, cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vite-plus/test';
import MigrationProgress from '@/components/disks/MigrationProgress';

afterEach(() => {
    cleanup();
    vi.useRealTimers();
    vi.unstubAllGlobals();
});

function mockList(statuses: string[]) {
    let n = 0;
    const fn = vi.fn(async () => {
        const status = statuses[Math.min(n++, statuses.length - 1)];
        const migration = {
            id: 1,
            source_disk_id: 1,
            target_disk_id: 2,
            status,
            total_files: 10,
            moved_files: 4,
            failed_files: 1,
            bytes_moved: 0,
            started_at: null,
            finished_at: null,
            created_at: null,
        };
        return { ok: true, json: async () => ({ success: true, data: { migrations: [migration] } }) };
    });
    vi.stubGlobal('fetch', fn);
    return fn;
}

describe('MigrationProgress polling', () => {
    it('polls every 3s while active and stops once finished', async () => {
        vi.useFakeTimers();
        const fetchMock = mockList(['running', 'running', 'completed']);
        render(<MigrationProgress disks={[]} />);
        await act(async () => {
            await vi.advanceTimersByTimeAsync(0);
        });
        expect(fetchMock).toHaveBeenCalledTimes(1);
        expect(screen.getByRole('progressbar').getAttribute('aria-valuenow')).toBe('50');
        await act(async () => {
            await vi.advanceTimersByTimeAsync(3000);
        });
        expect(fetchMock).toHaveBeenCalledTimes(2);
        await act(async () => {
            await vi.advanceTimersByTimeAsync(3000);
        });
        expect(fetchMock).toHaveBeenCalledTimes(3);
        await act(async () => {
            await vi.advanceTimersByTimeAsync(9000);
        });
        expect(fetchMock).toHaveBeenCalledTimes(3);
    });

    it('clears the interval on unmount', async () => {
        vi.useFakeTimers();
        const fetchMock = mockList(['queued']);
        const { unmount } = render(<MigrationProgress disks={[]} />);
        await act(async () => {
            await vi.advanceTimersByTimeAsync(0);
        });
        unmount();
        await act(async () => {
            await vi.advanceTimersByTimeAsync(9000);
        });
        expect(fetchMock).toHaveBeenCalledTimes(1);
    });
});
