// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vite-plus/test';
import InfoPanel, { activityGroup, toInfoItem } from '@/components/drive/InfoPanel';
import { viewShortcut } from '@/components/drive/ViewToggle';
import { stubAntdBrowserApis } from '../antdEnv';

const apiPost = vi.hoisted(() => vi.fn());
vi.mock('@/lib/api', () => ({ apiPost, convertBytes: (n: number) => `${n} B` }));

beforeAll(stubAntdBrowserApis);
afterEach(() => {
    cleanup();
    apiPost.mockReset();
});

const file = toInfoItem({
    id: 5,
    name: 'Báo cáo.pdf',
    size: 2048,
    type: 'document',
    folder_id: 3,
    location: 'PNH',
    upload_by: 'An',
    user_id: 1,
    created_at: '2026-10-21T08:00:00Z',
    updated_at: '2026-12-10T08:00:00Z',
});

function respond() {
    apiPost.mockImplementation(async (url: string) => {
        if (url === '/api/v1/folders') {
            return {
                success: true,
                data: { members: { admin: [{ id: 1, name: 'An', username: 'an' }], editors: [], viewers: [] } },
            };
        }
        if (url === '/api/v1/activity') {
            return {
                success: true,
                data: {
                    activities: [
                        {
                            id: 9,
                            action: 'updated',
                            causer: { id: 1, name: 'An', username: 'an' },
                            created_at: new Date().toISOString(),
                        },
                    ],
                },
            };
        }
        return { success: true, data: { comments: [] } };
    });
}

describe('InfoPanel', () => {
    it('shows only the empty state when nothing is selected and there is no folder context', () => {
        render(<InfoPanel item={null} onClose={() => undefined} />);
        expect(screen.getByText('Chọn một mục để xem chi tiết')).toBeTruthy();
        expect(screen.queryByRole('tab')).toBeNull();
    });

    it('shows the folder context with tabs when nothing is selected', () => {
        respond();
        render(<InfoPanel item={null} context={{ id: 3, name: 'Drive của tôi' }} onClose={() => undefined} />);
        expect(screen.getByRole('heading', { name: 'Drive của tôi' })).toBeTruthy();
        expect(screen.getByRole('tab', { name: 'Chi tiết' })).toBeTruthy();
        expect(screen.getByText('Chọn một mục để xem chi tiết')).toBeTruthy();
    });

    it('shows file details, people with access and the manage button', async () => {
        respond();
        const manage = vi.fn();
        render(<InfoPanel item={file} currentUserId={1} onClose={() => undefined} onManageAccess={manage} />);
        const details = screen.getByRole('region', { name: 'Thông tin chi tiết về tệp' });
        expect(within(details).getByText('2048 B')).toBeTruthy();
        expect(within(details).getByText('PNH')).toBeTruthy();
        expect(within(details).getByText('tôi')).toBeTruthy();
        expect(within(details).getByText('10 thg 12, 2026')).toBeTruthy();
        await waitFor(() => expect(screen.getByText(/1 người có quyền/)).toBeTruthy());
        expect(apiPost).toHaveBeenCalledWith('/api/v1/folders', { id: 3 });
        fireEvent.click(screen.getByRole('button', { name: 'Quản lý quyền truy cập' }));
        expect(manage).toHaveBeenCalled();
    });

    it('lists activity grouped by time in the Hoạt động tab', async () => {
        respond();
        render(<InfoPanel item={file} currentUserId={1} onClose={() => undefined} />);
        fireEvent.click(screen.getByRole('tab', { name: 'Hoạt động' }));
        await waitFor(() => expect(screen.getByText('Bạn đã chỉnh sửa một mục')).toBeTruthy());
        expect(screen.getByRole('region', { name: 'Hôm nay' })).toBeTruthy();
        expect(apiPost).toHaveBeenCalledWith('/api/v1/activity', { subject_type: 'file', subject_id: 5 });
    });

    it('closes from the X button', () => {
        const onClose = vi.fn();
        render(<InfoPanel item={null} onClose={onClose} />);
        fireEvent.click(screen.getByRole('button', { name: 'Đóng thông tin chi tiết' }));
        expect(onClose).toHaveBeenCalled();
    });
});

describe('activityGroup', () => {
    it('buckets by recency', () => {
        const now = new Date('2026-12-11T12:00:00');
        expect(activityGroup('2026-12-11T08:00:00', now)).toBe('Hôm nay');
        expect(activityGroup('2026-12-07T08:00:00', now)).toBe('7 ngày qua');
        expect(activityGroup('2026-11-20T08:00:00', now)).toBe('30 ngày qua');
        expect(activityGroup('2026-03-01T08:00:00', now)).toBe('Năm nay');
        expect(activityGroup('2024-03-01T08:00:00', now)).toBe('Trước đó');
    });
});

describe('viewShortcut D', () => {
    it('toggles details after Alt+V', () => {
        expect(viewShortcut({ key: 'd', altKey: false, ctrlKey: false, metaKey: false }, true)).toEqual({
            pending: false,
            details: true,
        });
    });
});
