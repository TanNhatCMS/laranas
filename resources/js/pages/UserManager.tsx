import { FolderOutlined } from '@ant-design/icons';
import { useEffect, useState } from 'react';
import AdminShell from '../components/AdminShell';
import Spinner from '../components/Spinner';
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
        <AdminShell
            title="Phân quyền người dùng"
            description="Đổi vai trò, sửa thông tin và xem thư mục của từng người."
        >
            {message && (
                <p role="status" className="notice" data-tone="success">
                    {message}
                </p>
            )}
            {error && (
                <p role="alert" className="notice" data-tone="danger">
                    {error}
                </p>
            )}

            <div className="toolbar">
                <input
                    type="search"
                    value={search}
                    onChange={(e) => setSearch(e.target.value)}
                    placeholder="Tìm theo tên / username…"
                    aria-label="Tìm người dùng"
                    className="soft-input"
                />
            </div>

            <div className="stack">
                {isLoading ? (
                    <Spinner />
                ) : (
                    <div className="table-shell">
                        <table className="data-table">
                            <thead>
                                <tr>
                                    <th className="num">ID</th>
                                    <th>Họ tên</th>
                                    <th>Username</th>
                                    <th>Vai trò</th>
                                    <th>Thao tác</th>
                                </tr>
                            </thead>
                            <tbody>
                                {filtered.map((u) => (
                                    <tr key={u.id}>
                                        <td className="num">{u.id}</td>
                                        <td>{u.name}</td>
                                        <td className="muted">{u.username}</td>
                                        <td>
                                            <select
                                                aria-label={`Vai trò của ${u.username}`}
                                                value={u.role ?? 'member'}
                                                onChange={(e) => void changeRole(u, e.target.value as GlobalRole)}
                                                className="soft-input"
                                            >
                                                <option value="member">Thành viên</option>
                                                <option value="manager">Quản lý</option>
                                                <option value="admin">Admin</option>
                                            </select>
                                        </td>
                                        <td>
                                            <div className="row-actions">
                                                <button
                                                    type="button"
                                                    onClick={() => void viewFolders(u)}
                                                    className="btn btn-sm"
                                                >
                                                    Thư mục
                                                </button>
                                                <button
                                                    type="button"
                                                    onClick={() => startEdit(u)}
                                                    className="btn btn-sm"
                                                >
                                                    Sửa
                                                </button>
                                                <button
                                                    type="button"
                                                    onClick={() => void deleteUser(u)}
                                                    className="btn btn-sm btn-danger"
                                                >
                                                    Xóa
                                                </button>
                                            </div>
                                        </td>
                                    </tr>
                                ))}
                                {filtered.length === 0 && (
                                    <tr>
                                        <td colSpan={5} className="empty">
                                            Không có người dùng nào.
                                        </td>
                                    </tr>
                                )}
                            </tbody>
                        </table>
                    </div>
                )}

                {editing && (
                    <form onSubmit={saveEdit} className="sheet form-stack">
                        <h2 className="section-title">Sửa người dùng #{editing.id}</h2>
                        <div className="form-field">
                            <label htmlFor="edit-name">Họ tên</label>
                            <input
                                id="edit-name"
                                value={editName}
                                onChange={(e) => setEditName(e.target.value)}
                                required
                            />
                        </div>
                        <div className="form-field">
                            <label htmlFor="edit-username">Username</label>
                            <input
                                id="edit-username"
                                value={editUsername}
                                onChange={(e) => setEditUsername(e.target.value)}
                                required
                            />
                        </div>
                        <div className="form-field">
                            <label htmlFor="edit-password">Mật khẩu mới</label>
                            <input
                                id="edit-password"
                                value={editPassword}
                                onChange={(e) => setEditPassword(e.target.value)}
                                type="password"
                                autoComplete="new-password"
                                aria-describedby="edit-password-hint"
                            />
                            <span id="edit-password-hint" className="form-hint">
                                Để trống để giữ nguyên.
                            </span>
                        </div>
                        <div className="form-actions">
                            <button type="submit" className="btn btn-primary">
                                Lưu
                            </button>
                            <button type="button" onClick={() => setEditing(null)} className="btn">
                                Hủy
                            </button>
                        </div>
                    </form>
                )}

                {viewingFolders && (
                    <section className="card" aria-labelledby="user-folders-title">
                        <div className="toolbar">
                            <h2 id="user-folders-title" className="section-title">
                                Thư mục của {viewingFolders.name} ({viewingFolders.username})
                            </h2>
                            <button
                                type="button"
                                onClick={() => setViewingFolders(null)}
                                className="btn btn-sm"
                                style={{ marginLeft: 'auto' }}
                            >
                                Đóng
                            </button>
                        </div>
                        {userFolders.length === 0 ? (
                            <p className="muted">Không có thư mục nào (hoặc là admin — có quyền tất cả thư mục).</p>
                        ) : (
                            <ul className="list-rows">
                                {userFolders.map((f) => (
                                    <li key={f.id}>
                                        <span>
                                            <FolderOutlined aria-hidden="true" /> {f.name}
                                        </span>
                                        <span className="muted">
                                            {f.role ?? ''} — {f.breadcrumb ?? ''}
                                        </span>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </section>
                )}
            </div>
        </AdminShell>
    );
}
