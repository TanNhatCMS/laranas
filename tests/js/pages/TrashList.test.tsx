// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import TrashList from '@/pages/TrashList';
import { makeFile, makeFolder } from '../components/shellTestFixtures';

interface Call {
    path: string;
    body: Record<string, unknown>;
}

let calls: Call[];
let failing: Set<string>;
let trash: { folders: unknown[]; files: unknown[] };

beforeEach(() => {
    localStorage.clear();
    calls = [];
    failing = new Set();
    trash = {
        folders: [makeFolder(10, 'Old folder', { days_remaining: 3 })],
        files: [
            makeFile(1, 'old.txt', 10, { days_remaining: 0 }),
            makeFile(2, 'other.txt', 10, { days_remaining: 12 }),
        ],
    };
    vi.stubGlobal(
        'fetch',
        vi.fn(async (path: string, init: RequestInit) => {
            const body = JSON.parse(typeof init.body === 'string' ? init.body : '{}') as Record<string, unknown>;
            calls.push({ path, body });
            const json =
                path === '/api/v1/trash'
                    ? { success: true, data: { trash } }
                    : failing.has(`${path}:${String(body.id)}`)
                      ? { success: false, message: 'Not allowed' }
                      : { success: true };
            return { ok: true, json: async () => json } as Response;
        }),
    );
});

afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
});

const actions = () => calls.filter((c) => c.path !== '/api/v1/trash');

async function renderTrash() {
    const props = { onBack: vi.fn(), onChanged: vi.fn() };
    render(<TrashList {...props} />);
    await screen.findByTestId('row-file-1');
    return props;
}

describe('TrashList days remaining (Requirement 9.12)', () => {
    it('shows the days left for each trashed item', async () => {
        await renderTrash();
        const days = (id: string) => within(screen.getByTestId(id)).getByTestId('days-remaining').textContent;
        expect(days('row-folder-10')).toBe('Còn 3 ngày');
        expect(days('row-file-2')).toBe('Còn 12 ngày');
        expect(days('row-file-1')).toBe('Sắp bị xóa');
    });

    it('shows the Trash empty state when nothing is trashed', async () => {
        trash = { folders: [], files: [] };
        render(<TrashList onBack={vi.fn()} onChanged={vi.fn()} />);
        expect(await screen.findByText('Trash is empty')).toBeTruthy();
    });
});

describe('TrashList actions (Requirement 9.13)', () => {
    it('restores one item from its row menu', async () => {
        const { onChanged } = await renderTrash();
        fireEvent.click(screen.getByLabelText('Hành động cho old.txt'));
        fireEvent.click(screen.getByRole('menuitem', { name: 'Khôi phục' }));
        await waitFor(() => expect(onChanged).toHaveBeenCalled());
        expect(actions()).toEqual([{ path: '/api/v1/file/restore', body: { id: 1 } }]);
        expect(await screen.findByText('Đã khôi phục.')).toBeTruthy();
    });

    it('restores the whole Selection, one request per item', async () => {
        const { onChanged } = await renderTrash();
        fireEvent.click(screen.getByLabelText('Chọn Old folder'));
        fireEvent.click(screen.getByLabelText('Chọn other.txt'));
        fireEvent.click(screen.getByRole('button', { name: 'Khôi phục' }));
        await waitFor(() => expect(onChanged).toHaveBeenCalled());
        expect(actions()).toEqual([
            { path: '/api/v1/folders/restore', body: { id: 10 } },
            { path: '/api/v1/file/restore', body: { id: 2 } },
        ]);
    });

    it('deletes permanently after confirmation', async () => {
        vi.spyOn(window, 'confirm').mockReturnValue(true);
        const { onChanged } = await renderTrash();
        fireEvent.click(screen.getByLabelText('Chọn Old folder'));
        fireEvent.click(screen.getByRole('button', { name: 'Xóa vĩnh viễn' }));
        await waitFor(() => expect(onChanged).toHaveBeenCalled());
        expect(actions()).toEqual([{ path: '/api/v1/folders/delete-permanently', body: { id: 10 } }]);
        expect(await screen.findByText('Đã xóa vĩnh viễn.')).toBeTruthy();
    });

    it('sends nothing when the permanent delete is not confirmed', async () => {
        vi.spyOn(window, 'confirm').mockReturnValue(false);
        await renderTrash();
        fireEvent.click(screen.getByLabelText('Hành động cho old.txt'));
        fireEvent.click(screen.getByRole('menuitem', { name: 'Xóa vĩnh viễn' }));
        expect(actions()).toEqual([]);
    });

    it('keeps successes and lists each failure with its reason', async () => {
        failing.add('/api/v1/file/restore:2');
        await renderTrash();
        fireEvent.click(screen.getByLabelText('Chọn Old folder'));
        fireEvent.click(screen.getByLabelText('Chọn other.txt'));
        fireEvent.click(screen.getByRole('button', { name: 'Khôi phục' }));
        const dialog = await screen.findByRole('alertdialog');
        expect(within(dialog).getByText(/1 item succeeded/)).toBeTruthy();
        expect(within(dialog).getByText('other.txt')).toBeTruthy();
        expect(within(dialog).getByText(/Not allowed/)).toBeTruthy();
        fireEvent.click(within(dialog).getByRole('button', { name: 'Close' }));
        expect(screen.queryByRole('alertdialog')).toBeNull();
    });

    it('calls onBack from the back button', async () => {
        const { onBack } = await renderTrash();
        fireEvent.click(screen.getByRole('button', { name: /Quay lại/ }));
        expect(onBack).toHaveBeenCalled();
    });
});
