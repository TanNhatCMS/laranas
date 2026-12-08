import { Link, router, usePage } from '@inertiajs/react';
import { useState } from 'react';
import type { SharedProps } from '../types/models';
import { apiPost } from '../lib/api';
import { canSee, ROUTE_LINKS } from './MobileNav';
import StorageMeter from './StorageMeter';

export default function TopMenu() {
    const { auth } = usePage<SharedProps>().props;
    const user = auth.user;
    const [menuOpen, setMenuOpen] = useState(false);
    const role = auth.role ?? 'member';
    const isAdmin = role === 'admin';

    async function logout() {
        await apiPost('/api/v1/auth/logout').catch(() => undefined);
        router.visit('/login');
    }

    return (
        <nav className="fixed left-0 top-0 z-50 w-full border-b border-gray-200 bg-white">
            <div className="mx-auto flex max-w-7xl items-center justify-between px-4 py-2">
                <Link href="/" className="text-lg font-semibold text-gray-900">
                    Report Manager
                </Link>
                {user && (
                    <div className="ml-6 hidden flex-1 gap-4 md:flex" aria-label="Điều hướng">
                        <Link href="/" className="text-sm text-gray-700 hover:text-blue-600">
                            Trang chính
                        </Link>
                        {ROUTE_LINKS.filter((link) => canSee(role, link.minRole)).map((link) => (
                            <Link key={link.key} href={link.href} className="text-sm text-gray-700 hover:text-blue-600">
                                {link.label}
                            </Link>
                        ))}
                    </div>
                )}
                {user && <StorageMeter />}
                {user ? (
                    <div className="relative">
                        <button
                            type="button"
                            onClick={() => setMenuOpen((v) => !v)}
                            className="flex items-center gap-2 rounded-full px-3 py-1.5 text-sm font-medium text-gray-700 hover:bg-gray-100"
                        >
                            <span className="flex h-7 w-7 items-center justify-center rounded-full bg-blue-600 text-xs font-bold text-white">
                                {user.name.charAt(0).toUpperCase()}
                            </span>
                            {user.username}
                        </button>
                        {menuOpen && (
                            <div className="absolute right-0 mt-2 w-48 rounded-md border border-gray-200 bg-white py-1 shadow-lg">
                                {isAdmin && (
                                    <>
                                        <Link
                                            href="/register"
                                            className="block px-4 py-2 text-sm text-gray-700 hover:bg-gray-100"
                                        >
                                            Tạo người dùng
                                        </Link>
                                        <Link
                                            href="/user-manager"
                                            className="block px-4 py-2 text-sm text-gray-700 hover:bg-gray-100"
                                        >
                                            Quản lý người dùng
                                        </Link>
                                    </>
                                )}
                                <button
                                    type="button"
                                    onClick={logout}
                                    className="block w-full px-4 py-2 text-left text-sm text-gray-700 hover:bg-gray-100"
                                >
                                    Thoát
                                </button>
                            </div>
                        )}
                    </div>
                ) : (
                    <Link
                        href="/login"
                        className="rounded-md bg-green-600 px-4 py-2 text-sm font-medium text-white hover:bg-green-700"
                    >
                        Đăng nhập
                    </Link>
                )}
            </div>
        </nav>
    );
}
