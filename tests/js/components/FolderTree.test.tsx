// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vite-plus/test';
import FolderTree from '@/components/drive/FolderTree';

const apiPost = vi.hoisted(() => vi.fn());
vi.mock('@/lib/api', () => ({ apiPost }));
vi.mock('@inertiajs/react', () => ({ router: { visit: vi.fn() } }));

afterEach(() => {
    cleanup();
    apiPost.mockReset();
});

describe('FolderTree', () => {
    it('lists top-level folders, loads children on expand and opens a folder', async () => {
        apiPost.mockImplementation(async (url: string) =>
            url === '/api/v1/auth/my-folder'
                ? { success: true, data: { folders: [{ id: 1, name: 'Kho' }] } }
                : { success: true, data: { folders: { children: [{ id: 2, name: 'Báo cáo' }] } } },
        );
        const onOpen = vi.fn();
        render(<FolderTree currentFolderId={2} onOpen={onOpen} />);

        await waitFor(() => expect(screen.getByText('Kho')).toBeTruthy());
        expect(screen.queryByText('Báo cáo')).toBeNull();

        fireEvent.click(screen.getByRole('button', { name: 'Mở rộng Kho' }));
        await waitFor(() => expect(screen.getByText('Báo cáo')).toBeTruthy());
        expect(apiPost).toHaveBeenCalledWith('/api/v1/folders', { id: 1 });
        expect(screen.getByText('Báo cáo').closest('button')?.getAttribute('aria-current')).toBe('page');

        fireEvent.click(screen.getByText('Báo cáo'));
        expect(onOpen).toHaveBeenCalledWith(2);
    });
});
