import { router } from '@inertiajs/react';
import type { GlobalRole } from '../types/models';

export type MobileNavView = 'main' | 'trash' | 'shortcuts' | 'permissions';
type RouteKey = 'starred' | 'recent' | 'shared' | 'disks';

interface MobileNavProps {
    view: MobileNavView | RouteKey;
    onViewChange: (view: MobileNavView) => void;
    /** Vai tro hien tai; mac dinh member. May chu van la co so bao mat. */
    role?: GlobalRole;
}

const ROLE_RANK: Record<GlobalRole, number> = { member: 0, manager: 1, admin: 2 };

/** Permission_Matrix o phia giao dien: muc minRole chi hien voi vai tro du cap. */
export function canSee(role: GlobalRole, minRole: GlobalRole = 'member'): boolean {
    return ROLE_RANK[role] >= ROLE_RANK[minRole];
}

/** Pages that are separate Inertia routes rather than Home views. */
export const ROUTE_LINKS = [
    { key: 'starred', label: 'Gắn sao', href: '/starred', minRole: 'member' },
    { key: 'recent', label: 'Gần đây', href: '/recent', minRole: 'member' },
    { key: 'shared', label: 'Được chia sẻ', href: '/shared-with-me', minRole: 'member' },
    { key: 'share-links', label: 'Liên kết chia sẻ', href: '/share-links', minRole: 'member' },
    { key: 'security-logins', label: 'Đăng nhập của tôi', href: '/security/logins', minRole: 'member' },
    { key: 'manager-team', label: 'Nhóm của tôi', href: '/manager/team', minRole: 'manager' },
    { key: 'manager-share-links', label: 'Quản lý liên kết chia sẻ', href: '/manager/share-links', minRole: 'manager' },
    {
        key: 'manager-login-attempts',
        label: 'Lượt đăng nhập (nhóm)',
        href: '/manager/login-attempts',
        minRole: 'manager',
    },
    { key: 'disks', label: 'Ổ đĩa', href: '/admin/disks', minRole: 'admin' },
    { key: 'admin-users', label: 'Người dùng', href: '/admin/users', minRole: 'admin' },
    { key: 'admin-roles', label: 'Vai trò', href: '/admin/roles', minRole: 'admin' },
    { key: 'admin-permissions', label: 'Quyền hạn', href: '/admin/permissions', minRole: 'admin' },
    { key: 'admin-shared-drives', label: 'Drive dùng chung', href: '/admin/shared-drives', minRole: 'admin' },
    { key: 'admin-audit-log', label: 'Nhật ký kiểm toán', href: '/admin/audit-log', minRole: 'admin' },
    { key: 'admin-login-attempts', label: 'Lượt đăng nhập', href: '/admin/login-attempts', minRole: 'admin' },
    { key: 'admin-maintenance', label: 'Bảo trì dữ liệu', href: '/admin/maintenance', minRole: 'admin' },
    { key: 'admin-redirect-rules', label: 'Quy tắc chuyển hướng', href: '/admin/redirect-rules', minRole: 'admin' },
    { key: 'admin-health', label: 'Sức khỏe hệ thống', href: '/admin/health', minRole: 'admin' },
] as const;

export default function MobileNav({ view, onViewChange, role = 'member' }: MobileNavProps) {
    const items = [
        { key: 'main', label: 'Trang chính' },
        { key: 'shortcuts', label: 'Lối tắt' },
        { key: 'trash', label: 'Thùng rác' },
        { key: 'permissions', label: 'Quyền' },
    ] as const;
    const cls = (active: boolean) =>
        `min-h-11 min-w-11 flex-1 py-3 text-xs font-medium ${active ? 'text-blue-600' : 'text-gray-500'}`;
    return (
        <nav className="fixed bottom-0 left-0 z-50 flex w-full border-t border-gray-200 bg-white md:hidden">
            {items.map((item) => (
                <button
                    key={item.key}
                    type="button"
                    onClick={() => onViewChange(item.key)}
                    className={cls(view === item.key)}
                >
                    {item.label}
                </button>
            ))}
            {ROUTE_LINKS.filter((link) => canSee(role, link.minRole)).map((link) => (
                <button
                    key={link.key}
                    type="button"
                    onClick={() => router.visit(link.href)}
                    className={cls(view === link.key)}
                >
                    {link.label}
                </button>
            ))}
        </nav>
    );
}
