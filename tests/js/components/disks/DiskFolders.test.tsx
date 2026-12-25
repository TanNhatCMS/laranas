// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vite-plus/test';
import DiskFolders from '@/components/disks/DiskFolders';
import type { StorageDisk } from '@/types/models';
import { stubAntdBrowserApis } from '../../antdEnv';

beforeEach(stubAntdBrowserApis);
afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
});

it('shows folder members and assigns a selected user', async () => {
    const calls: { path: string; body: Record<string, unknown> }[] = [];
    vi.stubGlobal(
        'fetch',
        vi.fn(async (path: string, init: RequestInit) => {
            calls.push({
                path,
                body: JSON.parse(typeof init.body === 'string' ? init.body : '{}') as Record<string, unknown>,
            });
            const data = path.endsWith('/folders')
                ? {
                      folders: [
                          {
                              id: 3,
                              name: 'Tài liệu',
                              members: { admin: [{ id: 1, name: 'An', username: 'an' }], editors: [], viewers: [] },
                          },
                      ],
                  }
                : path.endsWith('/list-user')
                  ? { users: [{ id: 2, name: 'Bình', username: 'binh' }] }
                  : {};
            return new Response(JSON.stringify({ success: true, data }));
        }),
    );
    render(<DiskFolders disk={{ id: 7, name: 'NAS' } as StorageDisk} />);
    expect(await screen.findByText('An (an)')).toBeTruthy();
    fireEvent.mouseDown(screen.getByLabelText('Người dùng cho Tài liệu'));
    fireEvent.click(await screen.findByText('Bình (binh)'));
    fireEvent.click(screen.getByRole('button', { name: 'Gán' }));
    await waitFor(() =>
        expect(calls.find((call) => call.path.endsWith('/folders/members'))?.body).toEqual({
            disk_id: 7,
            folder_id: 3,
            user_id: 2,
            role: 'editor',
        }),
    );
});
