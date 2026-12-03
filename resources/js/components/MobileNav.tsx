interface MobileNavProps {
    view: 'main' | 'trash' | 'shortcuts' | 'permissions';
    onViewChange: (view: 'main' | 'trash' | 'shortcuts' | 'permissions') => void;
}

export default function MobileNav({ view, onViewChange }: MobileNavProps) {
    const items = [
        { key: 'main', label: 'Trang chính' },
        { key: 'shortcuts', label: 'Lối tắt' },
        { key: 'trash', label: 'Thùng rác' },
        { key: 'permissions', label: 'Quyền' },
    ] as const;
    return (
        <nav className="fixed bottom-0 left-0 z-50 flex w-full border-t border-gray-200 bg-white md:hidden">
            {items.map((item) => (
                <button
                    key={item.key}
                    type="button"
                    onClick={() => onViewChange(item.key)}
                    className={`flex-1 py-3 text-xs font-medium ${
                        view === item.key ? 'text-blue-600' : 'text-gray-500'
                    }`}
                >
                    {item.label}
                </button>
            ))}
        </nav>
    );
}
