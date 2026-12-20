// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vite-plus/test';
import { shortDate } from '@/components/drive/fileIcon';
import Home, { suggestions, type DriveEntry } from '@/pages/Home';
import { readDriveParams } from '@/pages/MyDrive';
import { stubAntdBrowserApis } from '../antdEnv';

const apiPost = vi.hoisted(() => vi.fn());

vi.mock('@inertiajs/react', () => ({
    Head: () => null,
    Link: ({ href, children, ...rest }: { href: string; children: ReactNode; className?: string }) => (
        <a href={href} {...rest}>
            {children}
        </a>
    ),
    router: { visit: vi.fn() },
    usePage: () => ({
        props: { auth: { user: { id: 1, name: 'An', username: 'an' }, role: 'member' } },
        url: window.location.pathname + window.location.search,
    }),
}));
vi.mock('@/lib/api', () => ({ apiPost, convertBytes: (n: number) => `${n} B` }));

beforeAll(() => {
    stubAntdBrowserApis();
    // A wide screen, so the table shows its responsive Chủ sở hữu and Vị trí columns.
    window.matchMedia = ((query: string) => ({
        matches: true,
        media: query,
        onchange: null,
        addListener: () => undefined,
        removeListener: () => undefined,
        addEventListener: () => undefined,
        removeEventListener: () => undefined,
        dispatchEvent: () => false,
    })) as typeof window.matchMedia;
});

afterEach(() => {
    cleanup();
    apiPost.mockReset();
    window.history.replaceState(null, '', '/');
});

const folder = (id: number, name: string): DriveEntry => ({
    id,
    name,
    item_type: 'folder',
    location: null,
    updated_at: '2026-12-10T08:00:00Z',
});
const file = (id: number, name: string, extra: Partial<DriveEntry> = {}): DriveEntry => ({
    id,
    name,
    item_type: 'file',
    size: 10,
    type: 'document',
    folder_id: 3,
    user_id: 1,
    upload_by: 'An',
    location: 'Báo cáo',
    created_at: '2026-12-01T08:00:00Z',
    updated_at: '2026-12-10T08:00:00Z',
    ...extra,
});

function respond(byUrl: Record<string, unknown>) {
    apiPost.mockImplementation(async (url: string) => ({ success: true, data: byUrl[url] ?? {} }));
}

describe('suggestions', () => {
    it('splits recent items into at most 6 folders and 10 files, keeping their order', () => {
        const items = [
            ...Array.from({ length: 8 }, (_, i) => folder(i + 1, `F${i}`)),
            ...Array.from({ length: 12 }, (_, i) => file(i + 100, `f${i}.pdf`)),
        ];
        const { folders, files } = suggestions(items);
        expect(folders.map((f) => f.id)).toEqual([1, 2, 3, 4, 5, 6]);
        expect(files).toHaveLength(10);
        expect(files[0].id).toBe(100);
    });

    it('keeps every loaded file when expanded and says whether there is more', () => {
        const items = Array.from({ length: 12 }, (_, i) => file(i + 100, `f${i}.pdf`));
        expect(suggestions(items, true).files).toHaveLength(12);
        expect(suggestions(items).more).toBe(true);
        expect(suggestions(items.slice(0, 10)).more).toBe(false);
    });
});

describe('shortDate', () => {
    it('formats like Drive and adds the year only for other years', () => {
        const now = new Date('2026-12-11T00:00:00');
        expect(shortDate('2026-12-10T08:00:00', now)).toBe('10 thg 12');
        expect(shortDate('2025-03-11T08:00:00', now)).toBe('11 thg 3, 2025');
        expect(shortDate(null, now)).toBe('');
        expect(shortDate('2026-12-11T09:32:00', new Date('2026-12-11T18:00:00'))).toBe('09:32');
    });
});

describe('readDriveParams', () => {
    it('reads folder, trash view and new action', () => {
        expect(readDriveParams('?folder=12&view=trash&new=upload&preview=7')).toEqual({
            folder: 12,
            preview: 7,
            trash: true,
            action: 'upload',
        });
        expect(readDriveParams('?folder=abc&new=delete')).toEqual({
            folder: null,
            preview: null,
            trash: false,
            action: null,
        });
    });
});

