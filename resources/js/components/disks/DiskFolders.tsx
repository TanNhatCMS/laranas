import { useCallback, useEffect, useState } from 'react';
import { apiPost } from '../../lib/api';
import type { StorageDisk, User } from '../../types/models';

export type FolderRole = 'admin' | 'editor' | 'viewer';

interface DiskFolder {
    id: number;
    name: string;
    disk_id: number;
    rule_id: number;
    members: { admin: User[]; editors: User[]; viewers: User[] };
}

export const ROLE_LABEL: Record<FolderRole, string> = {
    admin: 'Quản trị',
    editor: 'Chỉnh sửa',
    viewer: 'Chỉ xem',
};

const inputCls = 'rounded-md border border-gray-300 px-2 py-1 text-sm';

export function pageItems(value: unknown): User[] {
    if (Array.isArray(value)) return value as User[];
    if (value && typeof value === 'object' && Array.isArray((value as { data?: unknown }).data)) {
        return (value as { data: User[] }).data;
    }
    return [];
}

function membersOf(folder: DiskFolder): { user: User; role: FolderRole }[] {
    return [
        ...folder.members.admin.map((user) => ({ user, role: 'admin' as const })),
        ...folder.members.editors.map((user) => ({ user, role: 'editor' as const })),
        ...folder.members.viewers.map((user) => ({ user, role: 'viewer' as const })),
    ];
}

/** Thu muc goc tren mot o dia (tep trong do luu len o nay) va nguoi dung duoc gan vao. */
export default function DiskFolders({ disk }: { disk: StorageDisk }) {
    const [folders, setFolders] = useState<DiskFolder[]>([]);
    const [users, setUsers] = useState<User[]>([]);
    const [name, setName] = useState('');
    const [picks, setPicks] = useState<Record<number, { userId: string; role: FolderRole }>>({});
    const [error, setError] = useState('');
    const [message, setMessage] = useState('');

    const load = useCallback(async () => {
        try {
            const res = await apiPost<{ folders: DiskFolder[] }>('/api/v1/admin/disks/folders', { disk_id: disk.id });
            if (res.success) setFolders(res.data?.folders ?? []);
            else setError(res.message ?? 'Không tải được thư mục của ổ đĩa.');
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không tải được thư mục của ổ đĩa.');
        }
    }, [disk.id]);

    useEffect(() => {
        void load();
        void (async () => {
            try {
                const res = await apiPost<{ users: unknown }>('/api/v1/admin/list-user', { get_all: true });
                setUsers(pageItems(res.data?.users));
            } catch {
                setUsers([]);
            }
        })();
    }, [load]);

    async function call(path: string, body: Record<string, unknown>, ok: string): Promise<boolean> {
        setError('');
        setMessage('');
        try {
            const res = await apiPost(path, body);
            if (res.success) {
                setMessage(res.message ?? ok);
                await load();
                return true;
            }
            setError(res.message ?? 'Thao tác thất bại.');
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Thao tác thất bại.');
        }
        return false;
    }

    async function createFolder(event: React.FormEvent) {
        event.preventDefault();
        if (!name.trim()) return;
        const done = await call(
            '/api/v1/admin/disks/folders/create',
            { disk_id: disk.id, name: name.trim() },
            'Đã tạo thư mục trên ổ đĩa.',
        );
        if (done) setName('');
    }

    function setMember(folderId: number, userId: number, role: FolderRole | null) {
        void call(
            '/api/v1/admin/disks/folders/members',
            { disk_id: disk.id, folder_id: folderId, user_id: userId, role },
            role ? 'Đã gán người dùng vào thư mục.' : 'Đã gỡ người dùng khỏi thư mục.',
        );
    }

    return (
        <section aria-label={`Thư mục trên ổ ${disk.name}`} className="mt-3 rounded bg-gray-50 p-3 text-sm">
            <h3 className="mb-2 font-medium">Thư mục trên ổ đĩa</h3>
            {message && <p className="mb-2 text-xs text-green-700">{message}</p>}
            {error && (
                <p role="alert" className="mb-2 text-xs text-red-700">
                    {error}
                </p>
            )}
            <form onSubmit={createFolder} className="mb-3 flex gap-2">
                <input
                    value={name}
                    onChange={(e) => setName(e.target.value)}
                    placeholder="Tên thư mục mới"
                    aria-label="Tên thư mục mới"
                    className={`${inputCls} flex-1`}
                />
                <button type="submit" className="rounded-md bg-blue-600 px-3 py-1 text-white">
                    Tạo thư mục
                </button>
            </form>
            {folders.length === 0 && <p className="text-xs text-gray-500">Chưa có thư mục nào trên ổ này.</p>}
            <ul className="space-y-3">
                {folders.map((folder) => {
                    const pick = picks[folder.id] ?? { userId: '', role: 'editor' as FolderRole };
                    return (
                        <li key={folder.id} className="rounded border border-gray-200 bg-white p-2">
                            <p className="font-medium">{folder.name}</p>
                            <ul className="my-1 space-y-1">
                                {membersOf(folder).map(({ user, role }) => (
                                    <li key={`${user.id}-${role}`} className="flex items-center gap-2 text-xs">
                                        <span className="flex-1">
                                            {user.name} ({user.username})
                                        </span>
                                        <select
                                            aria-label={`Vai trò của ${user.username}`}
                                            value={role}
                                            onChange={(e) =>
                                                setMember(folder.id, user.id, e.target.value as FolderRole)
                                            }
                                            className={inputCls}
                                        >
                                            {(Object.keys(ROLE_LABEL) as FolderRole[]).map((r) => (
                                                <option key={r} value={r}>
                                                    {ROLE_LABEL[r]}
                                                </option>
                                            ))}
                                        </select>
                                        <button
                                            type="button"
                                            onClick={() => setMember(folder.id, user.id, null)}
                                            className="text-red-600 hover:underline"
                                        >
                                            Gỡ
                                        </button>
                                    </li>
                                ))}
                            </ul>
                            <div className="flex flex-wrap gap-2">
                                <select
                                    aria-label={`Người dùng cho ${folder.name}`}
                                    value={pick.userId}
                                    onChange={(e) =>
                                        setPicks((prev) => ({
                                            ...prev,
                                            [folder.id]: { ...pick, userId: e.target.value },
                                        }))
                                    }
                                    className={inputCls}
                                >
                                    <option value="">Chọn người dùng</option>
                                    {users.map((u) => (
                                        <option key={u.id} value={u.id}>
                                            {u.name} ({u.username})
                                        </option>
                                    ))}
                                </select>
                                <select
                                    aria-label={`Vai trò mới cho ${folder.name}`}
                                    value={pick.role}
                                    onChange={(e) =>
                                        setPicks((prev) => ({
                                            ...prev,
                                            [folder.id]: { ...pick, role: e.target.value as FolderRole },
                                        }))
                                    }
                                    className={inputCls}
                                >
                                    {(Object.keys(ROLE_LABEL) as FolderRole[]).map((r) => (
                                        <option key={r} value={r}>
                                            {ROLE_LABEL[r]}
                                        </option>
                                    ))}
                                </select>
                                <button
                                    type="button"
                                    disabled={!pick.userId}
                                    onClick={() => setMember(folder.id, Number(pick.userId), pick.role)}
                                    className="rounded-md bg-gray-200 px-2 py-1 disabled:opacity-50"
                                >
                                    Gán
                                </button>
                            </div>
                        </li>
                    );
                })}
            </ul>
        </section>
    );
}
