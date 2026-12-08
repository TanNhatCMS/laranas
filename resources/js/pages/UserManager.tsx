import { useEffect, useState } from 'react';
import Spinner from '../components/Spinner';
import TopMenu from '../components/TopMenu';
import { apiPost } from '../lib/api';
import type { Folder, GlobalRole, User } from '../types/models';

interface UserRow extends User {
    created_at?: string;
}

function pageItems(value: unknown): UserRow[] {
    if (Array.isArray(value)) return value as UserRow[];
    if (value && typeof value === 'object' && Array.isArray((value as { data?: unknown }).data)) {
        return (value as { data: UserRow[] }).data;
    }
    return [];
}

/** Quan ly nguoi dung (chi admin): danh sach, sua, xoa, xem folder cua
 * tung user (giong UserManagerComponent goc). */
export default function UserManager() {
    const [users, setUsers] = useState<UserRow[]>([]);
    const [isLoading, setIsLoading] = useState(true);
    const [error, setError] = useState('');
    const [message, setMessage] = useState('');
    const [search, setSearch] = useState('');
    const [editing, setEditing] = useState<UserRow | null>(null);
    const [editName, setEditName] = useState('');
    const [editUsername, setEditUsername] = useState('');
    const [editPassword, setEditPassword] = useState('');
    const [viewingFolders, setViewingFolders] = useState<UserRow | null>(null);
    const [userFolders, setUserFolders] = useState<Folder[]>([]);

    async function load() {
        setIsLoading(true);
        try {
            const res = await apiPost<{ users: unknown }>('/api/v1/admin/list-user', {
                get_all: true,
            });
            setUsers(pageItems(res.data?.users));
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không tải được danh sách người dùng.');
        } finally {
            setIsLoading(false);
        }
    }

    useEffect(() => {
        void load();
    }, []);

    function startEdit(user: UserRow) {
        setEditing(user);
        setEditName(user.name);
        setEditUsername(user.username);
        setEditPassword('');
    }

    async function saveEdit(event: React.FormEvent) {
        event.preventDefault();
        if (!editing) return;
        try {
            const body: Record<string, unknown> = {
                id: editing.id,
                name: editName,
                username: editUsername,
            };
            if (editPassword) body.password = editPassword;
            const res = await apiPost('/api/v1/admin/edit-user', body);
            if (res.success) {
                setMessage('Đã cập nhật người dùng.');
                setEditing(null);
                await load();
            } else {
                setError(res.message ?? 'Không cập nhật được.');
            }
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không cập nhật được.');
        }
    }

    async function changeRole(user: UserRow, role: GlobalRole) {
        setError('');
        setMessage('');
        try {
            const res = await apiPost('/api/v1/admin/users/set-role', { user_id: user.id, role });
            if (res.success) {
                setMessage('Đã đổi vai trò.');
                await load();
            } else {
                setError(res.message ?? 'Không đổi được vai trò.');
            }
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không đổi được vai trò.');
        }
    }

    async function deleteUser(user: UserRow) {
        if (!window.confirm(`Xóa người dùng "${user.name}" (${user.username})?`)) return;
        try {
            const res = await apiPost('/api/v1/admin/delete-user', { id: user.id });
            if (res.success) {
                setMessage('Đã xóa người dùng.');
                await load();
            } else {
                setError(res.message ?? 'Không xóa được người dùng.');
            }
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không xóa được người dùng.');
        }
    }

    async function viewFolders(user: UserRow) {
        setViewingFolders(user);
        try {
            const res = await apiPost<{ folders: Folder[] }>('/api/v1/admin/list-folder-of-user', {
                user_id: user.id,
            });
            if (res.success && res.data) {
                setUserFolders(res.data.folders ?? []);
            } else {
                setUserFolders([]);
                setError(res.message ?? '');
            }
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không tải được thư mục của người dùng.');
        }
    }

    const filtered = users.filter(
        (u) =>
            u.name.toLowerCase().includes(search.toLowerCase()) ||
            u.username.toLowerCase().includes(search.toLowerCase()),
    );

    return (
        <div className="min-h-screen bg-gray-50 pt-16">
            <TopMenu />
            <main className="mx-auto max-w-5xl px-4 py-4">
                <h1 className="mb-4 text-xl font-semibold">Quản lý người dùng</h1>
                {message && <p className="mb-3 rounded bg-green-50 px-3 py-2 text-sm text-green-700">{message}</p>}
                {error && <p className="mb-3 rounded bg-red-50 px-3 py-2 text-sm text-red-700">{error}</p>}

                <div className="mb-4">
                    <input
                        value={search}
                        onChange={(e) => setSearch(e.target.value)}
                        placeholder="Tìm theo tên / username…"
                        className="w-full max-w-sm rounded-md border border-gray-300 px-3 py-2 text-sm"
                    />
                </div>

                {isLoading ? (
                    <Spinner />
                ) : (
                    <div className="overflow-x-auto rounded-lg border border-gray-200 bg-white">
                        <table className="w-full text-sm">
                            <thead>
                                <tr className="border-b bg-gray-50 text-left">
                                    <th className="px-3 py-2">ID</th>
                                    <th className="px-3 py-2">Họ tên</th>
                                    <th className="px-3 py-2">Username</th>
                                    <th className="px-3 py-2">Vai trò</th>
                                    <th className="px-3 py-2">Thao tác</th>
                                </tr>
                            </thead>
                            <tbody>
                                {filtered.map((u) => (
                                    <tr key={u.id} className="border-b last:border-0">
                                        <td className="px-3 py-2">{u.id}</td>
                                        <td className="px-3 py-2">{u.name}</td>
                                        <td className="px-3 py-2">{u.username}</td>
                                        <td className="px-3 py-2">
                                            <select
                                                aria-label={`Vai trò của ${u.username}`}
                                                value={u.role ?? 'member'}
                                                onChange={(e) => void changeRole(u, e.target.value as GlobalRole)}
                                                className="rounded-md border border-gray-300 px-2 py-1 text-sm"
                                            >
                                                <option value="member">Thành viên</option>
                                                <option value="manager">Quản lý</option>
                                                <option value="admin">Admin</option>
                                            </select>
                                        </td>
                                        <td className="px-3 py-2">
                                            <div className="flex gap-2">
                                                <button
                                                    type="button"
                                                    onClick={() => void viewFolders(u)}
                                                    className="text-blue-600 hover:underline"
                                                >
                                                    Thư mục
                                                </button>
                                                <button
                                                    type="button"
                                                    onClick={() => startEdit(u)}
                                                    className="text-gray-600 hover:underline"
                                                >
                                                    Sửa
                                                </button>
                                                <button
                                                    type="button"
                                                    onClick={() => void deleteUser(u)}
                                                    className="text-red-600 hover:underline"
                                                >
                                                    Xóa
                                                </button>
                                            </div>
                                        </td>
                                    </tr>
                                ))}
                                {filtered.length === 0 && (
                                    <tr>
                                        <td colSpan={5} className="px-3 py-6 text-center text-gray-500">
                                            Không có người dùng nào.
                                        </td>
                                    </tr>
                                )}
                            </tbody>
                        </table>
                    </div>
                )}

                {editing && (
                    <form onSubmit={saveEdit} className="mt-4 space-y-3 rounded-lg border border-gray-200 bg-white p-4">
                        <h2 className="font-semibold">Sửa người dùng #{editing.id}</h2>
                        <input
                            value={editName}
                            onChange={(e) => setEditName(e.target.value)}
                            placeholder="Họ tên"
                            required
                            className="w-full rounded-md border border-gray-300 px-3 py-2 text-sm"
                        />
                        <input
                            value={editUsername}
                            onChange={(e) => setEditUsername(e.target.value)}
                            placeholder="Username"
                            required
                            className="w-full rounded-md border border-gray-300 px-3 py-2 text-sm"
                        />
                        <input
                            value={editPassword}
                            onChange={(e) => setEditPassword(e.target.value)}
                            placeholder="Mật khẩu mới (để trống = giữ nguyên)"
                            type="password"
                            autoComplete="new-password"
                            className="w-full rounded-md border border-gray-300 px-3 py-2 text-sm"
                        />
                        <div className="flex gap-2">
                            <button
                                type="submit"
                                className="rounded-md bg-blue-600 px-3 py-1.5 text-sm font-medium text-white"
                            >
                                Lưu
                            </button>
                            <button
                                type="button"
                                onClick={() => setEditing(null)}
                                className="rounded-md bg-gray-200 px-3 py-1.5 text-sm"
                            >
                                Hủy
                            </button>
                        </div>
                    </form>
                )}

                {viewingFolders && (
                    <section className="mt-4 rounded-lg border border-gray-200 bg-white p-4">
                        <div className="mb-2 flex items-center justify-between">
                            <h2 className="font-semibold">
                                Thư mục của {viewingFolders.name} ({viewingFolders.username})
                            </h2>
                            <button
                                type="button"
                                onClick={() => setViewingFolders(null)}
                                className="text-sm text-gray-500"
                            >
                                Đóng
                            </button>
                        </div>
                        {userFolders.length === 0 ? (
                            <p className="text-sm text-gray-500">
                                Không có thư mục nào (hoặc là admin — có quyền tất cả thư mục).
                            </p>
                        ) : (
                            <ul className="divide-y text-sm">
                                {userFolders.map((f) => (
                                    <li key={f.id} className="flex justify-between py-1.5">
                                        <span>📁 {f.name}</span>
                                        <span className="text-gray-500">
                                            {f.role ?? ''} — {f.breadcrumb ?? ''}
                                        </span>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </section>
                )}
            </main>
        </div>
    );
}