describe('Home page', () => {
    it('shows the welcome title with suggested folders and files from recent items', async () => {
        respond({
            '/api/v1/recent': { items: { data: [folder(2, 'Kế toán'), file(5, 'Hóa đơn.pdf')] } },
            '/api/v1/storage/usage': { used_bytes: 1, quota_bytes: 10 },
        });
        render(<Home />);
        expect(screen.getByText('Chào mừng bạn đến với LaraNAS')).toBeTruthy();
        await waitFor(() => expect(screen.getByText('Kế toán')).toBeTruthy());
        expect(screen.getByRole('region', { name: 'Thư mục đề xuất' })).toBeTruthy();
        const files = screen.getByRole('region', { name: 'Tệp đề xuất' });
        expect(files.textContent).toContain('Hóa đơn.pdf');
        expect(files.textContent).toContain('tôi');
        expect(files.textContent).toContain('Báo cáo');
        expect(screen.getByRole('link', { name: /Trang chủ/ }).getAttribute('aria-current')).toBe('page');
    });

    it('selects a file on click and shows it in the details panel opened by ⓘ', async () => {
        window.localStorage.removeItem('laranas.infoPanel');
        respond({ '/api/v1/recent': { items: { data: [file(5, 'Hóa đơn.pdf')] } } });
        render(<Home />);
        await waitFor(() => expect(screen.getByText('Hóa đơn.pdf')).toBeTruthy());
        expect(screen.queryByRole('complementary', { name: 'Thông tin chi tiết' })).toBeNull();

        fireEvent.click(screen.getByRole('button', { name: 'Xem chi tiết' }));
        const panel = screen.getByRole('complementary', { name: 'Thông tin chi tiết' });
        expect(within(panel).getByText('Chọn một mục để xem chi tiết')).toBeTruthy();

        fireEvent.click(screen.getByText('Hóa đơn.pdf'));
        expect(within(panel).getByRole('heading', { name: 'Hóa đơn.pdf' })).toBeTruthy();
        expect(window.localStorage.getItem('laranas.infoPanel')).toBe('open');
    });

    it('switches the suggested files to cards with the owner and the reason', async () => {
        respond({ '/api/v1/recent': { items: { data: [file(5, 'Hóa đơn.pdf')] } } });
        render(<Home />);
        await waitFor(() => expect(screen.getByText('Hóa đơn.pdf')).toBeTruthy());
        fireEvent.click(screen.getByRole('button', { name: 'Bố cục dạng lưới' }));
        const cards = screen.getByRole('list', { name: 'Tệp' });
        expect(within(cards).getByText('Hóa đơn.pdf')).toBeTruthy();
        expect(within(cards).getByText(/^Bạn đã sửa đổi • /)).toBeTruthy();
        expect(cards.querySelector('[data-file-icon="pdf"]')).not.toBeNull();
    });

    it('right-click opens the item menu, and Đổi tên renames through the update endpoint', async () => {
        respond({ '/api/v1/recent': { items: { data: [file(5, 'Hóa đơn.pdf')] } } });
        render(<Home />);
        await waitFor(() => expect(screen.getByText('Hóa đơn.pdf')).toBeTruthy());
        fireEvent.contextMenu(screen.getByText('Hóa đơn.pdf'));
        expect(screen.getByRole('toolbar', { name: 'Thao tác với mục đã chọn' })).toBeTruthy();
        await waitFor(() => expect(screen.getByText('Đổi tên')).toBeTruthy());
        fireEvent.click(screen.getByText('Đổi tên'));
        const input = await screen.findByLabelText('Tên mới');
        fireEvent.change(input, { target: { value: 'Hóa đơn 2.pdf' } });
        fireEvent.click(screen.getByRole('button', { name: 'OK' }));
        await waitFor(() =>
            expect(apiPost).toHaveBeenCalledWith('/api/v1/file/update', { id: 5, name: 'Hóa đơn 2.pdf' }),
        );
        await waitFor(() =>
            expect(within(screen.getByRole('region', { name: 'Tệp đề xuất' })).getByText('Hóa đơn 2.pdf')).toBeTruthy(),
        );
        expect(
            within(screen.getByRole('navigation', { name: 'Vị trí mục đã chọn' })).getByText('Hóa đơn 2.pdf'),
        ).toBeTruthy();
    });

    it('"Không phải đề xuất hữu ích" hides the file and remembers it', async () => {
        window.localStorage.removeItem('laranas.hiddenSuggestions');
        respond({ '/api/v1/recent': { items: { data: [file(5, 'Hóa đơn.pdf'), file(6, 'Khác.pdf')] } } });
        render(<Home />);
        await waitFor(() => expect(screen.getByText('Hóa đơn.pdf')).toBeTruthy());
        fireEvent.contextMenu(screen.getByText('Hóa đơn.pdf'));
        fireEvent.click(await screen.findByText('Không phải đề xuất hữu ích'));
        await waitFor(() => expect(screen.queryByText('Hóa đơn.pdf')).toBeNull());
        expect(screen.getByText('Khác.pdf')).toBeTruthy();
        expect(JSON.parse(window.localStorage.getItem('laranas.hiddenSuggestions') ?? '[]')).toEqual(['file:5']);
    });

    it('"Xem thêm" shows more files in place and "Ẩn bớt" hides them again', async () => {
        const many = Array.from({ length: 12 }, (_, i) => file(i + 100, `Tệp ${i}.pdf`));
        respond({ '/api/v1/recent': { items: { data: many } } });
        render(<Home />);
        await waitFor(() => expect(screen.getByText('Tệp 0.pdf')).toBeTruthy());
        expect(screen.queryByText('Tệp 11.pdf')).toBeNull();

        fireEvent.click(screen.getByRole('button', { name: 'Xem thêm' }));
        expect(screen.getByText('Tệp 11.pdf')).toBeTruthy();
        expect(window.location.pathname).not.toBe('/recent');

        fireEvent.click(screen.getByRole('button', { name: 'Ẩn bớt' }));
        expect(screen.queryByText('Tệp 11.pdf')).toBeNull();
    });

    it('has no "Xem thêm" when every suggested file already shows', async () => {
        respond({ '/api/v1/recent': { items: { data: [file(7, 'Biên bản.pdf')] } } });
        render(<Home />);
        await waitFor(() => expect(screen.getByText('Biên bản.pdf')).toBeTruthy());
        expect(screen.queryByRole('button', { name: 'Xem thêm' })).toBeNull();
    });

    it('searches everything when the page opens with ?q=', async () => {
        window.history.replaceState(null, '', '/?q=hoa');
        respond({ '/api/v1/file/search': { folders: [], files: [file(5, 'Hóa đơn.pdf')] } });
        render(<Home />);
        await waitFor(() => expect(screen.getByText('Kết quả tìm kiếm cho “hoa”')).toBeTruthy());
        expect(apiPost).toHaveBeenCalledWith('/api/v1/file/search', { name: 'hoa' });
        await waitFor(() => expect(screen.getByText('Hóa đơn.pdf')).toBeTruthy());
    });
});
