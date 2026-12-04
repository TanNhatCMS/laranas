import { router } from '@inertiajs/react';

export type MobileNavView = 'main' | 'trash' | 'shortcuts' | 'permissions';
type RouteKey = 'starred' | 'recent' | 'shared';

interface MobileNavProps {
    view: MobileNavView | RouteKey;
    onViewChange: (view: MobileNavView) => void;
}

/** Pages that are separate Inertia routes rather than Home views. */
export const ROUTE_LINKS = [
    { key: 'starred', label: 'Gắn sao', href: '/starred' },
    { key: 'recent', label: 'Gần đây', href: '/recent' },
    { key: 'shared', label: 'Được chia sẻ', href: '/shared-with-me' },
] as const;

export default function MobileNav({ view, onViewChange }: MobileNavProps) {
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
            {ROUTE_LINKS.map((link) => (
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
