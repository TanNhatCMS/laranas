// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import type { PersonalStats, SystemStats, TeamStats } from '@/components/dashboard/widgets';
import AdminDashboard from '@/pages/admin/Dashboard';
import ManagerDashboard from '@/pages/manager/Dashboard';
import MemberDashboard from '@/pages/member/Dashboard';
import { stubAntdBrowserApis } from '../antdEnv';

vi.mock('@inertiajs/react', () => ({
    Head: () => null,
    Link: ({ href, children }: { href: string; children: ReactNode }) => <a href={href}>{children}</a>,
    router: { visit: vi.fn() },
    usePage: () => ({ props: { auth: { user: { id: 1, name: 'An', username: 'an' }, role: 'member' } } }),
}));
vi.mock('@/components/TopMenu', () => ({ default: () => null }));

beforeAll(stubAntdBrowserApis);

afterEach(cleanup);

const personal: PersonalStats = {
    used_bytes: 1024,
    quota_bytes: 4096,
    file_count: 3,
    files_by_type: [{ type: 'image', count: 3 }],
    recent_files: [{ id: 7, name: 'photo.png', type: 'image', size: 1024, updated_at: '2026-12-10T08:00:00Z' }],
    active_share_links: 2,
    starred: 1,
    logins_30d: { successful: 5, failed: 1 },
};

const team: TeamStats = {
    share_links: { active: 4, revoked: 1, expired: 0 },
    logins_7d: [{ day: '2026-12-10', successful: 3, failed: 2, blocked: 1 }],
    uploads_7d: [{ day: '2026-12-10', count: 2 }],
    top_uploaders: [{ id: 2, name: 'Bình', username: 'binh', files: 9 }],
};

const system: SystemStats = {
    total_users: 10,
    total_files: 50,
    total_folders: 8,
    total_used_bytes: 2048,
    disk_total_bytes: 1000,
    disk_free_bytes: 50,
    disk_used_percent: 95,
    status: 'error',
    admins: 1,
    managers: 2,
    storage_disks: 1,
};

describe('role dashboards', () => {
    it('member page shows the personal workspace', () => {
        render(<MemberDashboard personal={personal} />);
        expect(screen.getByText('Không gian của tôi')).toBeTruthy();
        expect(screen.getByRole('region', { name: 'Lưu trữ' })).toBeTruthy();
        expect(screen.getByText('photo.png')).toBeTruthy();
    });

    it('member page warns when the quota is nearly full', () => {
        render(<MemberDashboard personal={{ ...personal, used_bytes: 4000 }} />);
        expect(screen.getByText('Dung lượng sắp đầy')).toBeTruthy();
    });

    it('manager page shows team activity', () => {
        render(<ManagerDashboard team={team} />);
        expect(screen.getByText('Bảng điều khiển nhóm')).toBeTruthy();
        expect(screen.getByRole('region', { name: 'Liên kết chia sẻ' })).toBeTruthy();
        expect(screen.getByText('Bình')).toBeTruthy();
    });

    it('admin page shows system resources and alerts on a full disk', () => {
        render(<AdminDashboard system={system} team={team} />);
        expect(screen.getByText('Quản trị hệ thống')).toBeTruthy();
        expect(screen.getByRole('region', { name: 'Tài nguyên' })).toBeTruthy();
        expect(screen.getByText('Ổ đĩa đã dùng 95%')).toBeTruthy();
        expect(screen.getByText('1 bị chặn')).toBeTruthy();
    });
});
