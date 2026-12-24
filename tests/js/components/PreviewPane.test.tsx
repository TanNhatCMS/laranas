import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import type { FileItem } from '@/types/models';
import type { ItemKey } from '@/lib/browser/selection';
import BrowserShell from '@/components/BrowserShell';
import type { BrowserItem } from '@/components/browserTypes';
import PreviewPane, { previewKind } from '@/components/PreviewPane';

function file(id: number, name: string, size: number, type = 'file'): FileItem {
    return {
        id,
        name,
        size,
        type,
        _size: `${size} B`,
        folder_id: 1,
        path: `files/${name}`,
        created_at: '2024-01-01T00:00:00Z',
        updated_at: '2024-01-01T00:00:00Z',
        upload_by: 'tester',
    };
}

const A = file(1, 'a.png', 300, 'image');
const B = file(2, 'b.bin', 100);
const C = file(3, 'c.pdf', 200);
const FILES = [A, B, C];

const resolveUrl = vi.fn(async (f: FileItem) => `https://signed.test/${f.name}`);

afterEach(() => {
    cleanup();
    vi.clearAllMocks();
});

function renderPane(overrides: Partial<React.ComponentProps<typeof PreviewPane>> = {}) {
    const props = {
        file: A,
        files: FILES,
        onSelect: vi.fn(),
        onClose: vi.fn(),
        resolveUrl,
        allowDownload: true,
        ...overrides,
    };
    render(<PreviewPane {...props} />);
    return props;
}

describe('previewKind', () => {
    it('maps file names and types to a viewer', () => {
        expect(previewKind(A)).toBe('image');
        expect(previewKind(file(9, 'clip.mp4', 1))).toBe('video');
        expect(previewKind(C)).toBe('pdf');
        expect(previewKind(B)).toBe('unsupported');
        expect(previewKind(file(9, 'x.png', 1, 'link'))).toBe('unsupported');
        expect(previewKind(file(9, 'Báo cáo.DOCX', 1, 'document'))).toBe('office');
        expect(previewKind(file(9, 'luong.xlsx', 1, 'document'))).toBe('office');
        expect(previewKind(file(9, 'slide.pptx', 1, 'document'))).toBe('office');
        expect(previewKind(file(9, 'ghi-chu.txt', 1))).toBe('office');
        expect(previewKind(file(9, 'bang.csv', 1))).toBe('office');
        expect(previewKind(file(9, 'README.md', 1))).toBe('office');
        expect(previewKind(file(9, 'cu.doc', 1, 'document'))).toBe('unsupported');
    });
});

describe('PreviewPane', () => {
    it('opens an image preview from the signed URL', async () => {
        renderPane();
        const img = await screen.findByAltText('a.png');
        expect(img.getAttribute('src')).toBe('https://signed.test/a.png');
        expect(resolveUrl).toHaveBeenCalledWith(A);
    });

    it('renders a pdf in an iframe', async () => {
        renderPane({ file: C });
        const frame = await screen.findByTitle('c.pdf');
        expect(frame.getAttribute('src')).toBe('https://signed.test/c.pdf');
    });

    it('Previous and Next select the neighbouring file and are disabled at the ends', () => {
        const props = renderPane({ file: B });
        fireEvent.click(screen.getByRole('button', { name: 'Trước' }));
        expect(props.onSelect).toHaveBeenLastCalledWith(1);
        fireEvent.click(screen.getByRole('button', { name: 'Sau' }));
        expect(props.onSelect).toHaveBeenLastCalledWith(3);
        expect(screen.getByText('2 / 3')).toBeTruthy();

        cleanup();
        renderPane({ file: A });
        expect((screen.getByRole('button', { name: 'Trước' }) as HTMLButtonElement).disabled).toBe(true);
        expect((screen.getByRole('button', { name: 'Sau' }) as HTMLButtonElement).disabled).toBe(false);

        cleanup();
        renderPane({ file: C });
        expect((screen.getByRole('button', { name: 'Sau' }) as HTMLButtonElement).disabled).toBe(true);
    });

    it('arrow keys step and are ignored at the ends', () => {
        const props = renderPane({ file: A });
        fireEvent.keyDown(document, { key: 'ArrowLeft' });
        expect(props.onSelect).not.toHaveBeenCalled();
        fireEvent.keyDown(document, { key: 'ArrowRight' });
        expect(props.onSelect).toHaveBeenCalledWith(2);
    });

    it('Back button and Escape both close the preview', () => {
        const props = renderPane();
        fireEvent.click(screen.getByRole('button', { name: /Quay lại/ }));
        expect(props.onClose).toHaveBeenCalledTimes(1);
        fireEvent.keyDown(document, { key: 'Escape' });
        expect(props.onClose).toHaveBeenCalledTimes(2);
    });

    it('falls back to the details view for an unsupported type', async () => {
        renderPane({ file: B });
        const fallback = await screen.findByTestId('preview-unsupported');
        expect(fallback.textContent).toContain('b.bin');
        expect(fallback.textContent).toContain('Kích thước');
        expect(screen.queryByRole('img')).toBeNull();
    });

    it('falls back when the signed URL cannot be obtained', async () => {
        renderPane({ resolveUrl: async () => null });
        const fallback = await screen.findByTestId('preview-unsupported');
        expect(fallback.textContent).toContain('Không tải được bản xem trước.');
    });

    it('shows the text of an office file from the server preview', async () => {
        const doc = file(4, 'bao-cao.docx', 500, 'document');
        const loadOfficePreview = vi.fn(async () => ({
            kind: 'document' as const,
            truncated: false,
            blocks: [{ type: 'paragraph' as const, heading: 1, runs: [{ text: 'Báo cáo tháng 12' }] }],
        }));
        renderPane({ file: doc, files: [doc], loadOfficePreview });
        expect(await screen.findByRole('heading', { name: 'Báo cáo tháng 12' })).toBeTruthy();
        expect(loadOfficePreview).toHaveBeenCalledWith(doc);
        expect(await screen.findByRole('link', { name: 'Tải xuống' })).toBeTruthy();
    });

    it('shows the server message when an office file cannot be previewed', async () => {
        const doc = file(4, 'hong.xlsx', 500, 'document');
        const loadOfficePreview = vi.fn(async () => {
            throw new Error('Tập tin quá lớn để xem trước. Vui lòng tải xuống để xem.');
        });
        renderPane({ file: doc, files: [doc], loadOfficePreview });
        const fallback = await screen.findByTestId('preview-unsupported');
        expect(fallback.textContent).toContain('Tập tin quá lớn để xem trước.');
    });

    it('shows the download control only when allowed', async () => {
        renderPane({ allowDownload: true });
        const link = await screen.findByRole('link', { name: 'Tải xuống' });
        expect(link.getAttribute('href')).toBe('https://signed.test/a.png');
        cleanup();

        renderPane({ allowDownload: false });
        await screen.findByAltText('a.png');
        expect(screen.queryByRole('link', { name: 'Tải xuống' })).toBeNull();
    });
});

