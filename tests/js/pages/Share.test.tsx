import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import Share from '@/pages/Share';
import type { FileItem } from '@/types/models';

vi.mock('@inertiajs/react', () => ({ Head: () => null }));

function file(id: number, name: string): FileItem {
    return {
        id,
        name,
        size: 2048,
        type: 'document',
        _size: '2 KB',
        folder_id: 5,
        path: `files/${name}`,
        created_at: '2024-01-01T00:00:00Z',
        updated_at: '2024-01-01T00:00:00Z',
        upload_by: 'tester',
    };
}

const link = (canDownload: boolean) => ({
    role: 'viewer',
    expires_at: null,
    block_download: !canDownload,
    can_download: canDownload,
});

type Handler = (body: Record<string, unknown>) => { status: number; body: unknown } | Blob;
let routes: Record<string, Handler>;
let calls: { url: string; body: Record<string, unknown> }[];

beforeEach(() => {
    calls = [];
    vi.stubGlobal(
        'fetch',
        vi.fn(async (url: string, init: RequestInit) => {
            const body = JSON.parse(init.body as string) as Record<string, unknown>;
            calls.push({ url, body });
            const result = routes[url]?.(body) ?? { status: 404, body: { success: false, message: 'không có' } };
            if (result instanceof Blob) return new Response(result, { status: 200 });
            return new Response(JSON.stringify(result.body), {
                status: result.status,
                headers: { 'Content-Type': 'application/json' },
            });
        }),
    );
});

afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
});

describe('Share page', () => {
    it('shows a clear message for an invalid or expired link', async () => {
        routes = {
            '/api/v1/share/access': () => ({
                status: 404,
                body: { success: false, message: 'Liên kết chia sẻ không tồn tại hoặc đã hết hạn.' },
            }),
        };
        render(<Share token="bad" />);
        expect((await screen.findByRole('alert')).textContent).toContain('không tồn tại hoặc đã hết hạn');
    });

    it('previews a shared Word file and hides the download button when downloads are blocked', async () => {
        routes = {
            '/api/v1/share/access': () => ({
                status: 200,
                body: { success: true, data: { type: 'file', link: link(false), file: file(9, 'bao-cao.docx') } },
            }),
            '/api/v1/share/preview': () => ({
                status: 200,
                body: {
                    success: true,
                    data: {
                        kind: 'document',
                        truncated: false,
                        blocks: [{ type: 'paragraph', heading: 1, runs: [{ text: 'Báo cáo' }] }],
                    },
                },
            }),
        };
        render(<Share token="tok" />);
        expect(await screen.findByRole('heading', { name: 'Báo cáo' })).toBeTruthy();
        expect(calls.find((c) => c.url === '/api/v1/share/preview')?.body).toEqual({ token: 'tok', file_id: 9 });
        expect(screen.queryByRole('button', { name: 'Tải xuống' })).toBeNull();
    });

    it('lists a shared folder, opens a subfolder and previews a file in it', async () => {
        const root = { id: 5, name: 'Dự án', folder_id: null };
        const child = { id: 6, name: 'Hợp đồng', folder_id: 5 };
        routes = {
            '/api/v1/share/access': (body) =>
                body.folder_id === 6
                    ? {
                          status: 200,
                          body: {
                              success: true,
                              data: {
                                  type: 'folder',
                                  link: link(true),
                                  folder: child,
                                  folders: [],
                                  files: [file(11, 'ghi-chu.txt')],
                              },
                          },
                      }
                    : {
                          status: 200,
                          body: {
                              success: true,
                              data: { type: 'folder', link: link(true), folder: root, folders: [child], files: [] },
                          },
                      },
            '/api/v1/share/preview': () => ({
                status: 200,
                body: { success: true, data: { kind: 'text', truncated: false, text: 'Nội dung ghi chú' } },
            }),
        };
        render(<Share token="tok" />);
        fireEvent.click(await screen.findByRole('button', { name: /Hợp đồng/ }));
        fireEvent.click(await screen.findByRole('button', { name: /ghi-chu\.txt/ }));
        expect(await screen.findByText('Nội dung ghi chú')).toBeTruthy();
        expect(screen.getByRole('button', { name: 'Tải xuống' })).toBeTruthy();

        fireEvent.click(screen.getByRole('button', { name: '← Quay lại' }));
        fireEvent.click(await screen.findByRole('button', { name: '← Thư mục cha' }));
        await waitFor(() => expect(screen.getByRole('button', { name: /Hợp đồng/ })).toBeTruthy());
        expect(screen.queryByRole('button', { name: '← Thư mục cha' })).toBeNull();
    });

    it('offers a download for files it cannot preview', async () => {
        routes = {
            '/api/v1/share/access': () => ({
                status: 200,
                body: { success: true, data: { type: 'file', link: link(true), file: file(9, 'goi.zip') } },
            }),
        };
        render(<Share token="tok" />);
        expect((await screen.findByTestId('shared-preview-unavailable')).textContent).toContain('tải xuống');
        expect(calls.some((c) => c.url === '/api/v1/share/preview')).toBe(false);
    });
});