describe('BrowserShell preview integration', () => {
    let scrollTo: ReturnType<typeof vi.fn>;

    beforeEach(() => {
        scrollTo = vi.fn();
        Object.defineProperty(window, 'scrollTo', { value: scrollTo, configurable: true, writable: true });
        Object.defineProperty(window, 'scrollY', { value: 240, configurable: true, writable: true });
    });

    function Harness({ blockDownloadFor }: { blockDownloadFor?: number }) {
        const [previewId, setPreviewId] = useState<number | null>(null);
        const browserItems = new Map<ItemKey, BrowserItem>(
            FILES.map((f) => [
                `file:${f.id}` as ItemKey,
                {
                    key: `file:${f.id}`,
                    id: f.id,
                    kind: 'file',
                    name: f.name,
                    permissions: { canEdit: true, canDownload: true, blockDownload: f.id === blockDownloadFor },
                },
            ]),
        );
        return (
            <BrowserShell
                items={FILES}
                browserItems={browserItems}
                breadcrumb={[{ folderId: null, name: 'Home' }]}
                onNavigate={vi.fn()}
                onAction={vi.fn()}
                listProps={{ onOpen: (item) => setPreviewId(item.id) }}
                previewFileId={previewId}
                onPreviewChange={setPreviewId}
                resolveFileUrl={resolveUrl}
            />
        );
    }

    const names = () => screen.getAllByRole('button').map((b) => b.textContent);

    it('opens a file, replaces the list, and Escape restores the folder with its scroll position', async () => {
        render(<Harness />);
        fireEvent.click(screen.getByRole('button', { name: 'b.bin' }));
        expect(screen.getByRole('region', { name: 'Xem trước b.bin' })).toBeTruthy();
        expect(screen.queryByRole('button', { name: 'c.pdf' })).toBeNull();
        expect(scrollTo).toHaveBeenLastCalledWith(0, 0);

        fireEvent.keyDown(document, { key: 'Escape' });
        await waitFor(() => expect(screen.queryByRole('region')).toBeNull());
        expect(screen.getByRole('button', { name: 'c.pdf' })).toBeTruthy();
        expect(scrollTo).toHaveBeenLastCalledWith(0, 240);
    });

    it('Back button restores the folder list', async () => {
        render(<Harness />);
        fireEvent.click(screen.getByRole('button', { name: 'a.png' }));
        await screen.findByAltText('a.png');
        fireEvent.click(screen.getByRole('button', { name: /Quay lại/ }));
        expect(screen.queryByRole('region')).toBeNull();
        expect(screen.getByRole('button', { name: 'b.bin' })).toBeTruthy();
    });

    it('Previous and Next follow the current sort order, and the sort survives closing', async () => {
        render(<Harness />);
        // Sort by size ascending: b (100), c (200), a (300).
        fireEvent.click(screen.getByRole('button', { name: /Kích cỡ tệp/ }));
        fireEvent.click(screen.getByRole('button', { name: 'b.bin' }));
        expect(screen.getByText('1 / 3')).toBeTruthy();

        fireEvent.click(screen.getByRole('button', { name: 'Sau' }));
        expect(screen.getByRole('region', { name: 'Xem trước c.pdf' })).toBeTruthy();
        fireEvent.click(screen.getByRole('button', { name: 'Sau' }));
        expect(screen.getByRole('region', { name: 'Xem trước a.png' })).toBeTruthy();
        expect((screen.getByRole('button', { name: 'Sau' }) as HTMLButtonElement).disabled).toBe(true);

        fireEvent.click(screen.getByRole('button', { name: /Quay lại/ }));
        const order = names().filter((n) => /^[abc]\./.test(n ?? ''));
        expect(order).toEqual(['b.bin', 'c.pdf', 'a.png']);
        expect(screen.getByRole('button', { name: /Kích cỡ tệp/ }).getAttribute('aria-sort')).toBe('ascending');
    });

    it('omits the download control when the file has a block-download flag', async () => {
        render(<Harness blockDownloadFor={1} />);
        fireEvent.click(screen.getByRole('button', { name: 'a.png' }));
        await screen.findByAltText('a.png');
        expect(screen.queryByRole('link', { name: 'Tải xuống' })).toBeNull();

        await act(async () => {
            fireEvent.click(screen.getByRole('button', { name: 'Sau' }));
        });
        expect(await screen.findByRole('link', { name: 'Tải xuống' })).toBeTruthy();
    });
});
